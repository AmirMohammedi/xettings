//! Everything that talks to the system. No widgets here, so it can run in the background and be tested.
use gtk::{gio, glib};
use gio::prelude::*;
use glib::variant::{ObjectPath, ToVariant, Variant};
use regex_lite::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

pub type Res<T> = Result<T, String>;

// ------------------------------------------------------------- commands ---
pub struct Out {
    pub ok: bool,
    pub out: String,
    pub err: String,
}

pub fn exec(cmd: &[&str], stdin: Option<String>, secs: u64) -> Res<Out> {
    let path = std::env::var("PATH").unwrap_or_default();
    let mut child = Command::new(cmd[0])
        .args(&cmd[1..])
        .env("LC_ALL", "C.UTF-8")
        .env("PATH", format!("{path}:/usr/sbin:/usr/bin:/sbin:/bin"))
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", cmd[0]))?;
    let id = child.id();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
            let _ = pipe.write_all(text.as_bytes());
        }
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(Duration::from_secs(secs)) {
        Ok(Ok(o)) => Ok(Out {
            ok: o.status.success(),
            out: String::from_utf8_lossy(&o.stdout).into_owned(),
            err: String::from_utf8_lossy(&o.stderr).into_owned(),
        }),
        Ok(Err(e)) => Err(format!("{}: {e}", cmd[0])),
        Err(_) => {
            let _ = Command::new("kill").arg(id.to_string()).status();
            if rx.recv_timeout(Duration::from_millis(250)).is_err() {
                let _ = Command::new("kill").args(["-9", &id.to_string()]).status();
            }
            Err(format!("{} took too long", cmd[0]))
        }
    }
}

pub fn checked(cmd: &[&str], o: Out) -> Res<String> {
    if o.ok {
        return Ok(o.out);
    }
    let text = if o.err.trim().is_empty() { o.out.trim() } else { o.err.trim() };
    if text.contains("textual authentication agent") {
        // pkexec found no password window for this session, and no terminal to ask in.
        return Err("The password window can't open. Log out, log in again, and try once more.".into());
    }
    Err(if text.is_empty() { format!("{} failed", cmd[0]) } else { text.to_string() })
}

/// Run a command; its error text is the error.
pub fn sh(cmd: &[&str]) -> Res<String> {
    checked(cmd, exec(cmd, None, 45)?)
}

/// Run a command whose failure doesn't matter.
pub fn try_sh(cmd: &[&str]) -> String {
    exec(cmd, None, 45).map(|o| o.out).unwrap_or_default()
}

pub fn has(program: &str) -> bool {
    let path = std::env::var("PATH").unwrap_or_default() + ":/usr/sbin:/sbin";
    path.split(':').any(|d| !d.is_empty() && Path::new(d).join(program).is_file())
}

pub fn read(path: impl AsRef<Path>) -> String {
    std::fs::read(path).map(|b| String::from_utf8_lossy(&b).trim().to_string()).unwrap_or_default()
}

fn read_num(path: impl AsRef<Path>) -> f64 {
    read(path).parse().unwrap_or(0.0)
}

pub fn launch(cmd: &[&str]) -> Res<()> {
    let mut child = Command::new("setsid")
        .args(cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't open it: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

pub fn app_file() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().trim_end_matches(" (deleted)").to_string()).unwrap_or_default()
}

pub fn is_arch() -> bool {
    has("pacman") && !has("apt-get")
}

/// Void Linux.
fn is_void() -> bool {
    has("xbps-install") && !has("apt-get") && !is_arch()
}

/// What updates this system, if we know it.
pub fn usual_update() -> Option<&'static str> {
    if is_arch() {
        Some(if has("yay") { "yay -Syu" } else if has("paru") { "paru -Syu" } else { "sudo pacman -Syu" })
    } else if has("apt-get") {
        Some("sudo apt update && sudo apt full-upgrade")
    } else if is_void() {
        Some("sudo xbps-install -Su")
    } else {
        None
    }
}

/// The person's own command goes first.
pub fn update_command() -> Option<String> {
    Some(prefs().update.trim().to_string()).filter(|c| !c.is_empty()).or(usual_update().map(String::from))
}

fn write_file_mode(path: &Path, text: &str, mode: Option<u32>) -> Res<()> {
    use std::os::unix::fs::OpenOptionsExt;
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let tmp = path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    if let Some(m) = mode {
        opts.mode(m);
    }
    let res = opts.open(&tmp)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .and_then(|_| std::fs::rename(&tmp, path));
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res.map_err(|e| format!("{}: {e}", path.display()))
}

pub fn write_file(path: &Path, text: &str) -> Res<()> {
    write_file_mode(path, text, None)
}

pub fn config(name: &str) -> PathBuf {
    glib::user_config_dir().join(name)
}

pub fn load_json(path: &Path) -> Value {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

// ----------------------------------------------------------------- xfconf ---
pub fn xf_get(channel: &str, prop: &str) -> Option<String> {
    exec(&["xfconf-query", "-c", channel, "-p", prop], None, 10).ok().filter(|o| o.ok).map(|o| o.out.trim().to_string())
}

pub fn xf_set(channel: &str, prop: &str, kind: &str, value: &str) -> Res<()> {
    sh(&["xfconf-query", "-c", channel, "-p", prop, "-n", "-t", kind, "-s", value]).map(|_| ())
}

/// Everything in a channel with its value. Lists show as "[a,b]".
pub fn xf_all(channel: &str) -> Vec<(String, String)> {
    try_sh(&["xfconf-query", "-c", channel, "-lv"]).lines().filter_map(|l| {
        let (k, v) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
        k.starts_with('/').then(|| (k.to_string(), v.trim().to_string()))
    }).collect()
}

pub fn xf_ints(channel: &str, prop: &str, list: &[i64]) -> Res<()> {
    let list: Vec<String> = list.iter().map(|n| n.to_string()).collect();
    let mut cmd = vec!["xfconf-query", "-c", channel, "-p", prop, "-n", "-a"];
    for n in &list {
        cmd.extend(["-t", "int", "-s", n]);
    }
    sh(&cmd).map(|_| ())
}

// ------------------------------------------------------------------ D-Bus ---
pub fn call(bus: gio::BusType, dest: &str, path: &str, iface: &str, method: &str, args: Option<&Variant>) -> Result<Variant, glib::Error> {
    gio::bus_get_sync(bus, gio::Cancellable::NONE)?.call_sync(
        Some(dest), path, iface, method, args, None, gio::DBusCallFlags::NONE, 30000, gio::Cancellable::NONE)
}

pub fn dbus_text(e: &glib::Error) -> String {
    let m = e.message();
    match m.strip_prefix("GDBus.Error:") {
        Some(rest) => rest.split_once(": ").map(|x| x.1).unwrap_or(rest).to_string(),
        None => m.to_string(),
    }
}

// -------------------------------------------------------------- formatting ---
pub fn short(n: f64) -> String {
    if n >= 1e10 { format!("{:.0} GB", n / 1e9) } else { format!("{:.1} GB", n / 1e9) }
}

pub fn speed(v: f64) -> String {
    for (unit, size) in [("GB/s", 1e9), ("MB/s", 1e6), ("kB/s", 1e3)] {
        if v >= size {
            return if v < 10.0 * size && v % size != 0.0 { format!("{:.1} {unit}", v / size) } else { format!("{:.0} {unit}", v / size) };
        }
    }
    format!("{v:.0} B/s")
}

/// The next round number at or above v, at least 100 kB/s, so the scale stays calm.
pub fn nice_top(v: f64) -> f64 {
    let mut step = 1e5;
    loop {
        for m in [1.0, 2.0, 5.0] {
            if v <= step * m {
                return step * m;
            }
        }
        step *= 10.0;
    }
}

pub fn nice_hours(h: f64) -> String {
    let m = (h * 60.0).round() as i64;
    if m >= 60 { format!("{} h {:02} min", m / 60, m % 60) } else { format!("{m} min") }
}

pub fn clock(t: i64) -> String {
    glib::DateTime::from_unix_local(t).and_then(|d| d.format("%H:%M")).map(|s| s.to_string()).unwrap_or_default()
}

pub fn now() -> i64 {
    glib::DateTime::now_local().map(|d| d.to_unix()).unwrap_or(0)
}

pub fn nice_time(t: i64) -> String {
    let f = |d: &glib::DateTime, s: &str| d.format(s).map(|x| x.trim().to_string()).unwrap_or_default();
    let (Ok(d), Ok(today)) = (glib::DateTime::from_unix_local(t), glib::DateTime::now_local()) else { return String::new() };
    if f(&d, "%F") == f(&today, "%F") {
        return f(&d, "Today %H:%M");
    }
    if today.add_days(-1).is_ok_and(|y| f(&d, "%F") == f(&y, "%F")) {
        return f(&d, "Yesterday %H:%M");
    }
    f(&d, "%e %b %Y, %H:%M")
}

// --------------------------------------------------------- computer state ---
/// (used, total) in bytes
pub fn memory() -> (f64, f64) {
    let text = read("/proc/meminfo");
    let get = |k: &str| {
        text.lines().find_map(|l| l.strip_prefix(k)).and_then(|l| l.split_whitespace().next()).and_then(|n| n.parse::<f64>().ok())
            .unwrap_or(0.0) * 1024.0
    };
    let total = get("MemTotal:");
    (total - get("MemAvailable:"), total)
}

pub struct Disk {
    pub total: f64,
    pub used: f64,
    pub free: f64,
}

pub fn disk() -> Disk {
    let i = gio::File::for_path("/").query_filesystem_info("filesystem::*", gio::Cancellable::NONE).ok();
    let g = |k: &str| i.as_ref().map(|i| i.attribute_uint64(k) as f64).unwrap_or(0.0);
    Disk { total: g("filesystem::size").max(1.0), used: g("filesystem::used"), free: g("filesystem::free") }
}

pub fn uptime_hours() -> f64 {
    read("/proc/uptime").split_whitespace().next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0) / 3600.0
}

pub fn model() -> String {
    format!("{} {}", read("/sys/class/dmi/id/sys_vendor"), read("/sys/class/dmi/id/product_name")).trim().to_string()
}

pub fn os_name() -> String {
    read("/etc/os-release").lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|v| v.trim_matches('"').to_string())
        .unwrap_or_else(|| "Linux".into())
}

pub fn cpu_ticks() -> Vec<f64> {
    read("/proc/stat").lines().next().unwrap_or("").split_whitespace().skip(1).take(8).filter_map(|x| x.parse().ok()).collect()
}

