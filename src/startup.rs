//! Session and startup: what starts at login, and leaving.
use crate::core::*;
use crate::sys::{self, try_sh, xf_get, xf_set, Res};
use crate::ui;
use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const ENTRY: &str = "Desktop Entry";
/// The desktop doesn't work well without these, whatever their files say.
const PARTS: [&str; 9] = ["xfsettingsd.desktop", "xfce4-power-manager.desktop", "xfce4-notifyd.desktop", "xfce4-screensaver.desktop", "xautoresize.desktop",
    "xcape-super-key-bind.desktop", "fix-old-genmon-config.desktop", "kali-sync-skel.desktop", "xettings-wifi-menu.desktop"];

// ---------------------------------------------------------------- system ---
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Auto {
    pub id: String,
    pub name: String,
    pub about: String,
    pub icon: String,
    pub on: bool,
    /// Part of the desktop rather than an app the person knows
    pub part: bool,
    /// Only in the person's own folder, so it can be removed
    pub own: bool,
}

fn system_folder() -> PathBuf {
    glib::system_config_dirs().into_iter().map(|d| d.join("autostart")).find(|d| d.is_dir()).unwrap_or_else(|| "/etc/xdg/autostart".into())
}

fn open(path: &Path) -> Option<glib::KeyFile> {
    let k = glib::KeyFile::new();
    k.load_from_file(path, glib::KeyFileFlags::KEEP_COMMENTS | glib::KeyFileFlags::KEEP_TRANSLATIONS).ok()?;
    Some(k)
}

/// One entry, or nothing if it is not for XFCE.
pub fn read_entry(id: &str, k: &glib::KeyFile, own: bool) -> Option<Auto> {
    let get = |n: &str| k.string(ENTRY, n).map(|s| s.to_string()).unwrap_or_default();
    let local = |n: &str| k.locale_string(ENTRY, n, None).map(|s| s.to_string()).unwrap_or_default();
    let yes = |n: &str| k.boolean(ENTRY, n).unwrap_or(false);
    let lists = |n: &str| get(n).split(';').any(|d| d == "XFCE");
    let (only, exec, needs) = (get("OnlyShowIn"), get("Exec"), get("TryExec"));
    let missing = !needs.is_empty() && if needs.starts_with('/') { !Path::new(&needs).exists() } else { !sys::has(&needs) };
    if exec.is_empty() || (!only.is_empty() && !lists("OnlyShowIn")) || lists("NotShowIn") || missing { return None }
    let (name, about, icon) = (local("Name"), local("Comment"), get("Icon"));
    Some(Auto { id: id.into(), name: if name.is_empty() { id.trim_end_matches(".desktop").into() } else { name }, about: if about.is_empty() { exec } else { about }, icon,
                on: !yes("Hidden"), part: yes("NoDisplay") || PARTS.contains(&id), own })
}

/// A file in the person's folder replaces the system's file of the same name.
pub fn entries(system: &Path, mine: &Path) -> Vec<Auto> {
    let mut files: BTreeMap<String, (PathBuf, bool)> = BTreeMap::new();
    for (dir, own) in [(system, false), (mine, true)] {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let id = f.file_name().to_string_lossy().into_owned();
            if !id.ends_with(".desktop") { continue }
            let only_mine = own && !files.contains_key(&id);
            files.insert(id, (f.path(), only_mine));
        }
    }
    let mut all: Vec<Auto> = files.iter().filter_map(|(id, (p, own))| {
        // "Hidden" alone is a valid way to switch one off, so take the rest from the system's file.
        read_entry(id, &open(p)?, *own).or_else(|| {
            let hidden = open(p)?.boolean(ENTRY, "Hidden").unwrap_or(false);
            read_entry(id, &open(&system.join(id))?, false).filter(|_| hidden && *p != system.join(id)).map(|a| Auto { on: false, ..a })
        })
    }).collect();
    all.sort_by_key(|a| a.name.to_lowercase());
    all
}

