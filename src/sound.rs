//! Sound: speakers, microphone, and the volume of each app.
use crate::core::*;
use crate::sys::{self, Audio, Res, Sound};
use crate::ui;
use adw::prelude::*;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

struct Row {
    pick: gtk::CheckButton,
    badge: gtk::Image,
}

struct Part {
    group: adw::PreferencesGroup,
    icon: &'static str,
    volume: Slider,
    mute: Toggle,
    rows: Rows,
    picks: RefCell<Vec<Row>>,
    key: RefCell<Option<Vec<(u64, String, String)>>>,
}

/// Once the slider has come to rest.
pub fn ding_soon() {
    thread_local!(static TURN: Cell<u32> = const { Cell::new(0) });
    let turn = TURN.get().wrapping_add(1);
    TURN.set(turn);
    glib::timeout_add_local_once(Duration::from_millis(250), move || if TURN.get() == turn { in_thread(sys::ding, |_| {}) });
}

pub struct SoundPage {
    base: Base,
    out: Part,
    mic: Part,
    apps: adw::PreferencesGroup,
    app_rows: RefCell<Vec<(u64, Slider)>>,
    none: adw::ActionRow,
    head: Option<Head>, // only in the menu
}

impl Page for SoundPage {
    type State = Sound;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<Sound> + Send> {
        Box::new(sys::sound_state)
    }

    fn show(self: &Rc<Self>, s: Sound) {
        for (part, items, name) in [(&self.out, &s.sinks, &s.sink), (&self.mic, &s.sources, &s.source)] {
            let chosen = items.iter().position(|x| x.node == *name).unwrap_or(0);
            self.devices(part, items, chosen);
            part.volume.row.set_sensitive(!items.is_empty());
            part.mute.row.set_sensitive(!items.is_empty());
            if self.head.is_some() {
                part.group.set_visible(items.len() > 1); // nothing to choose from
            }
            if let Some(x) = items.get(chosen) {
                part.volume.put(x.volume.min(100.0));
                part.mute.set(x.mute);
            }
        }
        if let Some(h) = &self.head {
            let x = s.sinks.iter().find(|x| x.node == s.sink).or(s.sinks.first());
            let text = match x {
                None => "No speakers".into(),
                Some(x) => format!("{} · {}", if x.port.is_empty() { &x.name } else { &x.port }, if x.mute { "muted".into() } else { format!("{:.0}%", x.volume) }),
            };
            h.set(x.is_some_and(|x| !x.mute), x.is_some(), &text);
            self.apps.set_visible(!s.apps.is_empty());
        }
        let mut rows = self.app_rows.borrow_mut();
        rows.retain(|(id, r)| {
            let live = s.apps.iter().any(|a| a.id == *id);
            if !live {
                self.apps.remove(&r.row);
            }
            live
        });
        for a in &s.apps {
            if !rows.iter().any(|r| r.0 == a.id) {
                let r = Slider::new(&self.apps, "", "", 0.0);
                if self.head.is_some() { r.narrow() }
                let (me, id) = (self.clone(), a.id.to_string());
                r.connect(move |v| me.volume(id.clone(), v));
                rows.push((a.id, r));
            }
            let r = &rows.iter().find(|r| r.0 == a.id).unwrap().1;
            r.row.set_title(&a.name);
            r.row.set_subtitle(&if a.media == a.name { String::new() } else { a.media.chars().take(60).collect() });
            r.put(a.volume.min(100.0));
        }
        self.none.set_visible(s.apps.is_empty());
    }
}