pub fn processor() -> String {
    read("/proc/cpuinfo").lines().find(|l| l.starts_with("model name")).and_then(|l| l.split_once(": ")).map(|x| x.1.to_string())
        .unwrap_or_default()
}

pub fn graphics() -> String {
    let re = Regex::new(r"(?:VGA|Display|3D)[^:]*: (.*?)(?: \(rev.*)?$").unwrap();
    let inner = Regex::new(r"\[([^\]]+)\]").unwrap();
    try_sh(&["lspci"]).lines().filter_map(|l| re.captures(l)).map(|c| {
        let g = c.get(1).unwrap().as_str();
        inner.captures_iter(g).last().map(|m| m[1].to_string()).unwrap_or_else(|| g.to_string())
    }).collect::<Vec<_>>().join(", ")
}

/// Counted again only when the package lists or installed packages changed: it takes a while.
/// Nothing on systems whose packages we don't know.
pub fn updates_ready() -> Option<usize> {
    static SEEN: Mutex<Option<(Vec<Option<std::time::SystemTime>>, usize)>> = Mutex::new(None);
    let (arch, void) = (is_arch(), is_void());
    if !arch && !void && !has("apt-get") { return None }
    let paths: [&str; 2] = if arch {
        ["/var/lib/pacman/local", "/var/lib/pacman/sync"]
    } else if void {
        ["/var/db/xbps", "/var/cache/xbps"]
    } else {
        ["/var/lib/apt/lists", "/var/lib/dpkg/status"]
    };
    let stamp: Vec<_> = paths.iter()
        .map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok()).collect();
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    match &*seen {
        Some((s, n)) if *s == stamp => Some(*n),
        _ => {
            let n = if void {
                try_sh(&["xbps-install", "-un"]).lines().filter(|l| l.split_whitespace().nth(1) == Some("update")).count()
            } else if arch {
                let out = if has("checkupdates") { try_sh(&["checkupdates"]) } else { try_sh(&["pacman", "-Qu"]) };
                out.lines().filter(|l| !l.trim().is_empty()).count()
            } else {
                try_sh(&["apt", "list", "--upgradable"]).lines().filter(|l| l.contains('/')).count()
            };
            *seen = Some((stamp, n));
            Some(n)
        }
    }
}

/// Names of the firmware updates found, and whether the laptop is on battery.
pub fn firmware_check() -> Res<(Vec<String>, bool)> {
    let _ = exec(&["fwupdmgr", "refresh", "--force"], None, 90);
    let o = exec(&["fwupdmgr", "get-updates", "--json"], None, 60)?;
    let text = if o.out.trim().is_empty() { "{}" } else { &o.out };
    let v: Value = serde_json::from_str(text).map_err(|_| {
        if o.err.trim().is_empty() { "The check didn't work".to_string() } else { o.err.trim().to_string() }
    })?;
    let names = v["Devices"].as_array().into_iter().flatten()
        .filter_map(|d| d["Releases"].get(0).map(|r| format!("{} {}", d["Name"].as_str().unwrap_or("?"), r["Version"].as_str().unwrap_or(""))))
        .collect();
    Ok((names, battery().is_some_and(|b| b.state == "Discharging")))
}

// ------------------------------------------------------- the app's updates ---
fn version(v: &str) -> Option<[u32; 3]> {
    let mut parts = v.trim().trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let all = [parts.next()??, parts.next().unwrap_or(Some(0))?, parts.next().unwrap_or(Some(0))?];
    parts.next().is_none().then_some(all)
}

pub fn newer(found: &str, mine: &str) -> bool {
    matches!((version(found), version(mine)), (Some(f), Some(m)) if f > m)
}

/// The app's versions on GitHub, with their notes.
pub fn app_releases() -> Res<Value> {
    let api = env!("CARGO_PKG_REPOSITORY").replace("https://github.com/", "https://api.github.com/repos/") + "/releases?per_page=20";
    let o = exec(&["curl", "-sL", "-m", "15", "--proto", "=https", "-w", "\n%{http_code}", &api], None, 20)?;
    let (body, code) = o.out.trim_end().rsplit_once('\n').unwrap_or(("", &o.out));
    match code.trim() {
        "200" => {}
        "404" => return Err("No version has been published yet".into()),
        "403" | "429" => return Err("GitHub is busy. Try again in an hour.".into()),
        _ => return Err("Couldn't reach GitHub. Check your internet connection.".into()),
    }
    serde_json::from_str(body).ok().filter(Value::is_array).ok_or("GitHub's answer made no sense".to_string())
}

// ------------------------------------------------------ screen brightness ---
pub fn backlight() -> Option<PathBuf> {
    let mut all: Vec<_> = std::fs::read_dir("/sys/class/backlight").ok()?.flatten().map(|e| e.path()).collect();
    all.sort();
    all.into_iter().next()
}

pub fn get_brightness() -> f64 {
    match backlight() {
        Some(b) => (read_num(b.join("brightness")) / read_num(b.join("max_brightness")).max(1.0)).sqrt() * 100.0,
        None => 0.0,
    }
}

pub fn set_brightness(v: f64) -> Res<()> {
    let b = backlight().ok_or("No screen brightness control")?;
    let value = (read_num(b.join("max_brightness")) * (v / 100.0).powi(2)).round().max(1.0) as u32;
    let name = b.file_name().unwrap_or_default().to_string_lossy().into_owned();
    call(gio::BusType::System, "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session",
         "SetBrightness", Some(&("backlight", name.as_str(), value).to_variant())).map(|_| ()).map_err(|e| dbus_text(&e))
}

// ---------------------------------------------------------------- battery ---
#[derive(Clone, Debug)]
pub struct Battery {
    pub percent: i32,
    pub state: String,
    pub hours: f64,
    pub health: Option<i32>,
    pub cycles: String,
}

pub fn battery() -> Option<Battery> {
    let mut all: Vec<_> = std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().map(|e| e.path()).collect();
    all.sort();
    let b = all.into_iter().find(|p| read(p.join("type")) == "Battery" && read(p.join("scope")) != "Device")?;
    let unit = if b.join("charge_full").exists() { "charge" } else { "energy" };
    let get = |k: &str| read_num(b.join(format!("{unit}_{k}")));
    let (full, design, now) = (get("full"), get("full_design"), get("now"));
    let rate = read_num(b.join(if unit == "charge" { "current_now" } else { "power_now" })).abs();
    let state = read(b.join("status"));
    let hours = match state.as_str() {
        "Discharging" if rate > 0.0 => now / rate,
        "Charging" if rate > 0.0 => (full - now) / rate,
        _ => 0.0,
    };
    Some(Battery { percent: read_num(b.join("capacity")) as i32, state, hours,
                   health: (design > 0.0).then(|| (full / design * 100.0).round() as i32), cycles: read(b.join("cycle_count")) })
}

pub fn battery_text(b: &Battery) -> String {
    let mut t = match b.state.as_str() {
        "Discharging" => "On battery",
        "Full" => "Full",
        "Charging" => "Charging",
        _ => "Plugged in",
    }.to_string();
    if b.hours > 0.0 && b.hours < 48.0 {
        t += &format!(" · about {} {}", nice_hours(b.hours), if b.state == "Discharging" { "left" } else { "until full" });
    }
    t
}

pub type Point = (i64, f64, u32);

/// The last 24 hours in unbroken stretches, as recorded by UPower.
pub fn battery_history() -> Vec<Vec<Point>> {
    let up = "org.freedesktop.UPower";
    let get = || -> Option<Vec<(u32, f64, u32)>> {
        let list = call(gio::BusType::System, up, "/org/freedesktop/UPower", up, "EnumerateDevices", None).ok()?;
        let (devs,) = list.get::<(Vec<ObjectPath>,)>()?;
        let dev = devs.iter().find(|d| d.as_str().contains("battery_BAT") || d.as_str().contains("battery_CMB"))?;
        let args = ("charge", 86400u32, 300u32).to_variant();
        call(gio::BusType::System, up, dev.as_str(), "org.freedesktop.UPower.Device", "GetHistory", Some(&args)).ok()?
            .get::<(Vec<(u32, f64, u32)>,)>().map(|x| x.0)
    };
    history_runs(get().unwrap_or_default().into_iter().map(|(t, v, s)| (t as i64, v, s)).collect())
}

pub fn history_runs(mut points: Vec<Point>) -> Vec<Vec<Point>> {
    points.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut runs = vec![vec![]];
    for p in points {
        if p.2 == 0 {
            runs.push(vec![]); // the computer started or woke up: nothing is known in between
        } else {
            runs.last_mut().unwrap().push(p);
        }
    }
    runs.retain(|r| !r.is_empty());
    runs
}

pub const PM: &str = "xfce4-power-manager";
pub const PMB: &str = "/xfce4-power-manager/";

/// None when UPower doesn't answer.
pub fn has_lid() -> Option<bool> {
    let up = "org.freedesktop.UPower";
    let v = call(gio::BusType::System, up, "/org/freedesktop/UPower", "org.freedesktop.DBus.Properties", "Get", Some(&(up, "LidIsPresent").to_variant())).ok()?;
    v.child_value(0).as_variant()?.get()
}

pub fn profile() -> String {
    if has("powerprofilesctl") { try_sh(&["powerprofilesctl", "get"]).trim().to_string() } else { String::new() }
}

/// The mode chosen for the current power source, for leaving power saver.
pub fn usual_profile() -> String {
    let src = if battery().is_some_and(|b| b.state == "Discharging") { "battery" } else { "ac" };
    match xf_get(PM, &format!("{PMB}profile-on-{src}")).as_deref() {
        Some("performance") => "performance".into(),
        _ => "balanced".into(),
    }
}

// ------------------------------------------------------------ night light ---
#[derive(Clone, Debug, PartialEq)]
pub struct Night {
    pub on: bool,
    pub warmth: i64,
    pub from: i64,
    pub to: i64,
    pub always: bool,
}

const NIGHT_UNIT: &str = "settings-nightlight";

pub fn night_conf() -> Night {
    let d = load_json(&config("settings-nightlight.json"));
    let n = |k: &str, def: i64| d[k].as_f64().map(|x| x as i64).unwrap_or(def);
    Night { on: d["on"].as_bool().unwrap_or(false), warmth: n("warmth", 50).clamp(1, 100), from: n("from", 19).rem_euclid(24),
            to: n("to", 7).rem_euclid(24), always: d["always"].as_bool().unwrap_or(false) }
}

