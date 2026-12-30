//! Home: everyday switches. Its state also feeds the status lines in the sidebar.
use crate::bluetooth::BluetoothPage;
use crate::core::*;
use crate::hotspot::HotspotPage;
use crate::sys::{self, Battery, Disk, Night, Res};
use crate::ui::{self, Stat, Tile};
use adw::prelude::*;
use gtk::glib;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

pub struct State {
    has_wifi: bool,
    wifi_on: bool,
    ssid: String,
    hotspot: bool,
    volume: Option<f64>,
    muted: bool,
    bright: f64,
    battery: Option<Battery>,
    night: Night,
    profile: String,
    mem: (f64, f64),
    disk: Disk,
    updates: Option<usize>,
    model: String,
    os: String,
    up: f64,
}

pub struct HomePage {
    base: Base,
    bt: Option<Rc<BluetoothPage>>,
    hs: Rc<HotspotPage>,
    status: HashMap<&'static str, gtk::Label>,
    about: gtk::Label,
    life: gtk::Label,
    ring: ui::Ring,
    wifi: Tile,
    bluetooth: Tile,
    hotspot: Tile,
    night: Tile,
    saver: Tile,
    sound: Tile,
    bright: Slider,
    volume: Slider,
    disk: Stat,
    mem: Stat,
    update: Stat,
}

impl Page for HomePage {
    type State = State;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<State> + Send> {
        Box::new(|| {
            let (wifi, act, vol, profile) = std::thread::scope(|t| {
                let a = t.spawn(sys::wifi_on);
                let b = t.spawn(|| sys::sh(&["nmcli", "-t", "-f", "NAME,TYPE,DEVICE", "con", "show", "--active"]));
                let c = t.spawn(|| sys::try_sh(&["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"]));
                let d = t.spawn(sys::profile);
                (a.join().unwrap(), b.join().unwrap(), c.join().unwrap(), d.join().unwrap())
            });
            let act = sys::nmcli_rows(&act?);
            let ssid = act.iter().find(|r| r.len() > 2 && r[1] == "802-11-wireless" && r[2] != sys::AP).map(|r| r[0].clone());
            Ok(State { has_wifi: sys::has_wifi(), wifi_on: wifi?, ssid: ssid.unwrap_or_default(), hotspot: act.iter().any(|r| r.last().is_some_and(|d| d == sys::AP)),
                       volume: vol.split_whitespace().find_map(|w| w.parse::<f64>().ok()).map(|v| v * 100.0), muted: vol.contains("MUTED"),
                       bright: sys::get_brightness(), battery: sys::battery(), night: sys::night_conf(), profile, mem: sys::memory(),
                       disk: sys::disk(), updates: sys::updates_ready(), model: sys::model(), os: sys::os_name(), up: sys::uptime_hours() })
        })
    }

    fn show(self: &Rc<Self>, s: State) {
        self.about.set_label(if s.model.is_empty() { &s.os } else { &s.model });
        self.life.set_label(&match &s.battery {
            Some(b) => sys::battery_text(b),
            None => format!("{} · on for {}", s.os, sys::nice_hours(s.up)),
        });
        self.ring.area.set_visible(s.battery.is_some());
        if let Some(b) = &s.battery {
            self.ring.update(b.percent);
        }
        let (bt_on, bt_text) = self.bt.as_ref().map(|b| b.summary()).unwrap_or((None, "Not available".into()));
        let wifi = if !s.has_wifi { "Not available" } else if !s.wifi_on { "Off" } else if s.ssid.is_empty() { "Not connected" } else { &s.ssid };
        let hotspot = if !s.has_wifi { "Not available" } else if s.hotspot { "On" } else { "Off" };
        let sound = match s.volume {
            None => "No speakers".into(),
            Some(_) if s.muted => "Muted".into(),
            Some(v) => format!("{v:.0}%"),
        };
        let power = s.battery.as_ref().map(|b| format!("{}%{}", b.percent, if b.state == "Charging" { " · charging" } else { "" })).unwrap_or_default();
        let system = match s.updates { Some(0) => "Up to date".into(), Some(1) => "1 update ready".into(), Some(n) => format!("{n} updates ready"), None => String::new() };
        self.wifi.update(s.has_wifi && s.wifi_on, wifi, s.has_wifi);
        self.bluetooth.update(bt_on == Some(true), &bt_text, bt_on.is_some());
        if !self.hs.working() {
            self.hotspot.update(s.has_wifi && s.hotspot, hotspot, s.has_wifi);
        }
        let n = &s.night;
        let when = if !n.on { "Off".into() } else if n.always { "All day".into() } else { format!("{:02}:00 to {:02}:00", n.from, n.to) };
        self.night.update(n.on, &when, sys::has("redshift"));
        let saving = s.profile == "power-saver";
        self.saver.update(saving, if saving { "On" } else { "Off" }, !s.profile.is_empty());
        self.sound.update(s.volume.is_some() && !s.muted, &sound, s.volume.is_some());
        self.bright.put(s.bright);
        self.volume.put(s.volume.unwrap_or(0.0).min(100.0));
        self.volume.row.set_sensitive(s.volume.is_some());
        show_storage(&self.mem, &self.disk, s.mem, &s.disk);
        let (count, note) = match s.updates { Some(0) => ("None".into(), "in the last check"), Some(n) => (n.to_string(), "ready to install"), None => ("–".to_string(), "not counted here") };
        self.update.update(&count, note, 0.0, false);
        for (name, text) in [("wifi", wifi), ("bluetooth", &bt_text), ("hotspot", hotspot), ("sound", &sound), ("power", &power),
                             ("display", if n.on { "Night light on" } else { "" }), ("system", &system)] {
            if let Some(l) = self.status.get(name) {
                l.set_label(text);
                l.set_visible(!text.is_empty());
            }
        }
    }
}