/// Files of the system stay as they are: a copy in the person's folder says "Hidden", and goes away when it isn't needed any more.
pub fn switch(system: &Path, mine: &Path, id: &str, on: bool) -> Res<()> {
    let (theirs, own) = (system.join(id), mine.join(id));
    let k = open(&own).or_else(|| open(&theirs)).ok_or("It isn't there any more")?;
    if on { let _ = k.remove_key(ENTRY, "Hidden"); } else { k.set_boolean(ENTRY, "Hidden", true) }
    let needless = |t: glib::KeyFile| t.to_data() == k.to_data() || (!k.has_key(ENTRY, "Exec").unwrap_or(false) && !t.boolean(ENTRY, "Hidden").unwrap_or(false));
    if on && own.exists() && open(&theirs).is_some_and(needless) {
        return std::fs::remove_file(&own).map_err(|e| e.to_string());
    }
    sys::write_file(&own, &k.to_data())
}

/// A new entry that starts a command at login.
fn add(mine: &Path, name: &str, command: &str, icon: &str) -> Res<()> {
    let k = glib::KeyFile::new();
    for (n, v) in [("Type", "Application"), ("Name", name), ("Exec", command), ("Icon", icon)] {
        if !v.is_empty() { k.set_string(ENTRY, n, v) }
    }
    let base: String = name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let id = (1..).map(|n| if n == 1 { format!("{base}.desktop") } else { format!("{base}-{n}.desktop") })
        .find(|id| !mine.join(id).exists() && !system_folder().join(id).exists()).unwrap_or_default();
    sys::write_file(&mine.join(id), &k.to_data())
}

/// "Startup finished in 5.0s (firmware) + … = 18.548s" to "18.5"
pub fn start_time(text: &str) -> Option<String> {
    let t = text.lines().next()?.rsplit_once("= ")?.1.trim();
    let secs: f64 = t.split_whitespace().map(|p| match p.strip_suffix("ms") {
        Some(n) => n.parse::<f64>().map(|n| n / 1000.0),
        None => match p.strip_suffix("min") { Some(n) => n.parse::<f64>().map(|n| n * 60.0), None => p.trim_end_matches('s').parse() },
    }).sum::<Result<f64, _>>().ok()?;
    Some(if secs >= 60.0 { format!("{} min {} s", secs as i64 / 60, secs as i64 % 60) } else { format!("{secs:.0} seconds") })
}

fn sessions() -> PathBuf {
    glib::user_cache_dir().join("sessions")
}

/// Only XFCE's own files: other programs keep theirs in the same folder.
fn saved_session() -> Vec<PathBuf> {
    std::fs::read_dir(sessions()).into_iter().flatten().flatten().map(|f| f.path())
        .filter(|p| p.is_file() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("xfce4-session-"))).collect()
}

// ------------------------------------------------------------------ page ---
pub struct State {
    all: Vec<Auto>,
    time: Option<String>,
    save: bool,
    ask: bool,
    lock: bool,
    saved: bool,
}

pub struct StartupPage {
    base: Base,
    time: gtk::Label,
    count: gtk::Label,
    apps: adw::PreferencesGroup,
    rows: Rows,
    parts: adw::ExpanderRow,
    part_rows: RefCell<Vec<adw::SwitchRow>>,
    all: RefCell<Option<Vec<Auto>>>,
    save: Toggle,
    ask: Toggle,
    lock: Toggle,
    forget: gtk::Button,
}

fn mine() -> PathBuf {
    sys::config("autostart")
}