pub fn night_now(c: &Night, hour: i64) -> bool {
    if !c.on {
        false
    } else if c.always || c.from == c.to {
        true
    } else if c.from < c.to {
        c.from <= hour && hour < c.to
    } else {
        hour >= c.from || hour < c.to
    }
}

fn night_apply(c: &Night, active: bool) {
    if active {
        try_sh(&["redshift", "-m", "randr", "-P", "-O", &(6000 - c.warmth * 35).to_string()]);
    } else {
        try_sh(&["redshift", "-m", "randr", "-x"]);
    }
}

/// Background part of the night light: follows the clock and newly plugged screens.
pub fn night_loop() {
    let mut last = None;
    loop {
        let c = night_conf();
        if !c.on {
            return night_apply(&c, false);
        }
        let want = night_now(&c, glib::DateTime::now_local().map(|d| d.hour() as i64).unwrap_or(12));
        if want || last != Some(want) {
            night_apply(&c, want);
        }
        last = Some(want);
        std::thread::sleep(Duration::from_secs(30));
    }
}

pub fn night_save(change: impl FnOnce(&mut Night)) -> Res<()> {
    let mut c = night_conf();
    change(&mut c);
    write_file(&config("settings-nightlight.json"),
               &json!({"on": c.on, "warmth": c.warmth, "from": c.from, "to": c.to, "always": c.always}).to_string())?;
    try_sh(&["systemctl", "--user", "stop", NIGHT_UNIT]);
    let auto = config("autostart/settings-nightlight.desktop");
    if !c.on {
        let _ = std::fs::remove_file(auto);
        night_apply(&c, false);
        return Ok(());
    }
    let app = app_file();
    write_file(&auto, &format!("[Desktop Entry]\nType=Application\nName=Night light\nExec={app} --nightlight\nIcon=night-light-symbolic\nNoDisplay=true\n"))?;
    let env = |k: &str, d: String| std::env::var(k).unwrap_or(d);
    sh(&["systemd-run", "--user", "--collect", "--quiet", &format!("--unit={NIGHT_UNIT}"),
         &format!("--setenv=DISPLAY={}", env("DISPLAY", ":0".into())),
         &format!("--setenv=XAUTHORITY={}", env("XAUTHORITY", glib::home_dir().join(".Xauthority").to_string_lossy().into())),
         &app, "--nightlight"]).map(|_| ())
}

// ------------------------------------------------------------------ Wi-Fi ---
/// Split `nmcli -t` lines, honouring its backslash escapes.
pub fn nmcli_rows(text: &str) -> Vec<Vec<String>> {
    text.lines().filter(|l| !l.is_empty()).map(|line| {
        let mut row = vec![String::new()];
        let mut it = line.chars();
        while let Some(c) = it.next() {
            match c {
                '\\' => row.last_mut().unwrap().extend(it.next()),
                ':' => row.push(String::new()),
                _ => row.last_mut().unwrap().push(c),
            }
        }
        row
    }).collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Work, Open, Sae, Psk, Old }

pub fn security_kind(sec: &str) -> Kind {
    if sec.contains("802.1X") {
        Kind::Work
    } else if sec.is_empty() || sec == "--" || sec == "OWE" {
        Kind::Open
    } else if sec.contains("WPA3") && !sec.contains("WPA2") && !sec.contains("WPA1") {
        Kind::Sae
    } else if sec.contains("WPA") {
        Kind::Psk
    } else {
        Kind::Old
    }
}

