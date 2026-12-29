//! The icons of the top bar. XFCE's "Generic Monitor" shows what `bar-status` prints, and that only
//! prints a small file. The files are written here, and only when something changed.
use crate::bluetooth::BluetoothPage;
use crate::core::in_thread;
use crate::hotspot::HotspotPage;
use crate::sys::{self, Battery};
use gio::BusType;
use gtk::{gio, glib, prelude::*};
use std::cell::Cell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Duration;

extern "C" {
    fn prctl(option: i32, arg: u64, ...) -> i32;
}

static SHOWN: Mutex<Option<HashMap<&'static str, String>>> = Mutex::new(None);

/// Ask the top bar to run a command of its icons again.
pub fn refresh(command: &str) {
    for line in sys::try_sh(&["xfconf-query", "-c", "xfce4-panel", "-lv"]).lines() {
        let Some(rest) = line.strip_prefix("/plugins/plugin-").filter(|l| l.contains("/command ") && l.trim_end().ends_with(command)) else { continue };
        let args = (format!("genmon-{}", rest.split('/').next().unwrap_or("")), "refresh", true.to_variant()).to_variant();
        let _ = sys::call(BusType::Session, "org.xfce.Panel", "/org/xfce/Panel", "org.xfce.Panel", "PluginEvent", Some(&args));
    }
}

/// What the panel shows: icon, optional text next to it, and the text under the pointer.
pub fn item(name: &str, icon: &str, text: &str, tip: &str) -> String {
    let click = format!("{} --menu {name}", sys::app_file());
    let label = if text.is_empty() { String::new() } else { format!("<txt>{text}</txt><txtclick>{click}</txtclick>") };
    format!("<icon>{icon}</icon><iconclick>{click}</iconclick>{label}<tool>{}</tool>\n", glib::markup_escape_text(tip))
}

fn put(name: &'static str, icon: &str, text: &str, tip: &str) {
    let new = item(name, icon, text, tip);
    {
        let mut all = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        let all = all.get_or_insert_with(HashMap::new);
        if all.get(name) == Some(&new) {
            return;
        }
        let dir = glib::user_runtime_dir().join("xettings");
        let tmp = dir.join(format!(".{name}"));
        if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&tmp, &new)).and_then(|_| std::fs::rename(&tmp, dir.join(name))).is_err() {
            return;
        }
        all.insert(name, new);
    }
    refresh(&format!("bar-status {name}"));
}

pub fn battery_look(b: &Battery) -> (String, String) {
    let level = ((b.percent + 5) / 10 * 10).clamp(0, 100);
    let icon = match b.state.as_str() {
        "Full" => "battery-level-100-charged-symbolic".into(),
        "Charging" if level < 100 => format!("battery-level-{level}-charging-symbolic"),
        "Charging" => "battery-level-100-charged-symbolic".into(),
        _ => format!("battery-level-{level}-symbolic"),
    };
    let text = format!("{}%", b.percent);
    let low = b.state == "Discharging" && b.percent <= 15;
    (icon, if low { format!("<span foreground='#e5484d' weight='bold'>{text}</span>") } else { text })
}

fn battery() {
    if let Some(b) = sys::battery() {
        let (icon, text) = battery_look(&b);
        put("battery", &icon, &text, &sys::battery_text(&b));
        save_power(&b);
    }
}

#[derive(Debug, PartialEq)]
pub enum Step { Nothing, Save, Back }

/// Power saver once at 20%, and back when plugged in. A mode chosen by hand meanwhile stays.
pub fn saver_step(b: &Battery, done: bool) -> Step {
    match (b.state == "Discharging", done) {
        (true, false) if b.percent <= 20 => Step::Save,
        (false, true) => Step::Back,
        _ => Step::Nothing,
    }
}

fn save_power(b: &Battery) {
    static DONE: Mutex<(bool, bool)> = Mutex::new((false, false)); // handled, and the mode was changed here
    let mut d = DONE.lock().unwrap_or_else(|e| e.into_inner());
    match saver_step(b, d.0) {
        Step::Save if sys::prefs().saver => {
            let change = matches!(sys::profile().as_str(), "balanced" | "performance");
            *d = (true, change);
            if change && sys::sh(&["powerprofilesctl", "set", "power-saver"]).is_ok() {
                message(0, "battery-low-symbolic", &format!("Battery at {}%", b.percent), "Power saver is on until you plug in.", HashMap::new(), 8000);
            }
        }
        Step::Back => {
            if d.1 && sys::profile() == "power-saver" {
                sys::try_sh(&["powerprofilesctl", "set", &sys::usual_profile()]);
            }
            *d = (false, false);
        }
        _ => {}
    }
}

