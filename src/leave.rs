//! Lock, sleep, log out, restart and shut down. Nothing is ever just gray: what can't work here isn't shown,
//! and what has to wait says for whom.
use crate::core::in_thread;
use crate::menu::X11;
use crate::sys::{self, Res};
use crate::ui;
use adw::prelude::*;
use gtk::glib::{self, variant::ToVariant, Variant};
use gtk::{gdk, gio};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way { Lock, Sleep, Hibernate, Switch, LogOut, Restart, ShutDown }
use Way::*;

struct Look { way: Way, id: &'static str, title: &'static str, icon: &'static str, color: &'static str, key: char }
const WAYS: [Look; 7] = [
    Look { way: Lock, id: "lock", title: "Lock", icon: "system-lock-screen-symbolic", color: "wifi", key: 'l' },
    Look { way: Sleep, id: "sleep", title: "Sleep", icon: "weather-clear-night-symbolic", color: "bluetooth", key: 's' },
    Look { way: Hibernate, id: "hibernate", title: "Hibernate", icon: "document-save-symbolic", color: "display", key: 'h' },
    Look { way: Switch, id: "switch", title: "Switch user", icon: "system-users-symbolic", color: "storage", key: 'w' },
    Look { way: LogOut, id: "logout", title: "Log out", icon: "system-log-out-symbolic", color: "hotspot", key: 'o' },
    Look { way: Restart, id: "restart", title: "Restart", icon: "system-reboot-symbolic", color: "region", key: 'r' },
    Look { way: ShutDown, id: "shutdown", title: "Shut down", icon: "system-shutdown-symbolic", color: "startup", key: 'u' },
];

impl Way {
    fn look(self) -> &'static Look {
        WAYS.iter().find(|w| w.way == self).unwrap()
    }
    pub fn from_id(id: &str) -> Option<Way> {
        WAYS.iter().find(|w| w.id == id).map(|w| w.way)
    }
    /// The question logind answers, and what a program blocks to stop it.
    fn asks(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Sleep => ("CanSuspend", "sleep"),
            Hibernate => ("CanHibernate", "sleep"),
            Restart => ("CanReboot", "shutdown"),
            ShutDown => ("CanPowerOff", "shutdown"),
            _ => return None,
        })
    }
    fn doing(self) -> &'static str {
        match self { LogOut => "Logging out…", Restart => "Restarting…", _ => "Shutting down…" }
    }
}

// ---------------------------------------------------------------- system ---
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Can { Yes, Wait, No }

/// logind says "yes", "challenge" (asks for a password), "no", "na", or something with "inhibit" while a program blocks it.
pub fn can(answer: &str) -> Can {
    if answer.contains("inhibit") { Can::Wait } else if answer == "yes" || answer == "challenge" { Can::Yes } else { Can::No }
}

fn logind(method: &str, args: Option<&Variant>) -> Result<Variant, glib::Error> {
    sys::call(gio::BusType::System, "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager", method, args)
}

fn session(method: &str, args: Option<&Variant>) -> Result<Variant, glib::Error> {
    sys::call(gio::BusType::Session, "org.xfce.SessionManager", "/org/xfce/SessionManager", "org.xfce.Session.Manager", method, args)
}

/// Without an answer it is better to show a button and report the error than to hide it.
fn ask(way: Way) -> Can {
    let Some((q, _)) = way.asks() else { return Can::Yes };
    logind(q, None).ok().and_then(|v| v.child_value(0).get::<String>()).map(|a| can(&a)).unwrap_or(Can::Yes)
}

type Inhibitor = (String, String, String, String, u32, u32);

/// "apt: Installing updates" for those that really block, not only delay.
pub fn blockers(all: &[Inhibitor], what: &str) -> Vec<String> {
    let mut v: Vec<String> = all.iter().filter(|i| i.3.starts_with("block") && i.0.split(':').any(|w| w == what))
        .map(|i| if i.2.is_empty() { i.1.clone() } else { format!("{}: {}", i.1, i.2) }).collect();
    v.dedup();
    v
}