pub fn password_ok(kind: Kind, p: &str) -> bool {
    let n = p.chars().count();
    (8..=64).contains(&n) || (kind == Kind::Sae && n > 0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Net {
    pub ssid: String,
    pub used: bool,
    pub signal: i32,
    pub sec: String,
    pub band: &'static str,
    pub path: String,
}

/// One entry per name: the one in use, or else the strongest.
pub fn merge_networks(rows: Vec<Vec<String>>) -> Vec<Net> {
    let mut best: BTreeMap<String, Net> = BTreeMap::new();
    for r in rows {
        if r.len() < 6 || r[1].is_empty() {
            continue;
        }
        let freq: i32 = r[4].split_whitespace().next().and_then(|f| f.parse().ok()).unwrap_or(0);
        let n = Net { ssid: r[1].clone(), used: r[0] == "*", signal: r[2].parse().unwrap_or(0), sec: r[3].clone(),
                      band: if freq < 3000 { "2.4 GHz" } else if freq < 5925 { "5 GHz" } else { "6 GHz" }, path: r[5].clone() };
        if best.get(&n.ssid).is_none_or(|o| (n.used, n.signal) > (o.used, o.signal)) {
            best.insert(n.ssid.clone(), n);
        }
    }
    let mut all: Vec<_> = best.into_values().collect();
    all.sort_by_key(|n| (!n.used, -n.signal));
    all
}

#[derive(Clone, Debug)]
pub struct Link {
    pub uuid: String,
    pub ip: String,
    pub dns: String,
    pub speed: String,
    pub auto: bool,
    pub metered: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Wifi {
    pub on: bool,
    pub dev: Option<String>,
    pub nets: Vec<Net>,
    pub saved: HashMap<String, Vec<String>>,
    pub now: Option<Link>,
    pub vpn: Vec<(String, String, bool)>,
}

pub fn wifi_on() -> Res<bool> {
    Ok(sh(&["nmcli", "radio", "wifi"])?.trim() == "enabled")
}

pub fn wifi_device() -> Res<Option<String>> {
    Ok(nmcli_rows(&sh(&["nmcli", "-t", "-f", "DEVICE,TYPE,STATE", "dev"])?).into_iter()
        .find(|r| r.len() > 1 && r[1] == "wifi" && r[0] != AP).map(|r| r[0].clone()))
}

/// Whether a Wi-Fi adapter is present on this computer.
pub fn has_wifi() -> bool {
    std::fs::read_dir("/sys/class/ieee80211").ok().and_then(|mut d| d.next()).is_some()
        || wifi_device().ok().flatten().is_some()
}

/// `details` adds what only the full page shows.
pub fn wifi_state(details: bool) -> Res<Wifi> {
    // Independent questions, asked at the same time.
    let (on, dev, cons) = std::thread::scope(|t| {
        let a = t.spawn(wifi_on);
        let b = t.spawn(wifi_device);
        let c = t.spawn(|| sh(&["nmcli", "-t", "-f", "UUID,NAME,TYPE,ACTIVE", "con", "show"]));
        (a.join().unwrap(), b.join().unwrap(), c.join().unwrap())
    });
    let mut s = Wifi { on: on?, dev: dev?, ..Default::default() };
    let cons = nmcli_rows(&cons?);
    s.vpn = cons.iter().filter(|r| r.len() > 3 && matches!(r[2].as_str(), "vpn" | "wireguard"))
        .map(|r| (r[0].clone(), r[1].clone(), r[3] == "yes")).collect();
    let Some(dev) = s.dev.clone().filter(|_| s.on) else { return Ok(s) };
    let ids: Vec<&str> = cons.iter().filter(|r| r.len() > 3 && r[2] == "802-11-wireless").map(|r| r[0].as_str()).collect();
    let (nets, saved, info) = std::thread::scope(|t| {
        let a = t.spawn(|| sh(&["nmcli", "-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY,FREQ,DBUS-PATH", "dev", "wifi", "list",
                                "ifname", &dev, "--rescan", "no"]));
        let b = t.spawn(|| {
            if ids.is_empty() {
                return Ok(String::new());
            }
            let mut cmd = vec!["nmcli", "-t", "-f", "connection.uuid,802-11-wireless.ssid,802-11-wireless.mode", "con", "show"];
            cmd.extend(&ids);
            sh(&cmd)
        });
        let c = t.spawn(|| sh(&["nmcli", "-t", "-f", "GENERAL.CON-UUID,GENERAL.STATE,IP4.ADDRESS,IP4.DNS", "dev", "show", &dev]));
        (a.join().unwrap(), b.join().unwrap(), c.join().unwrap())
    });
    s.nets = merge_networks(nmcli_rows(&nets?));
    let mut cur: HashMap<String, String> = HashMap::new();
    for r in nmcli_rows(&saved?) {
        let (k, v) = (r[0].clone(), r[1..].join(":"));
        let last = k == "802-11-wireless.mode";
        cur.insert(k, v);
        if last {
            if cur["802-11-wireless.mode"] != "ap" {
                if let (Some(n), Some(u)) = (cur.get("802-11-wireless.ssid"), cur.get("connection.uuid")) {
                    s.saved.entry(n.clone()).or_default().push(u.clone());
                }
            }
            cur.clear();
        }
    }
    let mut d: HashMap<String, Vec<String>> = HashMap::new();
    for r in nmcli_rows(&info?) {
        d.entry(r[0].split('[').next().unwrap().to_string()).or_default().push(r[1..].join(":"));
    }
    let first = |k: &str| d.get(k).and_then(|v| v.first()).cloned().unwrap_or_default();
    let uuid = first("GENERAL.CON-UUID");
    if uuid.is_empty() || uuid == "--" || !first("GENERAL.STATE").starts_with("100") {
        return Ok(s);
    }
    let mut l = Link { uuid, ip: d.get("IP4.ADDRESS").map(|v| v.join(", ")).unwrap_or_default(),
                       dns: d.get("IP4.DNS").map(|v| v.join(", ")).unwrap_or_default(), speed: "Unknown".into(), auto: false, metered: false };
    if details {
        for r in nmcli_rows(&sh(&["nmcli", "-t", "-f", "connection.autoconnect,connection.metered", "con", "show", &l.uuid])?) {
            match (r.first().map(String::as_str), r.get(1).map(String::as_str)) {
                (Some("connection.autoconnect"), Some(v)) => l.auto = v == "yes",
                (Some("connection.metered"), Some(v)) => l.metered = v == "yes",
                _ => {}
            }
        }
        if let Some(rate) = try_sh(&["iw", "dev", &dev, "link"]).lines().find_map(|x| x.trim().strip_prefix("tx bitrate: ").map(String::from)) {
            if let Some(n) = rate.split_whitespace().next().and_then(|n| n.parse::<f64>().ok()) {
                l.speed = format!("{n:.0} Mbit/s");
            }
        }
    }
    s.now = Some(l);
    Ok(s)
}

pub fn wifi_rescan() {
    try_sh(&["nmcli", "dev", "wifi", "rescan"]);
}

/// Search, and wait until the search is over.
pub fn wifi_search() {
    try_sh(&["nmcli", "dev", "wifi", "list", "--rescan", "yes"]);
}

pub fn wifi_up(ssid: &str, saved: &[String]) -> Res<()> {
    let mut err = String::new();
    for u in saved {
        match sh(&["nmcli", "--wait", "30", "con", "up", u]) {
            Ok(_) => return Ok(()),
            Err(e) => err = e,
        }
    }
    Err(if err.contains("ecrets") || err.contains("802-1x") {
        "The saved password doesn't work. Forget this network, then join again.".into()
    } else {
        format!("Couldn't connect to {ssid}")
    })
}

const NM: &str = "org.freedesktop.NetworkManager";
const NMP: &str = "/org/freedesktop/NetworkManager";

/// Through D-Bus, so the password never shows in the process list.
pub fn wifi_add(ssid: &str, psk: Option<&str>, kind: Kind, ap: &str, hidden: bool) -> Res<()> {
    let nm = |path: &str, iface: &str, method: &str, args: Option<&Variant>| {
        call(gio::BusType::System, NM, path, iface, method, args).map_err(|e| dbus_text(&e))
    };
    let bad = || "Unexpected answer from NetworkManager".to_string();
    let path = |s: &str| ObjectPath::try_from(s.to_string()).map_err(|_| bad());
    let card = wifi_device()?.ok_or("No Wi-Fi card found")?;
    let dev = nm(NMP, NM, "GetDeviceByIpIface", Some(&(card.as_str(),).to_variant()))?.get::<(ObjectPath,)>().ok_or_else(bad)?.0;
    let mut con: HashMap<String, HashMap<String, Variant>> = HashMap::new();
    con.insert("connection".into(), HashMap::from([("id".into(), ssid.to_variant()), ("type".into(), "802-11-wireless".to_variant())]));
    con.insert("802-11-wireless".into(), HashMap::from([("ssid".into(), ssid.as_bytes().to_vec().to_variant()), ("hidden".into(), hidden.to_variant())]));
    if let Some(p) = psk {
        let mgmt = if kind == Kind::Sae { "sae" } else { "wpa-psk" };
        con.insert("802-11-wireless-security".into(), HashMap::from([("key-mgmt".into(), mgmt.to_variant()), ("psk".into(), p.to_variant())]));
    }
    let made = nm(NMP, NM, "AddAndActivateConnection", Some(&(con, dev, path(ap)?).to_variant()))?;
    let (saved, active) = made.get::<(ObjectPath, ObjectPath)>().ok_or_else(bad)?;
    let mut state = 0u32;
    for _ in 0..160 {
        std::thread::sleep(Duration::from_millis(250));
        let args = (format!("{NM}.Connection.Active"), "State").to_variant();
        // An error means it is gone: the attempt failed.
        state = nm(active.as_str(), "org.freedesktop.DBus.Properties", "Get", Some(&args)).ok()
            .and_then(|v| v.child_value(0).as_variant()).and_then(|v| v.get::<u32>()).unwrap_or(4);
        if state == 2 || state == 4 {
            break;
        }
    }
    if state == 2 {
        return Ok(());
    }
    let _ = nm(saved.as_str(), &format!("{NM}.Settings.Connection"), "Delete", None);
    Err(if psk.is_some() { format!("Couldn't connect to {ssid}. Check the password and try again.") } else { format!("Couldn't connect to {ssid}") })
}

// ---------------------------------------------------------------- hotspot ---
pub const AP: &str = "ap0";
const CON: &str = "Hotspot";
const HELPER: &str = "/usr/local/libexec/hotspot-interface";
const AUTOOFF: &str = "hotspot-autooff";

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub band: String,
    pub autooff: i64,
    /// Turn on power saver at 20% battery.
    pub saver: bool,
    /// Look for a newer version of this app once a day.
    pub news: bool,
    /// A short sound when the volume changes.
    pub ding: bool,
    /// The person's own command for system updates. Empty: the usual one of this system.
    pub update: String,
}

pub fn prefs() -> Prefs {
    let d = load_json(&config("xettings.json"));
    Prefs { band: d["band"].as_str().unwrap_or("auto").into(), autooff: d["autooff"].as_i64().unwrap_or(0), saver: d["saver"].as_bool().unwrap_or(true),
            news: d["news"].as_bool().unwrap_or(true), ding: d["ding"].as_bool().unwrap_or(true),
            update: d["update"].as_str().unwrap_or("").into() }
}

pub fn save_prefs(p: &Prefs) -> Res<()> {
    write_file(&config("xettings.json"), &json!({"band": p.band, "autooff": p.autooff, "saver": p.saver, "news": p.news, "ding": p.ding, "update": p.update}).to_string())
}

/// The card uses one channel at a time, so follow the current Wi-Fi if any.
pub fn pick_channel(freq: Option<i64>, want: &str) -> Res<(&'static str, i64)> {
    match freq {
        None => Ok(if want == "a" { ("a", 36) } else { ("bg", 6) }),
        Some(f) if f < 2500 => Ok(("bg", (f - 2407) / 5)),
        Some(f) if (5250..=5730).contains(&f) => Err("Your Wi-Fi is on a radar-shared channel where hotspots aren't allowed. Connect to a 2.4 GHz network first.".into()),
        Some(f) if f < 5900 => Ok(("a", (f - 5000) / 5)),
        Some(_) => Err("Your Wi-Fi is on 6 GHz. Connect to 2.4 or 5 GHz first.".into()),
    }
}

fn wifi_card() -> Res<String> {
    let mut name = String::new();
    for line in sh(&["iw", "dev"])?.lines() {
        let w: Vec<_> = line.split_whitespace().collect();
        if w.first() == Some(&"Interface") && w.len() > 1 {
            name = w[1].into();
        } else if w == ["type", "managed"] {
            return Ok(name);
        }
    }
    Err("No Wi-Fi card found. Is Wi-Fi turned on?".into())
}

pub fn hotspot_active() -> Res<bool> {
    Ok(sh(&["nmcli", "-t", "-f", "NAME", "con", "show", "--active"])?.lines().any(|l| l == CON))
}

fn hotspot_ensure() -> Res<()> {
    if sh(&["nmcli", "-t", "-f", "NAME", "con", "show"])?.lines().any(|l| l == CON) {
        return Ok(());
    }
    let mut bytes = [0u8; 64];
    std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes)).map_err(|e| e.to_string())?;
    let set = b"abcdefghjkmnpqrstuvwxyz23456789";
    // 248 is a multiple of 31, so every character is equally likely.
    let psk: String = bytes.iter().filter(|b| **b < 248).take(12).map(|b| set[*b as usize % set.len()] as char).collect();
    let ssid = format!("{}-hotspot", glib::host_name());
    sh(&["nmcli", "con", "add", "type", "wifi", "con-name", CON, "ifname", AP, "autoconnect", "no", "ssid", &ssid,
         "802-11-wireless.mode", "ap", "ipv4.method", "shared", "ipv6.method", "disabled", "wifi-sec.key-mgmt", "wpa-psk",
         "wifi-sec.proto", "rsn", "wifi-sec.pairwise", "ccmp", "wifi-sec.group", "ccmp"])?;
    hotspot_set(&ssid, &psk)
}

fn hotspot_get() -> Res<(String, String)> {
    let out = sh(&["nmcli", "-e", "no", "-s", "-g", "802-11-wireless.ssid,802-11-wireless-security.psk", "con", "show", CON])?;
    let mut l = out.split('\n');
    Ok((l.next().unwrap_or("").into(), l.next().unwrap_or("").into()))
}

pub fn check_details(ssid: &str, psk: &str) -> Option<&'static str> {
    if ssid.is_empty() || ssid.len() > 32 || ssid.chars().any(char::is_control) || ssid != ssid.trim() {
        return Some("The name must be 1 to 32 characters");
    }
    if !(8..=63).contains(&psk.len()) || !psk.bytes().all(|b| b.is_ascii_graphic()) {
        return Some("The password must be 8 to 63 letters, numbers or symbols, without spaces");
    }
    None
}