fn message(last: u32, icon: &str, title: &str, text: &str, hints: HashMap<&str, glib::Variant>, ms: i32) -> Option<u32> {
    let args = ("Settings", last, icon, title, text, Vec::<String>::new(), hints, ms).to_variant();
    let n = "org.freedesktop.Notifications";
    sys::call(BusType::Session, n, "/org/freedesktop/Notifications", n, "Notify", Some(&args)).ok()?.get::<(u32,)>().map(|x| x.0)
}

/// Volume in percent and whether it is muted, from "Volume: 0.40 [MUTED]".
pub fn parse_volume(text: &str) -> Option<(f64, bool)> {
    text.split_whitespace().find_map(|w| w.parse::<f64>().ok()).map(|v| ((v * 100.0).round(), text.contains("MUTED")))
}

fn volume_of(target: &str) -> Option<(f64, bool)> {
    parse_volume(&sys::try_sh(&["wpctl", "get-volume", target]))
}

pub fn volume_icon(v: f64, muted: bool) -> &'static str {
    match v {
        _ if muted || v < 1.0 => "audio-volume-muted-symbolic",
        v if v < 34.0 => "audio-volume-low-symbolic",
        v if v < 67.0 => "audio-volume-medium-symbolic",
        _ => "audio-volume-high-symbolic",
    }
}

fn sound() {
    match volume_of("@DEFAULT_AUDIO_SINK@") {
        Some((v, muted)) => put("sound", volume_icon(v, muted), "", &if muted { "Sound: muted".into() } else { format!("Sound: {v:.0}%") }),
        None => put("sound", "audio-volume-muted-symbolic", "", "No speakers"),
    }
}

fn hotspot() {
    if !sys::has_wifi() {
        put("hotspot", "xettings-hotspot-off-symbolic", "", "No Wi-Fi card found");
        return;
    }
    if let Ok(on) = sys::hotspot_active() {
        put("hotspot", if on { "network-wireless-hotspot-symbolic" } else { "xettings-hotspot-off-symbolic" }, "", if on { "Hotspot is on" } else { "Hotspot is off" });
    }
}