fn who_blocks(way: Way) -> String {
    let all: Vec<Inhibitor> = logind("ListInhibitors", None).ok().and_then(|v| v.child_value(0).get()).unwrap_or_default();
    let v = blockers(&all, way.asks().map(|a| a.1).unwrap_or(""));
    if v.is_empty() { "Another program is busy".into() } else { v.join("\n") }
}

/// 1 is "idle": nothing is being closed. Nothing at all without XFCE's session manager.
fn state() -> Option<u32> {
    session("GetState", None).ok()?.child_value(0).get()
}
const IDLE: u32 = 1;

pub fn people(passwd: &str) -> usize {
    passwd.lines().filter(|l| {
        let p: Vec<&str> = l.split(':').collect();
        p.len() > 6 && p[2].parse::<u32>().is_ok_and(|u| (1000..60000).contains(&u)) && !p[6].ends_with("nologin") && !p[6].ends_with("/false")
    }).count()
}

struct Now { shown: Vec<(Way, Can)>, busy: bool, name: String, picture: Option<Vec<u8>>, uptime: String }

fn now() -> Now {
    let shown = WAYS.iter().map(|w| w.way).filter(|w| match w {
        Switch => people(&sys::read("/etc/passwd")) > 1,
        // Only where the system knows from which disk to wake up again.
        Hibernate => !matches!(sys::read("/sys/power/resume").as_str(), "" | "0:0"),
        _ => true,
    }).map(|w| (w, ask(w))).filter(|w| w.1 != Can::No).collect();
    let name = glib::real_name().to_string_lossy().split(',').next().unwrap_or("").to_string();
    let name = if name.is_empty() || name == "Unknown" { glib::user_name().to_string_lossy().into_owned() } else { name };
    Now { shown, busy: state().is_some_and(|s| s != IDLE), name, picture: std::fs::read(glib::home_dir().join(".face")).ok(), uptime: sys::nice_hours(sys::uptime_hours()) }
}

#[derive(Debug, PartialEq)]
enum Start { Going, Blocked(String), Failed(String) }

fn begin(way: Way) -> Start {
    if ask(way) == Can::Wait { return Start::Blocked(who_blocks(way)) }
    if matches!(way, LogOut | Restart | ShutDown) && state().is_some_and(|s| s != IDLE) { return Start::Going }
    let r = match way {
        Lock => return sys::launch(&["xflock4"]).map_or_else(Start::Failed, |_| Start::Going),
        Sleep => session("Suspend", None),
        Hibernate => session("Hibernate", None),
        Switch => session("SwitchUser", None),
        LogOut => session("Logout", Some(&(false, true).to_variant())),
        Restart => session("Restart", Some(&(true,).to_variant())),
        ShutDown => session("Shutdown", Some(&(true,).to_variant())),
    };
    match r {
        Ok(_) => Start::Going,
        // It sleeps before it answers, and someone else may have been quicker.
        Err(e) if e.matches(gio::IOErrorEnum::TimedOut) || e.message().contains("idle state") => Start::Going,
        Err(e) => Start::Failed(sys::dbus_text(&e)),
    }
}

/// Without waiting for apps.
fn force(way: Way) -> Res<()> {
    let r = match way {
        LogOut => logind("TerminateSession", Some(&(std::env::var("XDG_SESSION_ID").unwrap_or_else(|_| "auto".into()),).to_variant())),
        Restart => logind("Reboot", Some(&(true,).to_variant())),
        _ => logind("PowerOff", Some(&(true,).to_variant())),
    };
    r.map(|_| ()).map_err(|e| sys::dbus_text(&e))
}

// ---------------------------------------------------------------- windows ---
pub struct Leave {
    app: adw::Application,
    x11: X11,
    win: RefCell<Option<adw::ApplicationWindow>>,
    /// What is being done now. Pressing again only shows how far it is.
    going: Cell<Option<Way>>,
    opening: Cell<bool>,
}