/// Password goes through stdin so it never shows in the process list.
pub fn hotspot_set(ssid: &str, psk: &str) -> Res<()> {
    let old_ssid = hotspot_get().ok().map(|(s, _)| s);
    sh(&["nmcli", "con", "modify", CON, "802-11-wireless.ssid", ssid])?;
    let cmd = ["nmcli", "con", "edit", CON];
    let text = format!("set 802-11-wireless-security.psk {psk}\nsave\nquit\n");
    let res = exec(&cmd, Some(text), 45).and_then(|o| checked(&cmd, o)).and_then(|_| {
        if hotspot_get()? != (ssid.to_string(), psk.to_string()) {
            Err("The new name or password could not be saved".into())
        } else {
            Ok(())
        }
    });
    if res.is_err() {
        if let Some(old) = old_ssid.filter(|o| o != ssid) {
            let _ = sh(&["nmcli", "con", "modify", CON, "802-11-wireless.ssid", &old]);
        }
    }
    res
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HsOptions {
    pub hidden: bool,
    pub isolate: bool,
    pub wpa3: bool,
}

pub struct Hotspot {
    pub ssid: String,
    pub psk: String,
    pub options: HsOptions,
    pub prefs: Prefs,
    pub login: bool,
}

pub fn hotspot_load() -> Res<Hotspot> {
    hotspot_ensure()?;
    let (ssid, psk) = hotspot_get()?;
    let out = sh(&["nmcli", "-g", "802-11-wireless.hidden,802-11-wireless.ap-isolation,802-11-wireless-security.key-mgmt", "con", "show", CON])?;
    let l: Vec<_> = out.split('\n').collect();
    let at = |i: usize| l.get(i).copied().unwrap_or("");
    Ok(Hotspot { ssid, psk, options: HsOptions { hidden: at(0) == "yes", isolate: matches!(at(1), "1" | "yes" | "true"), wpa3: at(2) == "sae" },
                 prefs: prefs(), login: login_file().exists() })
}

pub fn hotspot_set_options(o: HsOptions) -> Res<()> {
    let yn = |b| if b { "yes" } else { "no" };
    sh(&["nmcli", "con", "modify", CON, "802-11-wireless.hidden", yn(o.hidden), "802-11-wireless.ap-isolation", yn(o.isolate),
         "wifi-sec.key-mgmt", if o.wpa3 { "sae" } else { "wpa-psk" }, "wifi-sec.pmf", if o.wpa3 { "3" } else { "0" }]).map(|_| ())
}

fn login_file() -> PathBuf {
    config("autostart/xettings-hotspot.desktop")
}

pub fn set_autostart(on: bool) -> Res<()> {
    if on {
        return write_file(&login_file(), &format!("[Desktop Entry]\nType=Application\nName=Hotspot at login\nExec={} --hotspot-on\nTerminal=false\n", app_file()));
    }
    let _ = std::fs::remove_file(login_file());
    Ok(())
}

/// Watch for an unused hotspot in the background, even if the app is closed.
pub fn autooff_start() -> Res<()> {
    try_sh(&["systemctl", "--user", "stop", AUTOOFF]);
    match prefs().autooff {
        0 => Ok(()),
        m => sh(&["systemd-run", "--user", "--collect", "--quiet", &format!("--unit={AUTOOFF}"), &app_file(), "--autooff", &m.to_string()]).map(|_| ()),
    }
}

pub fn autooff_watch(minutes: u64) {
    let mut idle = 0;
    while hotspot_active().unwrap_or(false) {
        idle = if hotspot_clients().is_empty() { idle + 15 } else { 0 };
        if idle > minutes * 60 {
            let _ = hotspot_down();
            return;
        }
        std::thread::sleep(Duration::from_secs(15));
    }
}

pub fn hotspot_on() -> Res<()> {
    let link = try_sh(&["iw", "dev", &wifi_card()?, "link"]);
    let freq = link.lines().find_map(|l| l.trim().strip_prefix("freq: ")).and_then(|f| f.parse::<f64>().ok()).map(|f| f as i64);
    let (band, ch) = pick_channel(freq, &prefs().band)?;
    hotspot_ensure()?;
    sh(&["pkexec", HELPER, "add"])?;
    let up = || -> Res<()> {
        sh(&["nmcli", "dev", "set", AP, "managed", "yes"])?;
        for _ in 0..40 {
            if sh(&["nmcli", "-t", "-f", "DEVICE,STATE", "dev"])?.contains(&format!("{AP}:disconnected")) {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        sh(&["nmcli", "con", "modify", CON, "802-11-wireless.band", band, "802-11-wireless.channel", &ch.to_string()])?;
        sh(&["nmcli", "-w", "30", "con", "up", CON, "ifname", AP]).map(|_| ())
    };
    if let Err(e) = up() {
        try_sh(&["pkexec", HELPER, "del"]);
        return Err(e);
    }
    if let Err(e) = autooff_start() {
        let _ = hotspot_down();
        return Err(e);
    }
    Ok(())
}

fn hotspot_down() -> Res<()> {
    try_sh(&["nmcli", "con", "down", CON]);
    sh(&["pkexec", HELPER, "del"]).map(|_| ())
}

pub fn hotspot_off() -> Res<()> {
    try_sh(&["systemctl", "--user", "stop", AUTOOFF]);
    hotspot_down()
}

pub fn hotspot_restart() -> Res<()> {
    if hotspot_active()? {
        hotspot_off()?;
        hotspot_on()?;
    }
    Ok(())
}

/// At login, give Wi-Fi time to connect first.
pub fn hotspot_at_login() -> Res<()> {
    for _ in 0..30 {
        if try_sh(&["nmcli", "-t", "-f", "STATE", "general"]).starts_with("connected") {
            break;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    if hotspot_active()? { Ok(()) } else { hotspot_on() }
}

/// (sent, received) bytes
pub fn hotspot_usage() -> (u64, u64) {
    let rd = |n: &str| read(format!("/sys/class/net/{AP}/statistics/{n}")).parse().unwrap_or(0);
    (rd("tx_bytes"), rd("rx_bytes"))
}

/// [(MAC, IP)]
pub fn hotspot_clients() -> Vec<(String, String)> {
    let near = try_sh(&["ip", "-4", "neigh", "show", "dev", AP]);
    let ips: HashMap<&str, &str> = near.lines().filter_map(|l| {
        let w: Vec<_> = l.split_whitespace().collect();
        let i = w.iter().position(|x| *x == "lladdr")?;
        Some((*w.get(i + 1)?, w[0]))
    }).collect();
    try_sh(&["iw", "dev", AP, "station", "dump"]).lines().filter_map(|l| l.strip_prefix("Station "))
        .filter_map(|l| l.split_whitespace().next())
        .map(|m| (m.to_string(), ips.get(m).copied().unwrap_or("").to_string())).collect()
}

pub fn wifi_qr_text(ssid: &str, psk: &str, hidden: bool) -> String {
    let esc = |s: &str| s.chars().flat_map(|c| if "\\;,:\"".contains(c) { vec!['\\', c] } else { vec![c] }).collect::<String>();
    format!("WIFI:T:WPA;S:{};P:{};{};", esc(ssid), esc(psk), if hidden { "H:true;" } else { "" })
}

// ---------------------------------------------------------------- display ---
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    pub primary: bool,
    pub on: bool,
    pub x: i32,
    pub y: i32,
    pub rotation: String,
    pub modes: Vec<(String, Vec<String>)>,
    pub mode: Option<String>,
    pub rate: Option<String>,
    pub best: Option<String>,
}

impl Screen {
    pub fn rates(&self, mode: &str) -> &[String] {
        self.modes.iter().find(|m| m.0 == mode).map(|m| m.1.as_slice()).unwrap_or(&[])
    }
    fn full(&self) -> String {
        self.best.clone().unwrap_or_else(|| self.modes[0].0.clone())
    }
    pub fn laptop(&self) -> bool {
        is_laptop(&self.name)
    }
    pub fn title(&self) -> String {
        if self.laptop() { "Laptop screen".into() } else { self.name.clone() }
    }
    pub fn size(&self) -> (i32, i32) {
        size(self.mode.as_deref().unwrap_or("1x1"), &self.rotation)
    }
}

pub fn is_laptop(name: &str) -> bool {
    let n = name.to_uppercase();
    ["EDP", "LVDS", "DSI"].iter().any(|p| n.starts_with(p))
}

pub fn size(mode: &str, rotation: &str) -> (i32, i32) {
    let (w, h) = mode.split_once('x').map(|(w, h)| (w.parse().unwrap_or(1), h.parse().unwrap_or(1))).unwrap_or((1, 1));
    if rotation == "left" || rotation == "right" { (h, w) } else { (w, h) }
}

pub fn parse_xrandr(text: &str) -> Vec<Screen> {
    let head = Regex::new(r"^(\S+) (connected|disconnected|unknown connection)( primary)?(?: (\d+)x(\d+)\+(-?\d+)\+(-?\d+))?(?: \((?:0x\w+)\))?(?: (normal|left|inverted|right))?").unwrap();
    let mode = Regex::new(r"^\s+(\d+x\d+)i?\s+(.*)").unwrap();
    let rate = Regex::new(r"([\d.]+)([*+ ]*)").unwrap();
    let mut outs: Vec<(bool, Screen)> = vec![];
    for line in text.lines() {
        if let Some(m) = head.captures(line) {
            let num = |i| m.get(i).and_then(|x| x.as_str().parse().ok()).unwrap_or(0);
            outs.push((&m[2] == "connected", Screen {
                name: m[1].into(), primary: m.get(3).is_some(), on: m.get(4).is_some(), x: num(6), y: num(7),
                rotation: m.get(8).map(|x| x.as_str()).unwrap_or("normal").into(), modes: vec![], mode: None, rate: None, best: None }));
        } else if let (Some(m), Some((_, o))) = (mode.captures(line), outs.last_mut()) {
            let mut rates = vec![];
            for r in rate.captures_iter(&m[2]) {
                rates.push(r[1].to_string());
                if r[2].contains('*') {
                    (o.mode, o.rate) = (Some(m[1].into()), Some(r[1].into()));
                }
                if r[2].contains('+') && o.best.is_none() {
                    o.best = Some(m[1].into());
                }
            }
            if !rates.is_empty() {
                o.modes.push((m[1].into(), rates));
            }
        }
    }
    outs.into_iter().filter(|(c, o)| *c && !o.modes.is_empty()).map(|x| x.1).map(|mut o| {
        o.on = o.on && o.mode.is_some();
        o
    }).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub name: String,
    pub on: bool,
    pub mode: String,
    pub rate: String,
    pub rotation: String,
    pub primary: bool,
    pub x: i32,
    pub y: i32,
}

pub fn current(outs: &[Screen]) -> Vec<Want> {
    outs.iter().map(|o| Want {
        name: o.name.clone(), on: o.on, mode: o.mode.clone().unwrap_or_else(|| o.full()),
        rate: o.rate.clone().unwrap_or_else(|| o.modes[0].1[0].clone()), rotation: o.rotation.clone(), primary: o.primary, x: o.x, y: o.y,
    }).collect()
}

pub fn full_size(o: &Screen) -> String {
    o.full()
}

pub fn layout_command(want: &[Want]) -> Vec<String> {
    let mut cmd = vec!["xrandr".to_string()];
    for w in want {
        cmd.extend(["--output".into(), w.name.clone()]);
        if !w.on {
            cmd.push("--off".into());
            continue;
        }
        cmd.extend(["--mode".into(), w.mode.clone(), "--rate".into(), w.rate.clone(), "--pos".into(), format!("{}x{}", w.x, w.y),
                    "--rotate".into(), w.rotation.clone()]);
        if w.primary {
            cmd.push("--primary".into());
        }
    }
    cmd
}

/// Work out the final layout. side: where later screens go, or "same" for one picture on all of them.
pub fn plan(outs: &[Screen], mut want: Vec<Want>, side: &str) -> Res<Vec<Want>> {
    let mut on: Vec<usize> = (0..want.len()).filter(|i| want[*i].on).collect();
    if on.is_empty() {
        return Err("At least one screen must stay on".into());
    }
    on.sort_by_key(|i| !want[*i].primary);
    let mut same = None;
    if side == "same" && on.len() > 1 {
        let area = |m: &str| { let (w, h) = size(m, "normal"); w as i64 * h as i64 };
        same = Some(outs[on[0]].modes.iter().map(|m| &m.0).filter(|m| on.iter().all(|i| !outs[*i].rates(m).is_empty()))
            .max_by_key(|m| area(m)).cloned().ok_or("These screens have no size in common, so they can't show the same picture")?);
    }
    let (mut x, mut y) = (0, 0);
    for (n, &i) in on.iter().enumerate() {
        let (o, w) = (&outs[i], &mut want[i]);
        if let Some(m) = &same {
            (w.mode, w.rate, w.rotation) = (m.clone(), o.rates(m)[0].clone(), "normal".into());
        }
        if o.rates(&w.mode).is_empty() {
            w.mode = o.full();
        }
        if !o.rates(&w.mode).contains(&w.rate) {
            w.rate = o.rates(&w.mode)[0].clone();
        }
        let (sw, sh) = size(&w.mode, &w.rotation);
        (w.x, w.y) = match side {
            "same" => (0, 0),
            "left" => { x -= sw; (x, 0) }
            "above" => { y -= sh; (0, y) }
            "below" => { y += sh; (0, y - sh) }
            _ => { x += sw; (x - sw, 0) }
        };
        w.primary = n == 0;
    }
    let (mx, my) = (on.iter().map(|i| want[*i].x).min().unwrap(), on.iter().map(|i| want[*i].y).min().unwrap());
    for (i, w) in want.iter_mut().enumerate() {
        if on.contains(&i) {
            (w.x, w.y) = (w.x - mx, w.y - my);
        } else {
            w.primary = false;
        }
    }
    Ok(want)
}

pub fn side_of(outs: &[Screen]) -> &'static str {
    let mut on: Vec<_> = outs.iter().filter(|o| o.on).collect();
    on.sort_by_key(|o| !o.primary);
    let [a, b, ..] = on[..] else { return "right" };
    if (a.x, a.y) == (b.x, b.y) {
        "same"
    } else if b.y >= a.y + a.size().1 {
        "below"
    } else if b.y + b.size().1 <= a.y {
        "above"
    } else if b.x < a.x {
        "left"
    } else {
        "right"
    }
}

/// XFCE recognises a screen by the SHA-1 of the first 128 bytes of its EDID.
pub fn screen_ids(text: &str) -> HashMap<String, String> {
    let (mut ids, mut name, mut data): (HashMap<_, _>, String, Option<String>) = (HashMap::new(), String::new(), None);
    for line in text.lines().chain(["end"]) {
        let t = line.trim();
        if let Some(d) = data.as_mut().filter(|_| line.starts_with(char::is_whitespace) && t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit())) {
            d.push_str(t);
            continue;
        }
        if let Some(d) = data.take().filter(|d| !d.is_empty()) {
            let bytes: Vec<u8> = (0..d.len().min(256) / 2).filter_map(|i| u8::from_str_radix(&d[2 * i..2 * i + 2], 16).ok()).collect();
            if let Some(sum) = glib::compute_checksum_for_data(glib::ChecksumType::Sha1, &bytes) {
                ids.insert(name.clone(), sum.to_string());
            }
        }
        let w: Vec<_> = line.split(' ').collect();
        if w.len() > 1 && !w[0].is_empty() && (w[1] == "connected" || w[1] == "disconnected") {
            name = w[0].into();
        } else if t == "EDID:" {
            data = Some(String::new());
        }
    }
    ids
}

/// Store it where XFCE looks at login and when a screen is plugged in.
pub fn save_layout(layout: &[Want]) -> Res<()> {
    let ids = screen_ids(&sh(&["xrandr", "--prop"])?);
    for f in layout {
        let base = format!("/Default/{}", f.name);
        let set = |p: &str, k: &str, v: &str| xf_set("displays", &format!("{base}{p}"), k, v);
        if let Some(id) = ids.get(&f.name) {
            set("/EDID", "string", id)?;
        }
        set("", "string", if is_laptop(&f.name) { "Laptop" } else { &f.name })?;
        set("/Active", "bool", &f.on.to_string())?;
        if f.on {
            let turn = match f.rotation.as_str() { "left" => "90", "inverted" => "180", "right" => "270", _ => "0" };
            set("/Resolution", "string", &f.mode)?;
            set("/RefreshRate", "double", &f.rate)?;
            set("/Rotation", "int", turn)?;
            set("/Reflection", "string", "0")?;
            set("/Primary", "bool", &f.primary.to_string())?;
            set("/Position/X", "int", &f.x.to_string())?;
            set("/Position/Y", "int", &f.y.to_string())?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ sound ---
#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    pub id: u64,
    pub node: String,
    pub name: String,
    pub port: String,
    pub media: String,
    pub volume: f64,
    pub mute: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Sound {
    pub sinks: Vec<Audio>,
    pub sources: Vec<Audio>,
    pub apps: Vec<Audio>,
    pub sink: String,
    pub source: String,
}

pub fn parse_audio(dump: &Value) -> Sound {
    let mut s = Sound::default();
    let mut routes = HashMap::new(); // what the sound card calls its active ports, such as "Speakers"
    let all: &[Value] = dump.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    for o in all {
        for r in o["info"]["params"]["Route"].as_array().into_iter().flatten() {
            routes.insert((o["id"].as_u64(), r["device"].as_u64()), r["description"].as_str().unwrap_or("").to_string());
        }
        for m in o["metadata"].as_array().into_iter().flatten() {
            let name = || m["value"]["name"].as_str().unwrap_or("").to_string();
            match m["key"].as_str() {
                Some("default.audio.sink") => s.sink = name(),
                Some("default.audio.source") => s.source = name(),
                _ => {}
            }
        }
    }
    for o in all {
        let p = &o["info"]["props"];
        let num = |k: &str| p[k].as_u64().or_else(|| p[k].as_str().and_then(|x| x.parse().ok()));
        let vol = o["info"]["params"]["Props"].as_array().into_iter().flatten().find(|x| x["channelVolumes"].is_array()).unwrap_or(&Value::Null);
        let loud = vol["channelVolumes"].as_array().and_then(|c| c.iter().filter_map(|x| x.as_f64()).reduce(f64::max)).unwrap_or(1.0);
        let name = ["application.name", "node.description", "node.nick", "node.name"].iter()
            .find_map(|k| p[*k].as_str().filter(|x| !x.is_empty())).unwrap_or("?").to_string();
        let a = Audio { id: o["id"].as_u64().unwrap_or(0), node: p["node.name"].as_str().unwrap_or("").into(), name,
                        port: num("card.profile.device").and_then(|d| routes.get(&(num("device.id"), Some(d))).cloned()).unwrap_or_default(),
                        media: p["media.name"].as_str().unwrap_or("").into(), volume: loud.cbrt() * 100.0, mute: vol["mute"].as_bool().unwrap_or(false) };
        match p["media.class"].as_str() {
            Some("Audio/Sink") => s.sinks.push(a),
            Some("Audio/Source") => s.sources.push(a),
            Some("Stream/Output/Audio") if p["media.role"] != "event" && !a.name.contains("speech-dispatcher") => s.apps.push(a),
            _ => {}
        }
    }
    s
}

pub fn sound_state() -> Res<Sound> {
    serde_json::from_str(&sh(&["pw-dump"])?).map(|v| parse_audio(&v)).map_err(|e| e.to_string())
}

pub fn set_volume(target: &str, v: f64) -> Res<()> {
    sh(&["wpctl", "set-volume", target, &format!("{:.2}", v / 100.0)]).map(|_| ())
}

/// Let the person hear how loud it is now. Without PipeWire's player there is just no sound.
pub fn ding() {
    let f = glib::user_runtime_dir().join("xettings/volume.wav");
    // The file's age also says when it was last played: a key held down shouldn't pile up sounds.
    if !prefs().ding || std::fs::metadata(&f).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_millis() < 110)) {
        return;
    }
    if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
    if std::fs::write(&f, include_bytes!("../data/volume.wav")).is_ok() {
        let _ = launch(&["pw-play", "--media-role=event", &f.to_string_lossy()]);
    }
}

// ------------------------------------------------------- Bluetooth files ---
/// obexd refuses to write anywhere but this folder, so files land here first.
pub fn obex_root() -> PathBuf {
    glib::user_cache_dir().join("obexd")
}

pub fn received() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Documents).unwrap_or_else(|| glib::home_dir().join("Documents")).join("Bluetooth")
}

fn pins_file() -> PathBuf {
    glib::user_data_dir().join("xettings/clipboard-pins.json")
}

pub fn pins_load() -> Vec<String> {
    serde_json::from_value(load_json(&pins_file())).unwrap_or_default()
}

/// Only this user may read them.
pub fn pins_save(list: &[String]) -> Res<()> {
    write_file_mode(&pins_file(), &json!(list).to_string(), Some(0o600))
}

fn history_file() -> PathBuf {
    glib::user_data_dir().join("xettings/history.json")
}

pub fn history_load() -> Vec<Value> {
    match load_json(&history_file()) {
        Value::Array(a) => a.into_iter().filter(|x| x.is_object()).collect(),
        _ => vec![],
    }
}

pub fn history_save(mut items: Vec<Value>) -> Res<()> {
    items.truncate(200);
    write_file(&history_file(), &Value::Array(items).to_string())
}

pub fn history_add(kind: &str, name: &str, path: &str, device: &str, ok: bool) {
    let mut all = vec![json!({"kind": kind, "name": name, "path": path, "device": device, "ok": ok, "time": now()})];
    all.extend(history_load());
    let _ = history_save(all);
}

/// A safe file name for one sent by another device.
pub fn safe_name(name: &str) -> String {
    let last = name.replace('\\', "/").rsplit('/').next().unwrap_or("").to_string();
    let clean: String = last.chars().filter(|c| !c.is_control()).collect();
    let clean: String = clean.trim_start_matches(['.', ' ']).chars().take(150).collect();
    if clean.is_empty() { "received-file".into() } else { clean }
}

/// An unused path in `folder` for that name.
pub fn free_path(folder: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    };
    let (mut path, mut n) = (folder.join(name), 1);
    while path.symlink_metadata().is_ok() {
        path = folder.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    path
}

/// Move a received file to Documents/Bluetooth.
pub fn keep_received(temp: &Path, name: &str) -> Res<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let folder = received();
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let target = free_path(&folder, name);
    if std::fs::rename(temp, &target).is_err() {
        std::fs::copy(temp, &target).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(temp);
    }
    let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600));
    Ok(target)
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

