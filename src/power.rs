//! Power and battery.
use crate::core::*;
use crate::sys::{self, xf_get, xf_set, Battery, Point, Res, PM, PMB};
use crate::ui;
use adw::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;

const PLUGGED: &str = "When plugged in";
const PROFILES: [&str; 3] = ["power-saver", "balanced", "performance"];
const OFF: [(i64, &str); 7] = [(0, "Never"), (2, "2 minutes"), (5, "5 minutes"), (10, "10 minutes"), (15, "15 minutes"), (30, "30 minutes"), (60, "1 hour")];
/// What closing the lid does, with the numbers of XFCE's power manager.
const LID: [(i64, &str); 3] = [(1, "Sleep"), (3, "Lock only"), (0, "Turn off the screen")];
const SLEEP: [(i64, &str); 5] = [(0, "Never"), (15, "15 minutes"), (30, "30 minutes"), (60, "1 hour"), (120, "2 hours")];

const START: [(i64, &str); 7] = [(1, "1 minute"), (2, "2 minutes"), (5, "5 minutes"), (10, "10 minutes"), (15, "15 minutes"), (30, "30 minutes"), (60, "1 hour")];
const XS: &str = "xfce4-screensaver";

/// XFCE's screensaver. Only its start locks the screen by itself, so without it nothing does.
#[derive(Debug, PartialEq)]
pub struct Away {
    pub on: bool,
    pub start: i64,
    pub lock: bool,
}

impl Away {
    /// What isn't set yet has the screensaver's own default.
    pub fn read(get: impl Fn(&str) -> Option<String>) -> Away {
        let is = |k: &str| get(k).is_none_or(|v| v == "true");
        let on = is("/saver/enabled") && is("/saver/idle-activation/enabled");
        Away { on, start: get("/saver/idle-activation/delay").and_then(|v| v.parse().ok()).unwrap_or(5), lock: on && is("/lock/enabled") && is("/lock/saver-activation/enabled") }
    }
}

fn set_away(on: bool) -> Res<()> {
    if on { xf_set(XS, "/saver/idle-activation/enabled", "bool", "true")? }
    xf_set(XS, "/saver/enabled", "bool", &on.to_string())
}

/// Settings for one power source.
struct Source {
    profile: Option<usize>,
    off: i64,
    sleep: i64,
    lid: i64,
}

pub struct State {
    battery: Option<Battery>,
    history: Vec<Vec<Point>>,
    profile: String,
    lid: bool,
    lock: bool,
    saver: bool,
    sources: [Source; 2],
    away: Option<Away>,
}

struct Rowset {
    group: adw::PreferencesGroup,
    profile: Combo,
    off: Combo,
    sleep: Combo,
    lid: Combo,
}

pub struct PowerPage {
    base: Base,
    top: adw::PreferencesGroup,
    left: gtk::Label,
    health: gtk::Label,
    ring: ui::Ring,
    graph: adw::PreferencesGroup,
    chart: ui::LineChart,
    modes: adw::PreferencesGroup,
    mode: ui::Choice,
    auto: adw::PreferencesGroup,
    sources: [Rowset; 2],
    lock: Toggle,
    saver: Toggle,
    away: Toggle,
    start: Combo,
    autolock: Toggle,
}

fn key(name: &str) -> String {
    format!("{PMB}{name}")
}

fn near(items: &[(i64, &str)], v: i64) -> usize {
    (0..items.len()).min_by_key(|i| (items[*i].0 - v).abs()).unwrap_or(0)
}