/// Follow the sound system for as long as this program runs.
fn watch_sound() {
    std::thread::spawn(|| loop {
        sound();
        let mut cmd = Command::new("pw-mon");
        cmd.args(["-N", "-o"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        // SAFETY: prctl only sets a flag of the new process: end it together with this one.
        unsafe { cmd.pre_exec(|| { prctl(1, 15); Ok(()) }) };
        let Ok(mut child) = cmd.spawn() else {
            std::thread::sleep(Duration::from_secs(10));
            continue;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let out = child.stdout.take();
        std::thread::spawn(move || {
            for line in BufReader::new(out.expect("piped")).split(b'\n').map_while(Result::ok) {
                let has = |what: &[u8]| line.windows(what.len()).any(|w| w == what);
                // Not every line: asking for the volume makes lines of its own.
                if (has(b"olumes") || has(b"mute") || has(b"default.audio")) && tx.send(()).is_err() {
                    return;
                }
            }
        });
        while rx.recv().is_ok() {
            std::thread::sleep(Duration::from_millis(60));
            while rx.try_recv().is_ok() {}
            sound();
        }
        let _ = child.wait();
        std::thread::sleep(Duration::from_secs(3)); // the sound system restarted
    });
}

pub fn start(bt: Option<Rc<BluetoothPage>>, hs: &Rc<HotspotPage>) {
    watch_sound();
    in_thread(|| { battery(); hotspot() }, |_| {});
    glib::timeout_add_seconds_local(30, || {
        in_thread(battery, |_| {});
        glib::ControlFlow::Continue
    });
    let network = || { hotspot(); refresh("wifi-status") };
    follow("org.freedesktop.UPower", None, battery);
    follow("org.freedesktop.NetworkManager", Some("/org/freedesktop/NetworkManager"), network);
    hs.on_done(|| in_thread(hotspot, |_| {}));
    if let Some(b) = bt {
        let show = {
            let b = b.clone();
            move || {
                let (on, text) = b.summary();
                in_thread(move || match on {
                    Some(true) if text != "On" => put("bluetooth", "bluetooth-paired-symbolic", "", &format!("Bluetooth: {text}")),
                    Some(true) => put("bluetooth", "bluetooth-active-symbolic", "", "Bluetooth is on"),
                    _ => put("bluetooth", "bluetooth-disabled-symbolic", "", "Bluetooth is off"),
                }, |_| {});
            }
        };
        show();
        b.on_change(show);
    }
}

/// Run `work` in the background when a system service reports a change, at most twice a second.
#[allow(deprecated)]
fn follow(service: &str, path: Option<&str>, work: fn()) {
    let Ok(bus) = gio::bus_get_sync(BusType::System, gio::Cancellable::NONE) else { return };
    let waiting = Rc::new(Cell::new(false));
    bus.signal_subscribe(Some(service), Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged"), path, None, gio::DBusSignalFlags::NONE, move |_, _, _, _, _, _| {
        if !waiting.replace(true) {
            let waiting = waiting.clone();
            glib::timeout_add_local_once(Duration::from_millis(500), move || {
                waiting.set(false);
                in_thread(work, |_| {});
            });
        }
    });
}

// ----------------------------------------------------------- keyboard keys ---
pub fn volume_key(what: &str) {
    let (sink, source) = ("@DEFAULT_AUDIO_SINK@", "@DEFAULT_AUDIO_SOURCE@");
    match what {
        "up" => {
            sys::try_sh(&["wpctl", "set-mute", sink, "0"]);
            sys::try_sh(&["wpctl", "set-volume", "-l", "1.0", sink, "5%+"]);
        }
        "down" => { sys::try_sh(&["wpctl", "set-volume", sink, "5%-"]); }
        "mute" => { sys::try_sh(&["wpctl", "set-mute", sink, "toggle"]); }
        "mic" => { sys::try_sh(&["wpctl", "set-mute", source, "toggle"]); }
        _ => return,
    }
    let mic = what == "mic";
    let Some((v, muted)) = volume_of(if mic { source } else { sink }) else { return };
    if !muted && matches!(what, "up" | "down") { sys::ding() }
    let (icon, title) = match (mic, muted) {
        (true, true) => ("microphone-sensitivity-muted-symbolic", "Microphone muted".into()),
        (true, false) => ("audio-input-microphone-symbolic", "Microphone on".into()),
        (_, true) => ("audio-volume-muted-symbolic", "Muted".to_string()),
        _ => (volume_icon(v, false), format!("Volume {v:.0}%")),
    };
    // Each message takes the place of the one before.
    let file = glib::user_runtime_dir().join("xettings").join("volume-message");
    let last: u32 = sys::read(&file).parse().unwrap_or(0);
    let mut hints: HashMap<&str, glib::Variant> = HashMap::from([("transient", true.to_variant())]);
    if !mic {
        hints.insert("value", (if muted { 0 } else { v as i32 }).to_variant());
    }
    if let Some(id) = message(last, icon, &title, "", hints, 1500) {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, id.to_string());
    }
}

/// Play, pause or skip in the app that plays now, else in the first one found.
pub fn media_key(what: &str) {
    let method = match what { "play" => "PlayPause", "next" => "Next", "previous" => "Previous", "stop" => "Stop", _ => return };
    let (dbus, path, player) = ("org.freedesktop.DBus", "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player");
    let names = sys::call(BusType::Session, dbus, "/org/freedesktop/DBus", dbus, "ListNames", None).ok().and_then(|r| r.get::<(Vec<String>,)>());
    let mut all: Vec<String> = names.map(|n| n.0).unwrap_or_default().into_iter().filter(|n| n.starts_with("org.mpris.MediaPlayer2.")).collect();
    all.sort_by_key(|n| {
        let state = sys::call(BusType::Session, n, path, "org.freedesktop.DBus.Properties", "Get", Some(&(player, "PlaybackStatus").to_variant())).ok()
            .and_then(|r| r.get::<(glib::Variant,)>()).and_then(|v| v.0.get::<String>()).unwrap_or_default();
        match state.as_str() { "Playing" => 0, "Paused" => 1, _ => 2 }
    });
    if let Some(n) = all.first() {
        let _ = sys::call(BusType::Session, n, path, player, method, None);
    }
}