// -------------------------------------------------------------- terminal ---
/// Run a script in a terminal window that stays open until Enter.
pub fn terminal(script: &str) -> Res<()> {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    // Terminals split a command line in different ways, so give them one plain file name.
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 8;
    let f = glib::user_runtime_dir().join(format!("xettings/run-{n}.sh"));
    write_file_mode(&f, &format!("{script}\necho; read -rp 'Press Enter to close this window. '\n"), Some(0o600))?;
    let f = f.to_string_lossy().into_owned();
    if has("xfce4-terminal") {
        return launch(&["xfce4-terminal", "-x", "bash", &f]);
    }
    if has("qterminal") {
        return launch(&["qterminal", "-e", &format!("bash {}", shell_quote(&f))]);
    }
    for term in ["x-terminal-emulator", "alacritty", "kitty", "konsole", "xterm"] {
        if has(term) {
            return launch(&[term, "-e", "bash", &f]);
        }
    }
    if has("gnome-terminal") {
        return launch(&["gnome-terminal", "--", "bash", &f]);
    }
    Err("No supported terminal emulator found".into())
}

// ------------------------------------------------------------------ apps ---
#[derive(Clone, Debug, PartialEq, Default)]
pub struct App {
    pub id: String,
    pub name: String,
    pub about: String,
    pub icon: String,
    /// Empty when no package brought it.
    pub package: String,
    pub size: f64,
    /// From the Kali tools menu.
    pub tool: bool,
}