impl Page for PowerPage {
    type State = State;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<State> + Send> {
        Box::new(|| {
            let battery = sys::battery();
            let source = |src: &str, off: i64| {
                let num = |k: String, d: i64| xf_get(PM, &key(&k)).and_then(|v| v.parse().ok()).unwrap_or(d);
                Source { profile: xf_get(PM, &key(&format!("profile-on-{src}"))).and_then(|p| PROFILES.iter().position(|x| *x == p)),
                         off: num(format!("dpms-on-{src}-off"), off), sleep: num(format!("inactivity-on-{src}"), 0), lid: num(format!("lid-action-on-{src}"), 3) }
            };
            Ok(State { lid: sys::has_lid().unwrap_or(battery.is_some()), saver: sys::prefs().saver, history: if battery.is_some() { sys::battery_history() } else { vec![] }, battery, profile: sys::profile(),
                       lock: xf_get(PM, &key("lock-screen-suspend-hibernate")).as_deref() == Some("true"),
                       sources: [source("ac", 15), source("battery", 10)],
                       away: sys::has(XS).then(|| Away::read(|k| xf_get(XS, k))) })
        })
    }

    fn show(self: &Rc<Self>, s: State) {
        self.top.set_visible(s.battery.is_some());
        self.graph.set_visible(s.history.iter().any(|r| r.len() > 1));
        if let Some(b) = &s.battery {
            self.left.set_label(&sys::battery_text(b));
            self.ring.update(b.percent);
            self.health.set_visible(b.health.is_some());
            if let Some(h) = b.health {
                let cycles = if b.cycles.is_empty() || b.cycles == "0" { String::new() } else { format!(" · {} charge cycles", b.cycles) };
                self.health.set_label(&format!("Health {}%{cycles}", h.min(100)));
            }
            self.show_history(s.history);
        }
        let modes = !s.profile.is_empty();
        self.mode.root.set_sensitive(modes);
        self.modes.set_description((!modes).then_some("Needs power-profiles-daemon, which isn't installed or doesn't work here"));
        // A computer without a battery is always plugged in.
        let battery = s.battery.is_some();
        self.auto.set_visible(modes || battery);
        self.saver.row.set_visible(battery);
        let [plugged, unplugged] = &self.sources;
        plugged.group.set_title(if battery { PLUGGED } else { "Screen and sleep" });
        unplugged.group.set_visible(battery);
        unplugged.profile.row.set_visible(battery);
        self.mode.select(&s.profile);
        for (r, x) in self.sources.iter().zip(&s.sources) {
            r.profile.row.set_sensitive(modes);
            r.profile.set(x.profile);
            r.off.set(Some(near(&OFF, x.off)));
            r.lid.row.set_visible(s.lid);
            r.lid.set(LID.iter().position(|l| l.0 == x.lid));
            r.sleep.set(Some(if x.sleep < 15 { 0 } else { near(&SLEEP, x.sleep) }));
        }
        self.lock.set(s.lock);
        self.saver.set(s.saver);
        if let Some(a) = s.away {
            self.away.set(a.on);
            self.start.set(Some(near(&START, a.start)));
            self.autolock.set(a.lock);
            self.start.row.set_sensitive(a.on);
            self.autolock.row.set_sensitive(a.on);
            self.autolock.row.set_subtitle(if a.on { "Asks for your password or finger when you come back" } else { "Needs the screensaver. You can still lock with the button." });
        }
    }
}

