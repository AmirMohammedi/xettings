//! Display: brightness, size, several screens, night light.
use crate::core::*;
use crate::sys::{self, Night, Res, Screen, Want};
use crate::ui;
use adw::prelude::*;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const SIZES: [(i64, &str); 6] = [(96, "100%"), (108, "112%"), (120, "125%"), (144, "150%"), (168, "175%"), (192, "200%")];
const SIDES: [&str; 4] = ["right", "left", "above", "below"];
const TURN: [&str; 4] = ["normal", "left", "inverted", "right"];

pub struct State {
    bright: f64,
    dpi: i64,
    outs: Vec<Screen>,
    night: Night,
}

struct ScreenGroup {
    group: adw::PreferencesGroup,
    mode: Combo,
    rate: Combo,
    turn: Combo,
}

#[derive(Clone, Copy)]
enum Change {
    Layout,
    Mode(usize, usize),
    Rate(usize, usize),
    Turn(usize, usize),
}

pub struct DisplayPage {
    base: Base,
    map: ui::ScreenMap,
    hint: gtk::Label,
    bright: Slider,
    text: adw::ToggleGroup,
    text_quiet: Rc<Cell<bool>>,
    many: adw::PreferencesGroup,
    mode: Combo,
    side: Combo,
    main: Combo,
    night_group: adw::PreferencesGroup,
    more: adw::PreferencesGroup,
    night: Toggle,
    warm: Slider,
    always: Toggle,
    start: Combo,
    end: Combo,
    screens: RefCell<Vec<ScreenGroup>>,
    names: RefCell<Vec<String>>,
    outs: RefCell<Vec<Screen>>,
    trial: Cell<bool>,
}

impl Page for DisplayPage {
    type State = State;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<State> + Send> {
        Box::new(|| Ok(State { bright: sys::get_brightness(), dpi: sys::xf_get("xsettings", "/Xft/DPI").and_then(|d| d.parse().ok()).unwrap_or(96),
                               outs: sys::parse_xrandr(&sys::sh(&["xrandr"])?), night: sys::night_conf() }))
    }

    fn show(self: &Rc<Self>, s: State) {
        self.bright.put(s.bright);
        let dpi = if s.dpi > 0 { s.dpi } else { 96 };
        let near = SIZES.iter().min_by_key(|x| (x.0 - dpi).abs()).unwrap().0.to_string();
        self.text_quiet.set(true);
        self.text.set_active_name(Some(&near));
        self.text_quiet.set(false);
        let n = &s.night;
        self.night_group.set_visible(sys::has("redshift"));
        self.night.set(n.on);
        self.warm.put(n.warmth as f64);
        self.always.set(n.always);
        self.start.set(Some(n.from as usize));
        self.end.set(Some(n.to as usize));
        self.warm.row.set_sensitive(n.on);
        self.always.row.set_sensitive(n.on);
        self.start.row.set_sensitive(n.on && !n.always);
        self.end.row.set_sensitive(n.on && !n.always);
        if !self.trial.get() {
            self.show_screens(s.outs);
        }
    }
}