impl Leave {
    pub fn new(app: &adw::Application) -> Rc<Self> {
        Rc::new(Leave { app: app.clone(), x11: X11::new(), win: RefCell::default(), going: Cell::new(None), opening: Cell::new(false) })
    }

    fn close(&self) {
        if let Some(w) = self.win.take() { w.destroy() }
    }

    fn show(self: &Rc<Self>, w: &adw::ApplicationWindow) {
        self.close();
        let me = Rc::downgrade(self);
        w.connect_close_request(move |w| {   // closed from outside, such as with Alt+F4
            if let Some(m) = me.upgrade() { if m.win.borrow().as_ref() == Some(w) { m.win.take(); } }
            glib::Propagation::Proceed
        });
        w.connect_realize(|w| if let Some(s) = w.surface().and_downcast::<gdkx11::X11Surface>() {
            s.set_skip_taskbar_hint(true);
            s.set_skip_pager_hint(true);
        });
        self.win.replace(Some(w.clone()));
    }

    /// The menu, or closed again if it was open.
    pub fn toggle(self: &Rc<Self>) {
        let open = self.win.borrow().clone();
        if let Some(w) = open {
            return if self.going.get().is_some() { w.present() } else { self.close() };
        }
        if self.opening.replace(true) { return }
        let me = self.clone();
        in_thread(now, move |n| {
            me.opening.set(false);
            if n.busy { me.wait(me.going.get().unwrap_or(ShutDown), true) } else { me.menu(n) }
        });
    }

    fn monitor(&self) -> Option<gdk::Monitor> {
        let at = self.x11.pointer();
        let all: Vec<gdk::Monitor> = gdk::Display::default()?.monitors().iter::<gdk::Monitor>().flatten().collect();
        all.iter().find(|m| m.geometry().contains_point(at.0, at.1)).or(all.first()).cloned()
    }