impl PowerPage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let top = base.group("", "");
        let (left, health, ring) = (ui::label("", &["dim-label"]), ui::label("", &["dim-label"]), ui::Ring::new(104.0));
        hero(&top, &[words(&[&ui::label("Battery", &["big-title"]), &left, &health]).upcast_ref(), ring.area.upcast_ref()], false, 12.0);
        let graph = base.group("Battery level, last 24 hours", "");
        let chart = ui::LineChart::new(150.0);
        hero(&graph, &[chart.area.upcast_ref()], true, 12.0);
        let mode = ui::Choice::new(&[("power-saver", "battery-symbolic", "Power saver", "Longest battery life"),
                                     ("balanced", "power-profile-balanced-symbolic", "Balanced", "For everyday use"),
                                     ("performance", "power-profile-performance-symbolic", "Performance", "Fastest, uses more power")]);
        let modes = base.group("Power mode", "");
        modes.add(&mode.root);
        base.find("Power mode", &mode.root);
        let auto = base.group("Change the mode by itself", "");
        let names = ["Power saver", "Balanced", "Best performance"];
        let sources = [PLUGGED, "On battery"].map(|t| (t, Combo::new(&auto, t, "", &names))).map(|(t, profile)| {
            let g = base.group(t, "");
            Rowset { profile, off: Combo::new(&g, "Turn off the screen after", "", &OFF.map(|x| x.1)), sleep: Combo::new(&g, "Sleep after", "", &SLEEP.map(|x| x.1)),
                     lid: Combo::new(&g, "When I close the lid", "", &LID.map(|x| x.1)), group: g }
        });
        let saver = Toggle::new(&auto, "Power saver at 20%", "Goes back when you plug in");
        let g = base.group("Screensaver", "");
        g.set_visible(sys::has(XS));
        let away = Toggle::new(&g, "Screensaver", "Covers the screen when you don't use the computer");
        let start = Combo::new(&g, "Start after", "", &START.map(|x| x.1));
        let autolock = Toggle::new(&g, "Lock when it starts", "");
        let more = base.group("More", "");
        let lock = Toggle::new(&more, "Lock when sleeping", "Ask for your password or finger after waking up");
        base.link(&more, "Advanced power settings", "Lid, power button, low battery", "preferences-system-power-symbolic", "xfce4-power-manager-settings");
        let me = Rc::new(PowerPage { base, top, left, health, ring, graph, chart, modes, mode, auto, sources, lock, saver, away, start, autolock });
        let p = me.clone();
        me.mode.connect(move |k| {
            let k = k.to_string();
            p.act(move || sys::sh(&["powerprofilesctl", "set", &k]).map(|_| ()), None);
        });
        for (r, src) in me.sources.iter().zip(["ac", "battery"]) {
            let p = me.clone();
            r.profile.connect(move |i| p.act(move || xf_set(PM, &key(&format!("profile-on-{src}")), "string", PROFILES[i.min(2)]), None));
            let p = me.clone();
            r.off.connect(move |i| p.act(move || {
                let m = OFF[i].0.to_string();
                xf_set(PM, &key("dpms-enabled"), "bool", "true")?;
                xf_set(PM, &key(&format!("dpms-on-{src}-sleep")), "uint", &m)?;
                xf_set(PM, &key(&format!("dpms-on-{src}-off")), "uint", &m)
            }, None));
            let p = me.clone();
            r.lid.connect(move |i| p.act(move || xf_set(PM, &key(&format!("lid-action-on-{src}")), "uint", &LID[i].0.to_string()), None));
            let p = me.clone();
            r.sleep.connect(move |i| p.act(move || xf_set(PM, &key(&format!("inactivity-on-{src}")), "uint", &SLEEP[i].0.to_string()), None));
        }
        let p = me.clone();
        me.lock.connect(move |on| p.act(move || xf_set(PM, &key("lock-screen-suspend-hibernate"), "bool", &on.to_string()), None));
        let p = me.clone();
        me.saver.connect(move |on| p.act(move || sys::save_prefs(&sys::Prefs { saver: on, ..sys::prefs() }), None));
        let p = me.clone();
        me.away.connect(move |on| {
            if on || !p.autolock.get() { return p.act(move || set_away(on), None) }
            // Off also means that the screen no longer locks by itself, which is easy to miss.
            // Put back a moment later: a change made while GTK still reports this one would count as a click.
            let q = p.clone();
            gtk::glib::idle_add_local_once(move || q.away.set(true));
            let q = p.clone();
            confirm(&p.base.host.win, "Turn off the screensaver?", "The screen will also stop locking by itself when you leave. The lock button and locking when it sleeps still work.",
                    "Turn off", move || {
                q.away.set(false);
                q.act(|| set_away(false), None);
            });
        });
        let p = me.clone();
        me.start.connect(move |i| p.act(move || xf_set(XS, "/saver/idle-activation/delay", "int", &START[i].0.to_string()), None));
        let p = me.clone();
        me.autolock.connect(move |on| p.act(move || {
            if on { xf_set(XS, "/lock/enabled", "bool", "true")? }
            xf_set(XS, "/lock/saver-activation/enabled", "bool", &on.to_string())
        }, None));
        me.every(5);
        me
    }

    fn show_history(&self, runs: Vec<Vec<Point>>) {
        let now = sys::now();
        let first = now - 86400;
        let offset = gtk::glib::DateTime::from_unix_local(first).map(|d| d.utc_offset().as_seconds()).unwrap_or(0);
        let step = 6 * 3600;
        let mut t = first - (first + offset).rem_euclid(step) + step;
        let mut ticks = vec![];
        while t <= now {
            ticks.push((t as f64, sys::clock(t)));
            t += step;
        }
        let states: HashMap<i64, u32> = runs.iter().flatten().map(|p| (p.0, p.2)).collect();
        self.chart.update(ui::ChartData {
            series: vec![ui::Series { name: "Battery", color: ui::BLUE,
                                      runs: runs.iter().map(|r| r.iter().filter(|p| p.0 >= first).map(|p| (p.0 as f64, p.1)).collect()).collect() }],
            x0: first as f64, x1: now as f64, top: 100.0, xticks: ticks,
            yticks: vec![(0.0, "0%".into()), (50.0, "50%".into()), (100.0, "100%".into())],
            tip: Box::new(move |near| {
                let (t, v) = near[0].1;
                let how = match states.get(&(t as i64)) { Some(1) => "charging", Some(2) => "on battery", Some(4) => "full", _ => "plugged in" };
                format!("{}  {v:.0}%, {how}", sys::clock(t as i64))
            }),
        });
    }
}