/// "nmap: /usr/share/applications/kali-nmap.desktop" to file name and package.
pub fn parse_owners(text: &str) -> HashMap<String, String> {
    text.lines().filter(|l| !l.starts_with("diversion ")).filter_map(|l| {
        let (who, path) = l.rsplit_once(": ")?;
        let first = who.split(',').next()?.split(':').next()?.trim();
        Some((path.rsplit('/').next()?.to_string(), first.to_string()))
    }).collect()
}

fn parse_pacman_owners(text: &str) -> HashMap<String, String> {
    text.lines().filter_map(|l| {
        let (path, rest) = l.rsplit_once(" is owned by ")?;
        let pkg = rest.split_whitespace().next()?;
        Some((path.rsplit('/').next()?.to_string(), pkg.to_string()))
    }).collect()
}

fn parse_pacman_size(val: &str) -> f64 {
    let mut parts = val.split_whitespace();
    let num: f64 = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0.0);
    match parts.next().unwrap_or("") {
        "KiB" => num * 1024.0,
        "MiB" => num * 1024.0 * 1024.0,
        "GiB" => num * 1024.0 * 1024.0 * 1024.0,
        "TiB" => num * 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => num,
    }
}

fn pacman_sizes() -> HashMap<String, f64> {
    let mut sizes = HashMap::new();
    let mut name = String::new();
    for line in try_sh(&["pacman", "-Qi"]).lines() {
        if let Some(v) = line.strip_prefix("Name") {
            if let Some((_, val)) = v.split_once(':') {
                name = val.trim().to_string();
            }
        } else if let Some(v) = line.strip_prefix("Installed Size") {
            if let Some((_, val)) = v.split_once(':') {
                if !name.is_empty() {
                    sizes.insert(name.clone(), parse_pacman_size(val.trim()));
                }
            }
        }
    }
    sizes
}

pub fn apps() -> Vec<App> {
    let dir = "/usr/share/applications";
    let arch = is_arch();
    let mut owners = if arch {
        let files: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "desktop"))
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        if files.is_empty() {
            HashMap::new()
        } else {
            let mut cmd = vec!["pacman", "-Qo"];
            cmd.extend(files.iter().map(String::as_str));
            parse_pacman_owners(&try_sh(&cmd))
        }
    } else {
        parse_owners(&try_sh(&["dpkg-query", "-S", &format!("{dir}/*.desktop")]))
    };
    // Some entries are written while installing, so nobody owns them. Those of Kali name their package.
    // For the others (Spotify) ask who owns the program they start, and believe it only if the names
    // fit (never "python3" for a script). One question for all: each takes most of a second.
    let mut programs: Vec<(String, String)> = vec![];
    for a in gio::AppInfo::all().iter().filter(|a| a.should_show()) {
        let Some(id) = a.id().map(|i| i.to_string()).filter(|i| !owners.contains_key(i)) else { continue };
        let Ok(file) = std::fs::read_to_string(Path::new(dir).join(&id)) else { continue };
        if let Some(p) = file.lines().find_map(|l| l.strip_prefix("X-Kali-Package=")) {
            owners.insert(id, p.trim().to_string());
        } else if let Some(exe) = a.executable() {
            let real = ["/usr/bin", "/usr/local/bin"].iter().find_map(|d| Path::new(d).join(&exe).canonicalize().ok());
            programs.extend(real.map(|r| (id, r.to_string_lossy().into_owned())));
        }
    }
    if !programs.is_empty() {
        let found = if arch {
            let mut ask = vec!["pacman", "-Qo"];
            ask.extend(programs.iter().map(|p| p.1.as_str()));
            parse_pacman_owners(&try_sh(&ask))
        } else {
            let mut ask = vec!["dpkg-query", "-S"];
            ask.extend(programs.iter().map(|p| p.1.as_str()));
            parse_owners(&try_sh(&ask))
        };
        for (id, path) in &programs {
            let owner = path.rsplit('/').next().and_then(|n| found.get(n));
            if let Some(p) = owner.filter(|p| p.contains(id.trim_end_matches(".desktop"))) {
                owners.insert(id.clone(), p.clone());
            }
        }
    }
    let sizes: HashMap<String, f64> = if arch {
        pacman_sizes()
    } else {
        try_sh(&["dpkg-query", "-W", "-f", "${Package}\t${Installed-Size}\n"]).lines()
            .filter_map(|l| l.split_once('\t').map(|(p, s)| (p.to_string(), s.parse::<f64>().unwrap_or(0.0) * 1024.0))).collect()
    };
    let local = glib::user_data_dir().join("applications");
    let mut all: Vec<App> = gio::AppInfo::all().iter().filter(|a| a.should_show()).filter_map(|a| {
        let id = a.id()?.to_string();
        // A file of the same name in the home folder belongs to no package.
        let package = if local.join(&id).exists() { String::new() } else { owners.get(&id).filter(|p| sizes.contains_key(*p)).cloned().unwrap_or_default() };
        Some(App { name: a.name().into(), about: a.description().map(|d| d.to_string()).unwrap_or_default(),
                   icon: a.icon().and_then(|i| IconExt::to_string(&i)).map(|i| i.to_string()).unwrap_or_else(|| "application-x-executable".into()),
                   size: sizes.get(&package).copied().unwrap_or(0.0), tool: id.starts_with("kali-"), package, id })
    }).collect();
    all.sort_by_key(|a| (a.name.to_lowercase(), a.id.clone()));
    all
}

/// A command line of a menu entry without its places for files.
pub fn plain_command(line: &str) -> String {
    Regex::new(r"(\s+--)?\s*%[a-zA-Z]").unwrap().replace_all(line, "").replace("%%", "%")
}

pub fn open_app(id: &str) -> Res<()> {
    let a = gio::AppInfo::all().into_iter().find(|a| a.id().as_deref() == Some(id)).ok_or("It isn't installed any more")?;
    let file = try_sh(&["sh", "-c", "for d in \"${XDG_DATA_HOME:-$HOME/.local/share}\" /usr/local/share /usr/share; do [ -f \"$d/applications/$1\" ] && exec cat \"$d/applications/$1\"; done", "sh", id]);
    let main = file.split("\n[").next().unwrap_or("");
    if main.lines().any(|l| l.trim().eq_ignore_ascii_case("terminal=true")) {
        let line = plain_command(&a.commandline().map(|c| c.to_string_lossy().into_owned()).unwrap_or_default());
        let argv = glib::shell_parse_argv(&line).map_err(|e| format!("Couldn't parse command: {e}"))?;
        let safe = argv.iter().map(|s| shell_quote(&s.to_string_lossy())).collect::<Vec<_>>().join(" ");
        return terminal(&safe);
    }
    let ctx = gio::AppLaunchContext::new();
    ctx.unsetenv("GDK_BACKEND"); // only meant for this program
    a.launch(&[], Some(&ctx)).map_err(|e| e.message().to_string())
}

/// Without these the computer, the desktop or this program stops working.
pub fn needed(package: &str) -> bool {
    const NAMES: [&str; 45] = ["apt", "dpkg", "sudo", "systemd", "bash", "pkexec", "polkitd", "mate-polkit", "lightdm", "lightdm-gtk-greeter", "xserver-xorg-core",
        "xserver-xorg-video-amdgpu", "xfce4", "xfce4-session", "xfce4-panel", "xfce4-settings", "xfwm4", "xfdesktop4", "kali-desktop-xfce", "kali-desktop-core",
        "network-manager", "pipewire", "wireplumber", "libgtk-4-1", "libadwaita-1-0", "qterminal",
        "base", "mesa", "linux-firmware", "mkinitcpio",
        "pacman", "glibc", "linux", "linux-zen", "linux-lts", "linux-hardened", "xorg-server", "xfdesktop", "networkmanager",
        "gtk4", "libadwaita", "polkit", "xfce4-terminal", "grub", "systemd-libs"];
    NAMES.contains(&package) || ["linux-image-", "firmware-", "grub-", "fprintd"].iter().any(|p| package.starts_with(p))
}

/// The "Remv" lines of a rehearsal.
pub fn parse_removal(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| l.strip_prefix("Remv ")).filter_map(|l| l.split_whitespace().next()).map(|p| p.split(':').next().unwrap_or(p).to_string()).collect()
}

/// What would go with a package. Nothing is changed.
pub fn removal(package: &str) -> Res<Vec<String>> {
    let (o, gone) = if is_arch() {
        let o = exec(&["pacman", "-Rs", "--print-format", "%n", "--", package], None, 60)?;
        let gone: Vec<String> = o.out.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
        (o, gone)
    } else {
        let o = exec(&["apt-get", "-s", "remove", "--", package], None, 60)?;
        let gone = parse_removal(&o.out);
        (o, gone)
    };
    if !o.ok || gone.is_empty() {
        return Err("The desktop needs this app, so it stays".into());
    }
    match gone.iter().find(|p| needed(p)) {
        Some(p) => Err(format!("It can't be removed: {p} would go too, and the computer needs that")),
        None => Ok(gone),
    }
}

/// The system's own password window asks first. No time limit that could stop it half way.
pub fn as_admin(cmd: &[&str]) -> Res<()> {
    as_admin_with(cmd, None)
}