impl SoundPage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        Self::make(host, None)
    }

    /// `head` is the top of the menu; without it this is the page of the Settings app.
    pub fn make(host: &Rc<Host>, head: Option<Head>) -> Rc<Self> {
        let small = head.is_some();
        let base = Base::new(host);
        let part = |title: &str, icon: &'static str| {
            let group = base.group(title, "");
            let g = base.group("", "");
            Part { group, icon, volume: Slider::new(&g, if small && title != "Output" { title } else { "Volume" }, icon, 0.0), mute: Toggle::new(&g, "Mute", ""), rows: Rows::default(),
                   picks: RefCell::default(), key: RefCell::default() }
        };
        let out = part("Output", "audio-speakers-symbolic");
        let ding = Toggle::new(&base.group("", ""), "Sound when the volume changes", "Lets you hear how loud it is");
        ding.set(sys::prefs().ding);
        ding.connect(|on| in_thread(move || sys::save_prefs(&sys::Prefs { ding: on, ..sys::prefs() }), |_| {}));
        base.find("Sound when the volume changes", &ding.row);
        ding.row.set_visible(!small);
        let mic = part("Microphone", "audio-input-microphone-symbolic");
        let test = ui::text_button("Play test sound");
        out.group.set_header_suffix(Some(&test));
        let apps = base.group("Apps playing sound", "");
        let none = note_row("Nothing is playing");
        apps.add(&none);
        let more = base.group("More", "");
        if small {
            more.set_visible(false);
            out.group.set_header_suffix(None::<&gtk::Widget>);
            out.volume.narrow();
            mic.volume.narrow();
            out.mute.row.set_visible(false); // the switch at the top does this
            mic.mute.row.set_visible(false);
        }
        base.link(&more, "Advanced sound settings", "Bluetooth audio quality, ports, louder than 100%", "multimedia-volume-control-symbolic", "pavucontrol");
        let me = Rc::new(SoundPage { base, out, mic, apps, app_rows: RefCell::default(), none, head });
        if let Some(h) = &me.head {
            let p = me.clone();
            h.connect(move |on| p.act(move || sys::sh(&["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", if on { "0" } else { "1" }]).map(|_| ()), None));
        }
        for (part, target) in [(&me.out, "@DEFAULT_AUDIO_SINK@"), (&me.mic, "@DEFAULT_AUDIO_SOURCE@")] {
            let p = me.clone();
            part.volume.connect(move |v| p.volume(target.into(), v));
            let p = me.clone();
            part.mute.connect(move |on| p.act(move || sys::sh(&["wpctl", "set-mute", target, if on { "1" } else { "0" }]).map(|_| ()), None));
        }
        let p = me.clone();
        test.connect_clicked(move |_| {
            let p = p.clone();
            in_thread(|| sys::sh(&["pw-play", "/usr/share/sounds/freedesktop/stereo/complete.oga"]),
                      move |r| if let Err(e) = r { p.base.host.toast(&format!("Couldn't play it: {e}")) });
        });
        me.every(2);
        me
    }

    fn volume(self: &Rc<Self>, target: String, v: f64) {
        let me = self.clone();
        if target == "@DEFAULT_AUDIO_SINK@" { ding_soon() }
        in_thread(move || sys::set_volume(&target, v), move |r| if let Err(e) = r { me.base.host.toast(&e) });
    }

    fn devices(self: &Rc<Self>, part: &Part, items: &[Audio], chosen: usize) {
        let key: Vec<_> = items.iter().map(|x| (x.id, x.name.clone(), x.port.clone())).collect();
        if part.key.borrow().as_ref() != Some(&key) {
            part.key.replace(Some(key));
            let (mut rows, mut picks): (Vec<gtk::Widget>, Vec<Row>) = (vec![], vec![]);
            for x in items {
                let r = if x.port.is_empty() { row(&x.name, "") } else { row(&x.port, &x.name) };
                let pick = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
                pick.set_group(picks.first().map(|p| &p.pick));
                let badge = ui::badge(part.icon, "off", true);
                r.add_prefix(&badge);
                r.add_suffix(&pick);
                r.set_activatable(true);
                // The row does the work; the button only shows the choice.
                pick.set_can_target(false);
                pick.set_focusable(false);
                let (me, id) = (self.clone(), x.id.to_string());
                r.connect_activated(move |_| {
                    let id = id.clone();
                    me.act(move || sys::sh(&["wpctl", "set-default", &id]).map(|_| ()), None);
                });
                rows.push(r.upcast());
                picks.push(Row { pick, badge });
            }
            if rows.is_empty() {
                rows.push(note_row("No device found").upcast());
            }
            part.rows.set(&part.group, rows);
            part.picks.replace(picks);
        }
        for (i, r) in part.picks.borrow().iter().enumerate() {
            r.pick.set_active(i == chosen);
            ui::set_badge(&r.badge, "sound", i == chosen);
        }
    }
}
