//! Time and region: clock, time zone, language and formats.
use crate::core::*;
use crate::sys::{self, as_admin, ask_system, read, sh, try_sh, xf_all, xf_set, Res};
use crate::ui;
use adw::prelude::*;
use gtk::glib;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

/// What follows the region. The rest follows the language.
const FORMATS: [&str; 5] = ["LC_TIME", "LC_NUMERIC", "LC_MONETARY", "LC_PAPER", "LC_MEASUREMENT"];

// ---------------------------------------------------------------- system ---
/// The time part of a clock format such as "%a %d %b  %H:%M".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub day24: bool,
    pub seconds: bool,
}

const TIMES: [(&str, Clock); 10] = [("%H:%M:%S", Clock { day24: true, seconds: true }), ("%T", Clock { day24: true, seconds: true }),
    ("%H:%M", Clock { day24: true, seconds: false }), ("%R", Clock { day24: true, seconds: false }),
    ("%I:%M:%S %p", Clock { day24: false, seconds: true }), ("%r", Clock { day24: false, seconds: true }), ("%l:%M:%S %P", Clock { day24: false, seconds: true }),
    ("%I:%M %p", Clock { day24: false, seconds: false }), ("%l:%M %p", Clock { day24: false, seconds: false }), ("%l:%M %P", Clock { day24: false, seconds: false })];

pub fn read_clock(format: &str) -> Option<Clock> {
    TIMES.iter().find(|t| format.contains(t.0)).map(|t| t.1)
}

/// The same format with another way to show the time.
pub fn write_clock(format: &str, c: Clock) -> Option<String> {
    let old = TIMES.iter().find(|t| format.contains(t.0))?.0;
    let new = match (c.day24, c.seconds) { (true, false) => "%H:%M", (true, true) => "%H:%M:%S", (false, false) => "%I:%M %p", (false, true) => "%I:%M:%S %p" };
    Some(format.replace(old, new))
}

/// The top bar's clocks and their formats.
fn clocks() -> Vec<(String, String)> {
    let all = xf_all("xfce4-panel");
    all.iter().filter(|x| x.1 == "clock" && x.0.starts_with("/plugins/")).map(|(p, _)| {
        let key = format!("{p}/digital-time-format");
        let v = all.iter().find(|x| x.0 == key).map(|_| sys::xf_get("xfce4-panel", &key).unwrap_or_default()).unwrap_or_else(|| "%R".into());
        (key, v)
    }).collect()
}

fn set_clocks(c: Clock) -> Res<()> {
    for (p, f) in clocks() {
        if let Some(new) = write_clock(&f, c) { xf_set("xfce4-panel", &p, "string", &new)? }
    }
    Ok(())
}

/// "Africa/Algiers" as "Algiers" and "Africa · UTC+01:00".
pub fn zone_name(id: &str) -> (String, String) {
    let nice = id.replace('_', " ");
    let (area, city) = nice.rsplit_once('/').unwrap_or(("", &nice));
    let now = glib::DateTime::now(&glib::TimeZone::new(Some(id))).ok();
    let m = now.map(|d| d.utc_offset().as_minutes()).unwrap_or(0);
    let off = format!("UTC{}{:02}:{:02}", if m < 0 { '-' } else { '+' }, m.abs() / 60, m.abs() % 60);
    (city.to_string(), if area.is_empty() { off } else { format!("{} · {off}", area.replace('/', ", ")) })
}

/// Values like LANG="fr_FR.UTF-8".
pub fn parse_vars(text: &str) -> Vec<(String, String)> {
    text.lines().filter(|l| !l.trim_start().starts_with('#')).filter_map(|l| l.trim().split_once('=')).map(|(k, v)| (k.to_string(), v.trim_matches(['"', '\'']).to_string())).collect()
}

/// "ar_DZ" to "Arabic (Algeria)", from the first lines of the system's own file for it.
pub fn parse_locale(text: &str) -> Option<String> {
    let get = |k: &str| text.lines().take(80).find_map(|l| l.strip_prefix(k)).map(|v| v.trim().trim_matches('"').to_string()).filter(|v| !v.is_empty());
    let lang = get("language ")?;
    Some(match get("territory ") { Some(t) => format!("{lang} ({t})"), None => lang })
}