impl Page for StartupPage {
    type State = State;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<State> + Send> {
        Box::new(|| {
            let is = |p: &str| xf_get("xfce4-session", p).as_deref() != Some("false");
            Ok(State { all: entries(&system_folder(), &mine()), time: start_time(&try_sh(&["systemd-analyze", "time"])),
                       save: is("/general/SaveOnExit"), ask: is("/general/PromptOnLogout"), lock: is("/shutdown/LockScreen"), saved: !saved_session().is_empty() })
        })
    }
    fn show(self: &Rc<Self>, s: State) {
        self.time.set_label(&s.time.map(|t| format!("Started in {t}")).unwrap_or_else(|| "Startup".into()));
        let n = s.all.iter().filter(|a| a.on && !a.part).count();
        self.count.set_label(&match n { 0 => "No apps start at login".into(), 1 => "1 app starts at login".into(), n => format!("{n} apps start at login") });
        self.save.set(s.save);
        self.ask.set(s.ask);
        self.lock.set(s.lock);
        self.forget.set_sensitive(s.saved);
        if self.all.borrow().as_ref() != Some(&s.all) {
            self.all.replace(Some(s.all));
            self.draw();
        }
    }
}

impl StartupPage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let (time, count) = (ui::label("", &["big-title"]), ui::label("", &["dim-label"]));
        let icon = ui::badge("system-run-symbolic", "startup", false);
        icon.set_pixel_size(ui::px(32.0));
        hero(&base.group("", ""), &[icon.upcast_ref(), words(&[&time, &count]).upcast_ref()], false, 18.0);
        let apps = base.group("Start at login", "");
        let new = gtk::Button::builder().child(&adw::ButtonContent::builder().icon_name("list-add-symbolic").label("Add app").build()).css_classes(["flat"]).build();
        apps.set_header_suffix(Some(&new));
        base.find("Startup apps", &apps);
        let g = base.group("", "");
        let parts = adw::ExpanderRow::builder().title("Parts of the system").subtitle("Better left on, unless you know what they do").build();
        parts.add_prefix(&ui::image("applications-system-symbolic"));
        g.add(&parts);
        let g = base.group("Session", "");
        let save = Toggle::new(&g, "Open my apps again after login", "Those that were open when you logged out, if they support it");
        let ask = Toggle::new(&g, "Ask before logging out", "");
        let lock = Toggle::new(&g, "Lock before sleeping", "When you choose Sleep from the menu");
        let (_, forget) = button_row(&g, "Forget the saved session", "Start with an empty desktop next time", "Forget");
        let g = base.group("Leave", "");
        let flow = ui::grid(2, 3);
        for (title, icon, cmd, question) in [
            ("Lock", "system-lock-screen-symbolic", &["xflock4"][..], ""), ("Sleep", "weather-clear-night-symbolic", &["xfce4-session-logout", "--suspend"], ""),
            ("Log out", "system-log-out-symbolic", &["xfce4-session-logout", "--logout"], "Log out now?"),
            ("Restart", "system-reboot-symbolic", &["xfce4-session-logout", "--reboot"], "Restart now?"),
            ("Shut down", "system-shutdown-symbolic", &["xfce4-session-logout", "--halt"], "Shut down now?")] {
            let card = ui::link_card(title, icon, title);
            let h = host.clone();
            card.connect_clicked(move |_| {
                if question.is_empty() { return h.launch(cmd) }
                let x = h.clone();
                confirm(&h.win, question, "Save your work first.", title, move || x.launch(cmd));
            });
            ui::put(&flow, &card);
            base.find(title, &card);
        }
        g.add(&flow);
        let me = Rc::new(StartupPage { base, time, count, apps, rows: Rows::default(), parts, part_rows: RefCell::default(), all: RefCell::default(), save, ask, lock, forget });
        for (t, prop) in [(&me.save, "/general/SaveOnExit"), (&me.ask, "/general/PromptOnLogout"), (&me.lock, "/shutdown/LockScreen")] {
            let p = me.clone();
            t.connect(move |on| p.act(move || xf_set("xfce4-session", prop, "bool", &on.to_string()), None));
        }
        let p = me.clone();
        me.forget.connect_clicked(move |_| {
            let q = p.clone();
            confirm(&p.base.host.win, "Forget the saved session?", "Your files and apps stay. Only the list of what was open goes to the trash.", "Forget",
                    move || q.act(|| saved_session().iter().try_for_each(|f| sys::trash(&f.to_string_lossy())), Some("Forgotten".into())));
        });
        let p = me.clone();
        new.connect_clicked(move |_| p.ask_new());
        me
    }

    fn draw(self: &Rc<Self>) {
        let all = self.all.borrow().clone().unwrap_or_default();
        let make = |a: &Auto| {
            let r = adw::SwitchRow::builder().use_markup(false).title(&a.name).subtitle(&a.about).active(a.on).build();
            r.set_subtitle_lines(1);
            let (p, id, was) = (self.clone(), a.id.clone(), a.on);
            r.connect_active_notify(move |r| {
                let (on, id, r) = (r.is_active(), id.clone(), r.clone());
                if on == p.is_on(&id).unwrap_or(was) { return }
                p.act_then(move || switch(&system_folder(), &mine(), &id, on), None, move |ok| if !ok { r.set_active(!on) });
            });
            r
        };
        let mut rows: Vec<gtk::Widget> = all.iter().filter(|a| !a.part).map(|a| {
            let r = make(a);
            let icon = if a.icon.starts_with('/') { gio::FileIcon::new(&gio::File::for_path(&a.icon)).upcast::<gio::Icon>() }
                else { gio::ThemedIcon::from_names(&[if a.icon.is_empty() { "application-x-executable" } else { &a.icon }, "application-x-executable"]).upcast() };
            r.add_prefix(&gtk::Image::builder().gicon(&icon).pixel_size(ui::px(28.0)).build());
            if a.own {
                let del = ui::flat_button("user-trash-symbolic", "Remove from this list");
                let (p, id) = (self.clone(), a.id.clone());
                del.connect_clicked(move |_| { let f = mine().join(&id); p.act(move || sys::trash(&f.to_string_lossy()), None) });
                r.add_suffix(&del);
            }
            r.upcast()
        }).collect();
        if rows.is_empty() { rows.push(note_row("No apps yet").upcast()) }
        self.rows.set(&self.apps, rows);
        self.part_rows.take().iter().for_each(|r| self.parts.remove(r));
        let new: Vec<adw::SwitchRow> = all.iter().filter(|a| a.part).map(make).collect();
        new.iter().for_each(|r| self.parts.add_row(r));
        self.part_rows.replace(new);
    }

    fn is_on(&self, id: &str) -> Option<bool> {
        self.all.borrow().as_ref()?.iter().find(|a| a.id == id).map(|a| a.on)
    }

    fn ask_new(self: &Rc<Self>) {
        let mut apps: Vec<(String, String, String, String)> = gio::AppInfo::all().iter().filter(|a| a.should_show()).filter_map(|a| {
            let icon = a.icon().and_then(|i| IconExt::to_string(&i)).map(|i| i.to_string()).unwrap_or_default();
            Some((a.name().to_string(), a.description().map(|d| d.to_string()).unwrap_or_default(), sys::plain_command(&a.commandline()?.to_string_lossy()), icon))
        }).collect();
        apps.sort_by_key(|a| a.0.to_lowercase());
        let mut items: Vec<(String, String)> = vec![("A command of your own".into(), "Type it yourself".into())];
        items.extend(apps.iter().map(|a| (a.0.clone(), a.1.clone())));
        let me = self.clone();
        pick(&self.base.host.win, "Start at login", "Search apps", &items, move |i| {
            if i > 0 {
                let a = apps[i - 1].clone();
                return me.act(move || add(&mine(), &a.0, &a.2, &a.3), None);
            }
            let p = me.clone();
            form(&me.base.host.win, "Your command", "", &[Ask::Text("Name", ""), Ask::Text("Command", "")], "Add",
                 |f| f.iter().any(|x| x.trim().is_empty()).then(|| "Fill in both".into()), move |f| p.act(move || add(&mine(), f[0].trim(), f[1].trim(), ""), None));
        });
    }
}