pub fn show_storage(mem: &Stat, disk: &Stat, (used, total): (f64, f64), d: &Disk) {
    let full = 100.0 * d.used / d.total;
    disk.update(&format!("{} free", sys::short(d.free)), &format!("of {}", sys::short(d.total)), full, full > 90.0);
    let part = 100.0 * used / total.max(1.0);
    mem.update(&format!("{} used", sys::short(used)), &format!("of {}", sys::short(total)), part, part > 90.0);
}

impl HomePage {
    pub fn new(host: &Rc<Host>, bt: Option<Rc<BluetoothPage>>, hs: Rc<HotspotPage>, status: HashMap<&'static str, gtk::Label>) -> Rc<Self> {
        let base = Base::new(host);
        let name = ui::label(&glib::host_name(), &["big-title"]);
        let (about, life, ring) = (ui::label("", &["dim-label"]), ui::label("", &["dim-label"]), ui::Ring::new(88.0));
        hero(&base.group("", ""), &[words(&[&name, &about, &life]).upcast_ref(), ring.area.upcast_ref()], false, 12.0);

        let g = base.group("Quick settings", "");
        let flow = ui::grid(2, 3);
        let tile = |title: &str, icon: &str, kind: &str| {
            let t = Tile::new(title, icon, kind);
            ui::put(&flow, &t.root);
            base.find(title, &t.root);
            t
        };
        let wifi = tile("Wi-Fi", "network-wireless-symbolic", "wifi");
        let bluetooth = tile("Bluetooth", "bluetooth-symbolic", "bluetooth");
        let hotspot = tile("Hotspot", "network-wireless-hotspot-symbolic", "hotspot");
        let night = tile("Night light", "night-light-symbolic", "display");
        let saver = tile("Power saver", "battery-symbolic", "power");
        let sound = tile("Sound", "audio-volume-high-symbolic", "sound");
        g.add(&flow);

        let g = base.group("", "");
        let bright = Slider::new(&g, "Brightness", "display-brightness-symbolic", 1.0);
        bright.row.set_visible(sys::backlight().is_some());
        let volume = Slider::new(&g, "Volume", "audio-volume-high-symbolic", 0.0);

        let g = base.group("This computer", "");
        let flow = ui::grid(2, 3);
        let stat = |name: &str, icon: &str| {
            let s = Stat::new(name, icon);
            ui::put(&flow, &s.root);
            let h = host.clone();
            let page = if name == "Storage" { "storage" } else { "system" };
            s.root.connect_clicked(move |_| h.go(page));
            s
        };
        let disk = stat("Storage", "drive-harddisk-symbolic");
        let mem = stat("Memory", "computer-symbolic");
        let update = stat("Updates", "software-update-available-symbolic");
        update.bar.set_visible(false);
        g.add(&flow);

        let me = Rc::new(HomePage { base, bt, hs, status, about, life, ring, wifi, bluetooth, hotspot, night, saver, sound, bright, volume, disk, mem, update });
        let open = |p: &'static str| {
            let h = host.clone();
            move || h.go(p)
        };
        let p = me.clone();
        me.wifi.connect(move |on| p.act(move || sys::sh(&["nmcli", "radio", "wifi", if on { "on" } else { "off" }]).map(|_| ()), None), open("wifi"));
        let p = me.clone();
        me.bluetooth.connect(move |on| if let Some(b) = &p.bt {
            b.set_power(on);
            let p = p.clone();
            glib::timeout_add_local_once(Duration::from_millis(900), move || p.refresh());
        }, open("bluetooth"));
        let p = me.clone();
        me.hotspot.connect(move |on| {
            p.hotspot.update(on, if on { "Turning on…" } else { "Turning off…" }, false);
            p.hs.switch(on);
        }, open("hotspot"));
        let p = me.clone();
        me.hs.on_done(move || p.refresh());
        let p = me.clone();
        me.night.connect(move |on| p.act(move || sys::night_save(|n| n.on = on), None), open("display"));
        let p = me.clone();
        me.saver.connect(move |on| p.act(move || {
            let mode = if on { "power-saver".into() } else { sys::usual_profile() };
            sys::sh(&["powerprofilesctl", "set", &mode]).map(|_| ())
        }, None), open("power"));
        let p = me.clone();
        me.sound.connect(move |on| p.act(move || sys::sh(&["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", if on { "0" } else { "1" }]).map(|_| ()), None), open("sound"));
        me.bright.connect(|v| in_thread(move || sys::set_brightness(v), |_| {}));
        me.volume.connect(|v| {
            crate::sound::ding_soon();
            in_thread(move || sys::set_volume("@DEFAULT_AUDIO_SINK@", v), |_| {})
        });
        let p = me.clone();
        glib::timeout_add_seconds_local(5, move || {
            let h = &p.base.host;
            if h.win.is_active() || h.showing(&p.base.page) {
                p.refresh();
            }
            glib::ControlFlow::Continue
        });
        me
    }
}