fn bare(locale: &str) -> String {
    // "ca_ES.UTF-8@valencia" is the file "ca_ES@valencia"
    let (a, b) = locale.split_once('@').map(|(a, b)| (a, format!("@{b}"))).unwrap_or((locale, String::new()));
    format!("{}{b}", a.split('.').next().unwrap_or(a))
}

fn locale_name(locale: &str) -> String {
    if locale.is_empty() || locale == "C" || locale.starts_with("C.") || locale == "POSIX" { return "English (plain)".into() }
    parse_locale(&read(Path::new("/usr/share/i18n/locales").join(bare(locale)))).unwrap_or_else(|| locale.to_string())
}

/// All languages the system can have: name, and the locale to use.
fn locales() -> &'static [(String, String)] {
    static ALL: OnceLock<Vec<(String, String)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let known = read("/usr/share/i18n/SUPPORTED");
        let mut all: Vec<(String, String)> = if known.is_empty() {
            try_sh(&["locale", "-a"]).lines().filter(|l| l.to_lowercase().contains("utf") && !l.starts_with("C.")).map(|l| (locale_name(l), l.to_string())).collect()
        } else {
            known.lines().filter_map(|l| l.split_once(' ')).filter(|l| l.1.trim() == "UTF-8" && !l.0.starts_with("C.")).map(|l| (locale_name(l.0), l.0.to_string())).collect()
        };
        all.sort_by_key(|x| x.0.to_lowercase());
        all
    })
}

/// Makes the missing languages first, then saves all in one go, so there is one question for the password.
const SET_LOCALE: &str = r#"set -e
norm() { printf %s "$1" | tr A-Z a-z | tr -d -; }
make=
for l in "$1" "$2"; do
  if ! locale -a | tr A-Z a-z | tr -d - | grep -qxF "$(norm "$l")"; then
    [ -f /etc/locale.gen ] || { echo "This system can't add languages here" >&2; exit 1; }
    grep -qxF "$l UTF-8" /etc/locale.gen || printf '%s UTF-8\n' "$l" >> /etc/locale.gen
    make=yes
  fi
done
[ -z "$make" ] || locale-gen >/dev/null
shift 2
exec localectl set-locale "$@""#;

fn set_locale(lang: &str, region: &str) -> Res<()> {
    if ![lang, region].iter().all(|l| locales().iter().any(|x| x.1 == **l)) {
        return Err("The system doesn't know this language".into());
    }
    let mut vars = vec![format!("LANG={lang}")];
    if region != lang { vars.extend(FORMATS.iter().map(|f| format!("{f}={region}"))) }
    let mut cmd = vec!["sh", "-c", SET_LOCALE, "sh", lang, region];
    cmd.extend(vars.iter().map(|v| v.as_str()));
    as_admin(&cmd)
}

// ------------------------------------------------------------------ page ---
pub struct State {
    zone: String,
    auto: bool,
    can: bool,
    windows: bool,
    lang: String,
    region: String,
    names: [String; 2],
    clock: Option<Clock>,
}

pub struct RegionPage {
    base: Base,
    time: gtk::Label,
    date: gtk::Label,
    auto: Toggle,
    manual: adw::ActionRow,
    zone: adw::ActionRow,
    windows: Toggle,
    bar: adw::PreferencesGroup,
    day24: Toggle,
    seconds: Toggle,
    lang: adw::ActionRow,
    region: adw::ActionRow,
    now: RefCell<(String, String, String)>,
}

/// The locale as the system lists it: "en_US.utf8" is "en_US.UTF-8".
fn listed(l: &str) -> String {
    l.replace(".utf8", ".UTF-8")
}