    fn menu(self: &Rc<Self>, n: Now) {
        let win = adw::ApplicationWindow::builder().application(&self.app).title("Power menu").decorated(false).build();
        win.add_css_class("leave");
        if !WidgetExt::display(&win).is_composited() { win.add_css_class("solid") }

        let card = ui::vbox(ui::px(26.0));
        card.add_css_class("leave-card");
        card.set_halign(gtk::Align::Center);
        card.set_valign(gtk::Align::Center);
        let face = adw::Avatar::new(ui::px(76.0), Some(&n.name), true);
        if let Some(t) = n.picture.and_then(|b| gdk::Texture::from_bytes(&glib::Bytes::from_owned(b)).ok()) { face.set_custom_image(Some(&t)) }
        let who = ui::vbox(6);
        let (name, up) = (ui::label(&n.name, &["leave-name"]), ui::label(&format!("On for {}", n.uptime), &["dim-label"]));
        for l in [&name, &up] { l.set_halign(gtk::Align::Center); who.append(l) }
        card.append(&face);
        card.append(&who);

        let note = ui::label("", &["dim-label"]);
        note.set_wrap(true);
        note.set_justify(gtk::Justification::Center);
        note.set_halign(gtk::Align::Center);
        note.set_max_width_chars(60);
        let row = ui::hbox(ui::px(10.0));
        row.set_halign(gtk::Align::Center);
        for (way, can) in &n.shown {
            let (way, l) = (*way, way.look());
            let b = ui::vbox(10);
            let icon = ui::badge(l.icon, l.color, false);
            icon.set_pixel_size(ui::px(30.0));
            icon.add_css_class("leave-icon");
            icon.set_halign(gtk::Align::Center);
            let title = ui::label(l.title, &["leave-title"]);
            let hint = ui::label(&if *can == Can::Wait { "Has to wait".into() } else { l.key.to_uppercase().to_string() }, &[if *can == Can::Wait { "leave-wait" } else { "leave-key" }]);
            for w in [icon.upcast_ref::<gtk::Widget>(), title.upcast_ref(), hint.upcast_ref()] {
                w.set_halign(gtk::Align::Center);
                b.append(w);
            }
            let b = gtk::Button::builder().child(&b).css_classes(["flat", "leave-button"]).width_request(ui::px(116.0)).build();
            b.update_property(&[gtk::accessible::Property::Label(l.title)]);
            let me = self.clone();
            b.connect_clicked(move |_| me.start(way));
            row.append(&b);
        }
        card.append(&row);
        note.set_label("Esc to go back");
        card.append(&note);
        let all = gtk::Box::builder().hexpand(true).vexpand(true).halign(gtk::Align::Fill).build();
        card.set_hexpand(true);
        all.append(&card);
        win.set_content(Some(&all));
        ui::hand(&win);

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (me, shown) = (self.clone(), n.shown.clone());
        keys.connect_key_pressed(move |_, k, _, held| {
            if k == gdk::Key::Escape {
                me.close();
                return glib::Propagation::Stop;
            }
            let plain = !held.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK);
            let c = k.to_unicode().map(|c| c.to_ascii_lowercase());
            match shown.iter().find(|w| plain && Some(w.0.look().key) == c) {
                Some(w) => { me.start(w.0); glib::Propagation::Stop }
                None => glib::Propagation::Proceed,
            }
        });
        win.add_controller(keys);
        // A click beside the card goes back.
        let click = gtk::GestureClick::new();
        let (me, c) = (self.clone(), card.clone());
        click.connect_released(move |g, _, x, y| {
            let Some(w) = g.widget() else { return };
            if c.compute_bounds(&w).is_some_and(|b| !b.contains_point(&gtk::graphene::Point::new(x as f32, y as f32))) { me.close() }
        });
        win.add_controller(click);
        self.show(&win);
        match self.monitor() { Some(m) => win.fullscreen_on_monitor(&m), None => win.fullscreen() }
        win.set_opacity(0.0);
        win.present();
        if let Some(b) = row.first_child() { b.grab_focus(); }
        let w = win.clone();
        adw::TimedAnimation::new(&win, 0.0, 1.0, 160, adw::CallbackAnimationTarget::new(move |v| w.set_opacity(v))).play();
    }

    /// Do it. Whatever happens, there is something to see.
    pub fn start(self: &Rc<Self>, way: Way) {
        if self.going.get().is_some() {
            if let Some(w) = self.win.borrow().as_ref() { w.present() }
            return;
        }
        self.going.set(Some(way));
        self.close();
        let ends = matches!(way, LogOut | Restart | ShutDown);
        if ends { self.wait(way, false) }
        let me = self.clone();
        in_thread(move || begin(way), move |r| {
            match r {
                Start::Going => { if !ends { me.going.set(None) } }
                Start::Blocked(who) => me.message(way, &format!("{} has to wait", way.look().title), &format!("{who}\n\nTry again when it is finished.")),
                Start::Failed(e) => me.message(way, &format!("{} didn't work", way.look().title), &e),
            }
        });
    }

    /// Small and at the top, so that an app asking "Save changes?" stays visible.
    fn small(self: &Rc<Self>, content: &gtk::Box) -> adw::ApplicationWindow {
        let win = adw::ApplicationWindow::builder().application(&self.app).title("Power menu").decorated(false).resizable(false).height_request(ui::px(60.0)).build();
        win.add_css_class("menu");
        content.add_css_class("leave-small");
        content.set_width_request(ui::px(400.0));
        win.set_content(Some(content));
        ui::hand(&win);
        self.show(&win);
        win.set_opacity(0.0);
        self.x11.hide(&win);
        win.present();
        let me = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(80), move || {
            let Some(me) = me.upgrade() else { return };
            let Some(w) = me.win.borrow().clone() else { return };
            if let (Some(s), Some(m)) = (w.surface().and_downcast::<gdkx11::X11Surface>(), me.monitor()) {
                let g = m.geometry();
                me.x11.move_to(s.xid(), g.x() + (g.width() - s.width()) / 2, g.y() + ui::px(60.0));
            }
            w.set_opacity(1.0);
            glib::timeout_add_local_once(Duration::from_millis(40), move || if w.is_visible() { me.x11.show(&w) });
        });
        win
    }

    fn message(self: &Rc<Self>, way: Way, title: &str, text: &str) {
        self.going.set(None);
        let all = ui::vbox(12);
        let (t, b) = (ui::label(title, &["title-3"]), ui::label(text, &[]));
        b.set_ellipsize(gtk::pango::EllipsizeMode::None);
        b.set_wrap(true);
        b.set_max_width_chars(44);
        all.append(&t);
        all.append(&b);
        let row = ui::hbox(8);
        row.set_halign(gtk::Align::End);
        row.set_margin_top(6);
        let (no, again) = (ui::text_button("Close"), ui::text_button("Try again"));
        let me = self.clone();
        no.connect_clicked(move |_| me.close());
        let me = self.clone();
        again.connect_clicked(move |_| me.start(way));
        row.append(&no);
        row.append(&again);
        all.append(&row);
        self.small(&all);
        no.grab_focus();
    }

    /// Shown until the session ends. After a while it offers not to wait any longer.
    fn wait(self: &Rc<Self>, way: Way, other: bool) {
        self.going.set(Some(way));
        let all = ui::vbox(12);
        let top = ui::hbox(14);
        let spin = adw::Spinner::new();
        spin.set_size_request(ui::px(28.0), ui::px(28.0));
        top.append(&spin);
        let words = ui::vbox(3);
        let text = ui::label(if other { "This was already started. Your apps are closing." } else { "Your apps are closing" }, &["dim-label"]);
        text.set_ellipsize(gtk::pango::EllipsizeMode::None);
        text.set_wrap(true);
        text.set_max_width_chars(40);
        words.append(&ui::label(if other { "Just a moment…" } else { way.doing() }, &["title-3"]));
        words.append(&text);
        top.append(&words);
        all.append(&top);
        let now = ui::text_button(&format!("{} now", way.look().title));
        now.add_css_class("destructive-action");
        now.set_halign(gtk::Align::End);
        now.set_visible(false);
        all.append(&now);
        let me = self.clone();
        now.connect_clicked(move |b| {
            b.set_sensitive(false);
            let m = me.clone();
            in_thread(move || force(way), move |r| if let Err(e) = r { m.message(way, "That didn't work", &e) });
        });
        let win = self.small(&all);

        let (me, since, seen, asking) = (Rc::downgrade(self), Instant::now(), Rc::new(Cell::new(other)), Rc::new(Cell::new(false)));
        glib::timeout_add_local(Duration::from_millis(700), move || {
            let Some(m) = me.upgrade() else { return glib::ControlFlow::Break };
            if m.win.borrow().as_ref() != Some(&win) { return glib::ControlFlow::Break }
            if since.elapsed() > Duration::from_secs(10) && !now.is_visible() {
                text.set_label("An app is taking long. Look for a question about unsaved work, or don't wait: what isn't saved is then lost.");
                now.set_visible(true);
            }
            if !asking.replace(true) {
                let (seen, asking, win, since) = (seen.clone(), asking.clone(), win.clone(), since);
                in_thread(state, move |s| {
                    asking.set(false);
                    if m.win.borrow().as_ref() != Some(&win) || m.going.get().is_none() { return }
                    match s {
                        Some(IDLE) if seen.get() => m.message(way, "Nothing was closed", "An app or a question stopped it."),
                        Some(IDLE) if since.elapsed() > Duration::from_secs(40) => m.message(way, "Nothing happened", "The session didn't answer."),
                        Some(IDLE) => {}
                        Some(_) => seen.set(true),
                        None => {}
                    }
                });
            }
            glib::ControlFlow::Continue
        });
    }
}