/// The battery menu in the top bar.
pub struct BatteryMenu {
    base: Base,
    top: adw::PreferencesGroup,
    big: gtk::Label,
    state: gtk::Label,
    health: gtk::Label,
    ring: ui::Ring,
    bright: Slider,
    mode: ui::Choice,
}

impl Page for BatteryMenu {
    type State = (Option<Battery>, String, f64);
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<Self::State> + Send> {
        Box::new(|| Ok((sys::battery(), sys::profile(), sys::get_brightness())))
    }
    fn show(self: &Rc<Self>, (battery, profile, bright): Self::State) {
        self.top.set_visible(battery.is_some());
        if let Some(b) = battery {
            let text = sys::battery_text(&b);
            let (state, time) = text.split_once(" · about ").unwrap_or((&text, ""));
            self.big.set_label(if time.is_empty() { state } else { time });
            self.state.set_label(state);
            self.state.set_visible(!time.is_empty());
            self.health.set_visible(b.health.is_some());
            self.health.set_label(&format!("Health {}%", b.health.unwrap_or(0).min(100)));
            self.ring.update(b.percent);
        }
        self.mode.root.set_sensitive(!profile.is_empty());
        self.mode.select(&profile);
        self.bright.put(bright);
    }
}

impl BatteryMenu {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let top = base.group("", "");
        let (big, state, health, ring) = (ui::label("", &["title-3"]), ui::label("", &["dim-label"]), ui::label("", &["dim-label"]), ui::Ring::new(84.0));
        hero(&top, &[words(&[&big, &state, &health]).upcast_ref(), ring.area.upcast_ref()], false, 12.0);
        let g = base.group("", "");
        let bright = Slider::new(&g, "Brightness", "display-brightness-symbolic", 1.0);
        bright.narrow();
        g.set_visible(sys::backlight().is_some());
        bright.connect(|v| in_thread(move || sys::set_brightness(v), |_| {}));
        let mode = ui::Choice::new(&[("power-saver", "battery-symbolic", "Saver", ""), ("balanced", "power-profile-balanced-symbolic", "Balanced", ""),
                                     ("performance", "power-profile-performance-symbolic", "Fast", "")]);
        base.group("Power mode", "").add(&mode.root);
        let me = Rc::new(BatteryMenu { base, top, big, state, health, ring, bright, mode });
        let p = me.clone();
        me.mode.connect(move |k| {
            let k = k.to_string();
            p.act(move || sys::sh(&["powerprofilesctl", "set", &k]).map(|_| ()), None);
        });
        me.every(3);
        me
    }
}