impl Page for RegionPage {
    type State = State;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<State> + Send> {
        Box::new(|| {
            let t = parse_vars(&sh(&["timedatectl", "show"])?);
            let get = |k: &str| t.iter().find(|x| x.0 == k).map(|x| x.1.clone()).unwrap_or_default();
            let mut l = parse_vars(&read("/etc/locale.conf"));
            if l.is_empty() { l = parse_vars(&read("/etc/default/locale")) }
            let var = |k: &str| l.iter().find(|x| x.0 == k).map(|x| listed(&x.1));
            let lang = var("LANG").unwrap_or_else(|| "C.UTF-8".into());
            let region = var("LC_TIME").unwrap_or_else(|| lang.clone());
            Ok(State { zone: get("Timezone"), auto: get("NTP") == "yes", can: get("CanNTP") == "yes", windows: get("LocalRTC") == "yes",
                       names: [locale_name(&lang), locale_name(&region)], lang, region, clock: clocks().iter().find_map(|c| read_clock(&c.1)) })
        })
    }
    fn show(self: &Rc<Self>, s: State) {
        self.auto.set(s.auto);
        self.auto.row.set_sensitive(s.can);
        self.auto.row.set_subtitle(if s.can { "From the internet" } else { "Needs a time service, such as systemd-timesyncd" });
        self.manual.set_sensitive(!s.auto);
        self.manual.set_subtitle(if s.auto { "Turn off automatic time first" } else { "" });
        let (city, about) = zone_name(&s.zone);
        self.zone.set_subtitle(&format!("{city} · {about}"));
        self.windows.set(s.windows);
        self.bar.set_visible(s.clock.is_some());
        if let Some(c) = s.clock {
            self.day24.set(c.day24);
            self.seconds.set(c.seconds);
        }
        self.lang.set_subtitle(&s.names[0]);
        self.region.set_subtitle(&s.names[1]);
        self.now.replace((s.zone, s.lang, s.region));
        self.tick();
    }
}