/// Did the person close the password window?
fn refused(o: &Out) -> bool {
    !o.ok && ["dismissed", "Not authorized", "Access denied", "authentication required"].iter().any(|t| o.err.contains(t))
}

/// For programs that ask for the password themselves when they need it, such as timedatectl.
pub fn ask_system(cmd: &[&str]) -> Res<()> {
    let o = exec(cmd, None, 3600)?;
    if refused(&o) {
        return Err("Cancelled, nothing was changed".into());
    }
    checked(cmd, o).map(|_| ())
}

/// Secrets go in through `stdin`: other programs can read a command line.
pub fn as_admin_with(cmd: &[&str], stdin: Option<String>) -> Res<()> {
    let mut all = vec!["pkexec"];
    all.extend(cmd);
    let o = exec(&all, stdin, 6 * 3600)?;
    if refused(&o) {
        return Err("Cancelled, nothing was changed".into());
    }
    if o.err.contains("Could not get lock") || o.err.contains("Unable to acquire") {
        return Err("Another install is running. Try again when it is done.".into());
    }
    checked(cmd, o).map(|_| ()).map_err(|e| e.lines().last().unwrap_or("It didn't work").to_string())
}

/// Remove a package, but only if exactly what the person agreed to would go.
pub fn uninstall(package: &str, agreed: &[String]) -> Res<()> {
    if removal(package)? != agreed {
        return Err("Something changed meanwhile. Please try again.".into());
    }
    if is_arch() {
        as_admin(&["pacman", "-Rs", "--noconfirm", "--", package])
    } else {
        as_admin(&["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "remove", "-y", "--", package])
    }
}

// --------------------------------------------------------------- storage ---
pub fn bytes(n: f64) -> String {
    match n {
        n if n >= 1e10 => format!("{:.0} GB", n / 1e9),
        n if n >= 1e9 => format!("{:.1} GB", n / 1e9),
        n if n >= 1e6 => format!("{:.0} MB", n / 1e6),
        n => format!("{:.0} kB", (n / 1e3).ceil()),
    }
}

pub fn tilde(path: &str) -> String {
    let home = glib::home_dir().to_string_lossy().into_owned();
    match path.strip_prefix(&home) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("~{rest}"),
        _ => path.into(),
    }
}

#[derive(Clone, Debug)]
pub struct Place {
    pub name: String,
    /// Empty for the hidden folders together.
    pub path: String,
    pub icon: String,
    pub size: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Junk { Packages, Trash, Cache, Logs }

#[derive(Clone, Debug)]
pub struct Scan {
    pub places: Vec<Place>,
    pub junk: Vec<(Junk, f64)>,
    pub large: Vec<(f64, String)>,
}

/// Every file below a folder, on the same disk, without following links.
fn walk(dir: &Path, each: &mut dyn FnMut(&Path, &std::fs::Metadata)) {
    use std::os::unix::fs::MetadataExt;
    let Ok(dev) = std::fs::symlink_metadata(dir).map(|m| m.dev()) else { return };
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue }; // of the link itself
            if m.is_dir() {
                if m.dev() == dev { todo.push(e.path()) }
            } else if m.is_file() {
                each(&e.path(), &m);
            }
        }
    }
}

fn on_disk(m: &std::fs::Metadata) -> f64 {
    use std::os::unix::fs::MetadataExt;
    m.blocks() as f64 * 512.0 / m.nlink().max(1) as f64
}

fn total(dir: &Path) -> f64 {
    let mut n = 0.0;
    walk(dir, &mut |_, m| n += on_disk(m));
    n
}

fn unused(m: &std::fs::Metadata) -> bool {
    let day = Duration::from_secs(24 * 3600);
    [m.modified(), m.accessed()].into_iter().all(|t| t.ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e > day))
}

pub fn scan() -> Scan {
    let home = glib::home_dir();
    let (mut places, mut large, mut hidden, mut loose) = (vec![], vec![], 0.0, 0.0);
    for e in std::fs::read_dir(&home).into_iter().flatten().flatten() {
        let (Ok(m), name) = (e.metadata(), e.file_name().to_string_lossy().into_owned()) else { continue };
        if !m.is_dir() {
            if m.is_file() { loose += on_disk(&m) }
            continue;
        }
        if name.starts_with('.') {
            hidden += total(&e.path());
            continue;
        }
        let mut size = 0.0;
        walk(&e.path(), &mut |p, m| {
            size += on_disk(m);
            let inside = p.strip_prefix(&home).unwrap_or(p);
            if m.len() >= 100_000_000 && !inside.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) {
                large.push((m.len() as f64, p.to_string_lossy().into_owned()));
            }
        });
        let icon = match name.as_str() {
            "Documents" => "folder-documents-symbolic", "Downloads" => "folder-download-symbolic", "Pictures" => "folder-pictures-symbolic",
            "Videos" => "folder-videos-symbolic", "Music" => "folder-music-symbolic", _ => "folder-symbolic" };
        places.push(Place { name, path: e.path().to_string_lossy().into_owned(), icon: icon.into(), size });
    }
    places.push(Place { name: "Files in your home folder".into(), path: home.to_string_lossy().into_owned(), icon: "user-home-symbolic".into(), size: loose });
    places.push(Place { name: "App data".into(), path: String::new(), icon: "applications-system-symbolic".into(), size: hidden });
    places.sort_by(|a, b| b.size.total_cmp(&a.size));
    large.sort_by(|a, b| b.0.total_cmp(&a.0));
    large.truncate(10);
    let mut cache = 0.0;
    walk(&glib::user_cache_dir(), &mut |_, m| if unused(m) { cache += on_disk(m) });
    let mut pkgs = 0.0;
    if is_arch() {
        walk(Path::new("/var/cache/pacman/pkg"), &mut |p, m| {
            if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains(".pkg.tar.")) {
                pkgs += on_disk(m);
            }
        });
    } else {
        walk(Path::new("/var/cache/apt/archives"), &mut |p, m| if p.extension().is_some_and(|x| x == "deb") { pkgs += on_disk(m) });
    }
    let logs = (total(Path::new("/var/log/journal")) - 1e8).max(0.0);
    let junk = vec![(Junk::Packages, pkgs), (Junk::Trash, total(&glib::user_data_dir().join("Trash/files"))), (Junk::Cache, cache), (Junk::Logs, logs)];
    Scan { places, junk, large }
}

pub fn clean(what: Junk) -> Res<()> {
    match what {
        Junk::Packages => {
            if is_arch() {
                if has("paccache") {
                    as_admin(&["paccache", "-rk2"])
                } else {
                    as_admin(&["pacman", "-Sc", "--noconfirm"])
                }
            } else {
                as_admin(&["apt-get", "clean"])
            }
        }
        Junk::Logs => as_admin(&["journalctl", "--vacuum-size=100M"]),
        Junk::Trash => sh(&["gio", "trash", "--empty"]).map(|_| ()),
        Junk::Cache => {
            walk(&glib::user_cache_dir(), &mut |p, m| if unused(m) { let _ = std::fs::remove_file(p); });
            Ok(())
        }
    }
}

pub fn trash(path: &str) -> Res<()> {
    gio::File::for_path(path).trash(gio::Cancellable::NONE).map_err(|e| e.message().to_string())
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Drive {
    pub path: String,
    /// The whole device this is a part of, and all its open parts.
    pub parent: String,
    pub name: String,
    pub kind: String,
    pub size: f64,
    pub mounted: String,
    pub removable: bool,
}

/// Drives a person can use, from `lsblk -J -b`: not the system's own parts, swap or virtual ones.
pub fn parse_drives(v: &Value) -> Vec<Drive> {
    let yes = |v: &Value| v.as_bool().unwrap_or(false);
    let text = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
    let mut all = vec![];
    for d in v["blockdevices"].as_array().into_iter().flatten() {
        if !["disk", "rom"].contains(&text(&d["type"]).as_str()) {
            continue;
        }
        let parts = d["children"].as_array().cloned().unwrap_or_else(|| vec![d.clone()]);
        for p in &parts {
            let (kind, at) = (text(&p["fstype"]), text(&p["mountpoint"]));
            let system = at == "/" || at == "[SWAP]" || ["/boot", "/home", "/usr", "/var"].iter().any(|s| at.starts_with(s));
            if kind.is_empty() || system || ["swap", "crypto_LUKS", "LVM2_member", "linux_raid_member"].contains(&kind.as_str())
                || text(&p["parttypename"]).starts_with("EFI") || text(&p["parttypename"]).contains("recovery") {
                continue;
            }
            let name = [text(&p["label"]), text(&d["model"])].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| "Drive".into());
            let kind = match kind.as_str() { "vfat" => "FAT32".into(), "ntfs" => "Windows (NTFS)".into(), k => k.to_string() };
            all.push(Drive { path: text(&p["path"]), parent: text(&d["path"]), name, kind, size: p["size"].as_f64().unwrap_or(0.0), mounted: at,
                             removable: yes(&d["rm"]) || yes(&d["hotplug"]) });
        }
    }
    all
}

pub fn drives() -> Vec<Drive> {
    let t = try_sh(&["lsblk", "-J", "-b", "-o", "PATH,LABEL,SIZE,FSTYPE,MOUNTPOINT,RM,HOTPLUG,TYPE,MODEL,PARTTYPENAME"]);
    parse_drives(&serde_json::from_str(&t).unwrap_or(Value::Null))
}

/// Open a drive if needed; returns its folder.
pub fn mount(d: &Drive) -> Res<String> {
    let now = |p: &str| drives().into_iter().find(|x| x.path == p).map(|x| x.mounted).unwrap_or_default();
    let at = now(&d.path);
    if !at.is_empty() {
        return Ok(at);
    }
    let r = exec(&["udisksctl", "mount", "-b", &d.path], None, 300).and_then(|o| checked(&["udisksctl"], o));
    let at = now(&d.path);
    if at.is_empty() { Err(r.err().unwrap_or_else(|| "It couldn't be opened".into())) } else { Ok(at) }
}

pub fn eject(d: &Drive) -> Res<()> {
    for x in drives().iter().filter(|x| x.parent == d.parent && !x.mounted.is_empty()) {
        sh(&["udisksctl", "unmount", "-b", &x.path]).map_err(|e| if e.contains("busy") { "It is still in use. Close its files first.".to_string() } else { e })?;
    }
    // Memory card readers can't be switched off; closing the drive is enough there.
    try_sh(&["udisksctl", "power-off", "-b", &d.parent]);
    Ok(())
}