impl DisplayPage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let dragged: Rc<RefCell<Option<Box<dyn Fn(&'static str)>>>> = Rc::default();
        let d = dragged.clone();
        let map = ui::ScreenMap::new(move |side| if let Some(f) = &*d.borrow() { f(side) });
        let hint = ui::label("Drag a screen to where it stands on your desk", &["dim-label"]);
        hint.set_xalign(0.5);
        hero(&base.group("", ""), &[map.area.upcast_ref(), hint.upcast_ref()], true, 12.0);
        let g = base.group("", "");
        let bright = Slider::new(&g, "Brightness", "display-brightness-symbolic", 1.0);
        bright.row.set_visible(sys::backlight().is_some());
        let b = ui::vbox(4);
        (b.set_margin_top(12), b.set_margin_bottom(14), b.set_margin_start(12), b.set_margin_end(12));
        b.append(&ui::label("Size", &[]));
        b.append(&ui::label("Text, icons and buttons. Reopen apps to see it everywhere.", &["side-status"]));
        let text = adw::ToggleGroup::builder().homogeneous(true).margin_top(8).build();
        for (dpi, t) in SIZES {
            text.add(adw::Toggle::builder().name(dpi.to_string()).label(t).build());
        }
        b.append(&text);
        g.add(&adw::PreferencesRow::builder().child(&b).activatable(false).title("Size").build());
        let many = base.group("Several screens", "");
        let mode = Combo::new(&many, "Use them to", "", &["Extend", "Same picture on all", "Laptop screen only", "Other screen only"]);
        let side = Combo::new(&many, "The other screen is", "", &["On the right", "On the left", "Above", "Below"]);
        let main = Combo::new(&many, "Main screen", "Shows the panels", &[]);
        let ng = base.group("Night light", "Warmer colors, easier on your eyes in the evening");
        let night = Toggle::new(&ng, "Night light", "");
        let warm = Slider::new(&ng, "Warmth", "night-light-symbolic", 1.0);
        warm.scale.add_css_class("warmth");
        let always = Toggle::new(&ng, "All day", "Otherwise it follows the times below");
        let hours: Vec<String> = (0..24).map(|h| format!("{h:02}:00")).collect();
        let hours: Vec<&str> = hours.iter().map(|h| h.as_str()).collect();
        let (start, end) = (Combo::new(&ng, "From", "", &hours), Combo::new(&ng, "To", "", &hours));
        let more = base.group("More", "");
        base.link(&more, "Advanced display settings", "Drag screens around, saved profiles", "video-display-symbolic", "xfce4-display-settings");
        let me = Rc::new(DisplayPage { base, map, hint, bright, text, text_quiet: Rc::default(), many, mode, side, main, night_group: ng, more, night, warm,
                                       always, start, end, screens: RefCell::default(), names: RefCell::default(), outs: RefCell::default(), trial: Cell::new(false) });
        let p = me.clone();
        dragged.replace(Some(Box::new(move |side| p.side.row.set_selected(SIDES.iter().position(|s| *s == side).unwrap_or(0) as u32))));
        let p = me.clone();
        me.bright.connect(move |v| {
            let p = p.clone();
            in_thread(move || sys::set_brightness(v), move |r| if let Err(e) = r { p.base.host.toast(&e) });
        });
        let p = me.clone();
        me.text.connect_active_name_notify(move |t| {
            if p.text_quiet.get() {
                return;
            }
            if let Some(dpi) = t.active_name().and_then(|n| n.parse::<i64>().ok()) {
                p.act(move || {
                    sys::xf_set("xsettings", "/Xft/DPI", "int", &dpi.to_string())?;
                    sys::xf_set("xsettings", "/Gtk/CursorThemeSize", "int", &(24 * dpi / 96).to_string())
                }, None);
            }
        });
        for c in [&me.mode, &me.side, &me.main] {
            let p = me.clone();
            c.connect(move |_| p.apply(Change::Layout));
        }
        let p = me.clone();
        me.night.connect(move |on| p.act(move || sys::night_save(|n| n.on = on), None));
        let p = me.clone();
        me.warm.connect(move |v| p.act(move || sys::night_save(|n| n.warmth = v as i64), None));
        let p = me.clone();
        me.always.connect(move |on| p.act(move || sys::night_save(|n| n.always = on), None));
        let p = me.clone();
        me.start.connect(move |i| p.act(move || sys::night_save(|n| n.from = i as i64), None));
        let p = me.clone();
        me.end.connect(move |i| p.act(move || sys::night_save(|n| n.to = i as i64), None));
        me.every(3);
        me
    }

    fn show_screens(self: &Rc<Self>, outs: Vec<Screen>) {
        let on: Vec<&Screen> = outs.iter().filter(|o| o.on).collect();
        self.map.update(on.iter().map(|o| {
            let (w, h) = o.size();
            ui::MapScreen { title: o.title(), sub: o.mode.clone().unwrap_or_default().replace('x', " × "), x: o.x, y: o.y, w, h, main: o.primary }
        }).collect());
        self.hint.set_visible(on.len() == 2);
        let names: Vec<String> = outs.iter().map(|o| o.name.clone()).collect();
        if *self.names.borrow() != names {
            for g in self.screens.take() {
                self.base.page.remove(&g.group);
            }
            // The groups of the screens come before these two.
            self.base.page.remove(&self.night_group);
            self.base.page.remove(&self.more);
            self.screens.replace(outs.iter().enumerate().map(|(i, o)| self.screen_group(i, o)).collect());
            self.base.page.add(&self.night_group);
            self.base.page.add(&self.more);
            self.names.replace(names);
        }
        for (o, g) in outs.iter().zip(self.screens.borrow().iter()) {
            g.group.set_visible(o.on);
            let Some(m) = o.mode.as_ref().filter(|_| o.on) else { continue };
            g.mode.fill(o.modes.iter().map(|(m, _)| m.replace('x', " × ") + if o.best.as_ref() == Some(m) { " (best)" } else { "" }).collect(),
                        o.modes.iter().position(|x| x.0 == *m));
            let rates = o.rates(m);
            g.rate.fill(rates.iter().map(|r| format!("{:.0} Hz", r.parse::<f64>().unwrap_or(0.0))).collect(), rates.iter().position(|r| Some(r) == o.rate.as_ref()));
            g.turn.set(TURN.iter().position(|t| *t == o.rotation));
        }
        let (several, both) = (outs.len() > 1, on.len() > 1);
        self.many.set_visible(several);
        if several && !on.is_empty() {
            let side = sys::side_of(&outs);
            self.mode.set(Some(if both { (side == "same") as usize } else if on[0].laptop() { 2 } else { 3 }));
            if let Some(i) = SIDES.iter().position(|s| *s == side) {
                self.side.set(Some(i));
            }
            self.side.row.set_visible(both && side != "same");
            self.main.row.set_visible(both);
            self.main.fill(outs.iter().map(|o| o.title()).collect(), Some(outs.iter().position(|o| o.primary).unwrap_or(0)));
        }
        drop(on);
        self.outs.replace(outs);
    }

    fn screen_group(self: &Rc<Self>, i: usize, o: &Screen) -> ScreenGroup {
        let g = self.base.group(&o.title(), "");
        let s = ScreenGroup { mode: Combo::new(&g, "Resolution", "", &[]), rate: Combo::new(&g, "Refresh rate", "Higher is smoother, lower saves battery", &[]),
                              turn: Combo::new(&g, "Rotation", "", &["Normal", "Left", "Upside down", "Right"]), group: g };
        let p = self.clone();
        s.mode.connect(move |n| p.apply(Change::Mode(i, n)));
        let p = self.clone();
        s.rate.connect(move |n| p.apply(Change::Rate(i, n)));
        let p = self.clone();
        s.turn.connect(move |n| p.apply(Change::Turn(i, n)));
        s
    }

    fn wanted(&self, outs: &[Screen], c: Change) -> (Vec<Want>, &'static str) {
        let (mut want, mut side) = (sys::current(outs), sys::side_of(outs));
        match c {
            Change::Mode(i, n) => if let Some((m, r)) = outs[i].modes.get(n) { (want[i].mode, want[i].rate) = (m.clone(), r[0].clone()) },
            Change::Rate(i, n) => if let Some(r) = outs[i].rates(&want[i].mode).get(n) { want[i].rate = r.clone() },
            Change::Turn(i, n) => want[i].rotation = TURN[n.min(3)].into(),
            Change::Layout => {
                let (m, was) = (self.mode.get(), side);
                side = if m == 1 { "same" } else { SIDES[self.side.get().min(3)] };
                for (i, (o, w)) in outs.iter().zip(want.iter_mut()).enumerate() {
                    w.on = m < 2 || o.laptop() == (m == 2);
                    if was == "same" && m == 0 {
                        w.mode = sys::full_size(o); // leaving "same picture": back to full size
                    }
                    w.primary = i == self.main.get();
                }
            }
        }
        (want, side)
    }

    fn apply(self: &Rc<Self>, c: Change) {
        if self.trial.get() {
            return;
        }
        let outs = self.outs.borrow().clone();
        let back = sys::layout_command(&sys::current(&outs));
        let (want, side) = self.wanted(&outs, c);
        let layout = match sys::plan(&outs, want, side) {
            Ok(l) => l,
            Err(e) => {
                self.base.host.toast(&e);
                return self.refresh();
            }
        };
        self.trial.set(true);
        let (cmd, me) = (sys::layout_command(&layout), self.clone());
        in_thread(move || run(&cmd), move |r| match r {
            Ok(_) => me.confirm(back, layout),
            Err(e) => {
                me.trial.set(false);
                me.base.host.toast(&format!("The screen refused this: {e}"));
                me.act(move || run(&back), None);
            }
        });
    }

    /// Goes back by itself, in case the new settings show nothing.
    fn confirm(self: &Rc<Self>, back: Vec<String>, layout: Vec<Want>) {
        let d = adw::AlertDialog::new(Some("Keep these display settings?"), Some("Going back in 15 seconds."));
        d.add_responses(&[("no", "Go back"), ("yes", "Keep")]);
        d.set_response_appearance("yes", adw::ResponseAppearance::Suggested);
        let (left, w, me) = (Cell::new(15), d.downgrade(), self.clone());
        glib::timeout_add_seconds_local(1, move || {
            let Some(d) = w.upgrade().filter(|_| me.trial.get()) else { return glib::ControlFlow::Break };
            left.set(left.get() - 1);
            d.set_body(&format!("Going back in {} seconds.", left.get()));
            if left.get() <= 0 {
                d.force_close();
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
        let (me, plan) = (self.clone(), RefCell::new(Some((back, layout))));
        d.connect_response(None, move |_, r| {
            let Some((back, layout)) = plan.take() else { return };
            me.trial.set(false);
            if r == "yes" {
                me.act(move || sys::save_layout(&layout), Some("Saved".into()));
            } else {
                me.act(move || run(&back), None);
            }
        });
        self.base.host.win.present();
        d.present(Some(&self.base.host.win));
    }
}

fn run(cmd: &[String]) -> Res<()> {
    sys::sh(&cmd.iter().map(|s| s.as_str()).collect::<Vec<_>>()).map(|_| ())
}