impl RegionPage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let (time, date) = (ui::label("", &["title-1"]), ui::label("", &["dim-label"]));
        let icon = ui::badge("preferences-system-time-symbolic", "region", false);
        icon.set_pixel_size(ui::px(32.0));
        hero(&base.group("", ""), &[icon.upcast_ref(), words(&[&time, &date]).upcast_ref()], false, 18.0);
        let g = base.group("Time", "");
        let auto = Toggle::new(&g, "Set the time automatically", "From the internet");
        let (manual, change) = button_row(&g, "Set the time yourself", "", "Change");
        let zone = open_row(&g, "Time zone", "");
        let windows = Toggle::new(&g, "Windows is on this computer too", "Turn it on if one of them shows the wrong hour after you used the other");
        let bar = base.group("Clock in the top bar", "");
        let day24 = Toggle::new(&bar, "24-hour clock", "");
        let seconds = Toggle::new(&bar, "Show seconds", "");
        let g = base.group("Language and region", "Asks for your password. You see the change after your next login.");
        let lang = open_row(&g, "Language", "");
        let region = open_row(&g, "Dates, numbers and money", "");
        let keys = open_row(&g, "Keyboard languages", "What you type with is on the Keyboard page");
        let h = host.clone();
        keys.connect_activated(move |_| h.go("keyboard"));
        base.find("System language", &lang);
        base.find("Region and formats", &region);
        base.find("Date and time", &manual);
        let me = Rc::new(RegionPage { base, time, date, auto, manual, zone, windows, bar, day24, seconds, lang, region, now: RefCell::default() });
        let p = me.clone();
        me.auto.connect(move |on| p.act(move || {
            ask_system(&["timedatectl", "set-ntp", if on { "true" } else { "false" }])?;
            std::thread::sleep(Duration::from_millis(400)); // the service starts or stops after the answer
            Ok(())
        }, None));
        let p = me.clone();
        change.connect_clicked(move |_| p.ask_time());
        let p = me.clone();
        me.zone.connect_activated(move |_| p.ask_zone());
        let p = me.clone();
        me.windows.connect(move |on| p.act(move || ask_system(&["timedatectl", "set-local-rtc", if on { "true" } else { "false" }]), None));
        for t in [&me.day24, &me.seconds] {
            let p = me.clone();
            t.connect(move |_| {
                let c = Clock { day24: p.day24.get(), seconds: p.seconds.get() };
                p.act(move || set_clocks(c), None);
            });
        }
        for (r, first) in [(&me.lang, true), (&me.region, false)] {
            let p = me.clone();
            r.connect_activated(move |_| p.ask_locale(first));
        }
        let p = Rc::downgrade(&me);
        glib::timeout_add_seconds_local(1, move || {
            let Some(p) = p.upgrade() else { return glib::ControlFlow::Break };
            if p.base.host.showing(&p.base.page) { p.tick() }
            glib::ControlFlow::Continue
        });
        me
    }

    fn here(&self) -> Option<glib::DateTime> {
        glib::DateTime::now(&glib::TimeZone::new(Some(&self.now.borrow().0))).ok()
    }

    fn tick(&self) {
        let Some(d) = self.here() else { return };
        let f = if self.day24.get() || !self.bar.is_visible() { "%H:%M:%S" } else { "%I:%M:%S %p" };
        self.time.set_label(&d.format(f).unwrap_or_default());
        self.date.set_label(&d.format("%A, %e %B %Y").unwrap_or_default().replace("  ", " "));
    }

    fn ask_zone(self: &Rc<Self>) {
        let me = self.clone();
        in_thread(|| {
            let ids: Vec<String> = try_sh(&["timedatectl", "list-timezones"]).lines().map(|l| l.to_string()).collect();
            let names: Vec<(String, String)> = ids.iter().map(|i| zone_name(i)).collect();
            (ids, names)
        }, move |(ids, names)| {
            let p = me.clone();
            pick(&me.base.host.win, "Time zone", "Search a city, such as Algiers", &names, move |i| {
                let z = ids[i].clone();
                p.act(move || ask_system(&["timedatectl", "set-timezone", &z]), None);
            });
        });
    }

    fn ask_locale(self: &Rc<Self>, language: bool) {
        let me = self.clone();
        in_thread(locales, move |all| {
            let items: Vec<(String, String)> = all.iter().map(|(n, l)| (n.clone(), bare(l))).collect();
            let p = me.clone();
            pick(&me.base.host.win, if language { "Language" } else { "Dates, numbers and money" }, "Search a language or country", &items, move |i| {
                let (_, lang, region) = p.now.borrow().clone();
                let new = all[i].1.clone();
                // Formats that followed the language keep following it.
                let (l, r) = if !language { (lang, new) } else if lang == region { (new.clone(), new) } else { (new, region) };
                p.base.host.toast("This can take a few seconds");
                p.act(move || set_locale(&l, &r), Some("Done. Log out and in again to see it.".into()));
            });
        });
    }

    fn ask_time(self: &Rc<Self>) {
        let Some(now) = self.here() else { return };
        let d = adw::AlertDialog::new(Some("Set the time"), None);
        let day = gtk::Calendar::new();
        day.set_date(Some(&now));
        let spin = |top: f64, v: i32| {
            let s = gtk::SpinButton::with_range(0.0, top, 1.0);
            s.set_wrap(true);
            s.set_orientation(gtk::Orientation::Vertical);
            s.connect_output(|s| { s.set_text(&format!("{:02}", s.value_as_int())); glib::Propagation::Stop });
            s.set_value(v as f64);
            s
        };
        let (h, m) = (spin(23.0, now.hour()), spin(59.0, now.minute()));
        let line = ui::hbox(8);
        line.set_halign(gtk::Align::Center);
        line.append(&h);
        line.append(&ui::label(":", &["title-2"]));
        line.append(&m);
        let b = ui::vbox(12);
        b.append(&day);
        b.append(&line);
        d.set_extra_child(Some(&b));
        d.add_responses(&[("no", "Cancel"), ("yes", "Set")]);
        d.set_response_appearance("yes", adw::ResponseAppearance::Suggested);
        let p = self.clone();
        d.connect_response(None, move |_, r| if r == "yes" {
            let t = format!("{} {:02}:{:02}:00", day.date().format("%Y-%m-%d").unwrap_or_default(), h.value_as_int(), m.value_as_int());
            p.act(move || ask_system(&["timedatectl", "set-time", &t]), None);
        });
        d.present(Some(&self.base.host.win));
    }
}
