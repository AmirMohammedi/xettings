//! Keyboard: languages, the keys that switch between them, typing, and shortcuts.
use crate::core::*;
use crate::sys::{self, sh, try_sh, xf_all, xf_get, xf_set, Res};
use crate::ui;
use adw::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;

const LAYOUT: &str = "keyboard-layout";
const KEYS: &str = "xfce4-keyboard-shortcuts";
/// X11 has room for four.
const MOST: usize = 4;
pub const SWITCH: [(&str, &str); 9] = [("grp:win_space_toggle", "Win + Space"), ("grp:alt_shift_toggle", "Alt + Shift"), ("grp:ctrl_shift_toggle", "Ctrl + Shift"),
    ("grp:caps_toggle", "Caps Lock"), ("grp:toggle", "Right Alt"), ("grp:rctrl_toggle", "Right Ctrl"), ("grp:menu_toggle", "Menu key"),
    ("grp:shifts_toggle", "Both Shift keys"), ("grp:ctrls_toggle", "Both Ctrl keys")];
const DELAY: [(i64, &str); 4] = [(250, "Short"), (400, "Medium"), (600, "Long"), (1000, "Very long")];
const RATE: [(i64, &str); 4] = [(12, "Slow"), (25, "Medium"), (40, "Fast"), (60, "Very fast")];

// ---------------------------------------------------------------- system ---
/// A layout and its variant, such as "fr" and "azerty".
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Layout {
    pub code: String,
    pub variant: String,
}

/// The list that comes with X11: layouts, then variants as "azerty  fr: French (AZERTY)".
pub fn parse_catalog(text: &str) -> Vec<(Layout, String)> {
    let (mut part, mut all) = ("", vec![]);
    for l in text.lines() {
        if let Some(p) = l.strip_prefix("! ") {
            part = p.trim();
            continue;
        }
        let Some((id, about)) = l.trim().split_once(char::is_whitespace) else { continue };
        let about = about.trim();
        match part {
            "layout" if id != "custom" => all.push((Layout { code: id.into(), variant: String::new() }, about.to_string())),
            "variant" => if let Some((code, name)) = about.split_once(": ") {
                all.push((Layout { code: code.into(), variant: id.into() }, name.to_string()));
            },
            _ => {}
        }
    }
    all.sort_by_key(|x| x.1.to_lowercase());
    all
}

fn catalog() -> &'static [(Layout, String)] {
    static ALL: OnceLock<Vec<(Layout, String)>> = OnceLock::new();
    ALL.get_or_init(|| parse_catalog(&["evdev", "base"].iter().map(|n| sys::read(format!("/usr/share/X11/xkb/rules/{n}.lst"))).find(|t| !t.is_empty()).unwrap_or_default()))
}

fn layout_name(l: &Layout) -> String {
    catalog().iter().find(|c| c.0 == *l).map(|c| c.1.clone()).unwrap_or_else(|| format!("{} {}", l.code, l.variant).trim().to_string())
}

/// "us,fr" and ",azerty" belong together by position.
pub fn pair(codes: &str, variants: &str) -> Vec<Layout> {
    let v: Vec<&str> = variants.split(',').collect();
    codes.split(',').enumerate().filter(|(_, c)| !c.trim().is_empty())
        .map(|(i, c)| Layout { code: c.trim().into(), variant: v.get(i).map(|v| v.trim()).unwrap_or("").into() }).collect()
}

fn unpair(all: &[Layout]) -> (String, String) {
    let join = |f: fn(&Layout) -> &str| all.iter().map(f).collect::<Vec<_>>().join(",");
    (join(|l| &l.code), join(|l| &l.variant))
}

/// The layouts and the switch keys: XFCE's own, or the system's when XFCE has none.
fn layouts() -> (Vec<Layout>, String) {
    let get = |p: &str| xf_get(LAYOUT, p).unwrap_or_default();
    let own = pair(&get("/Default/XkbLayout"), &get("/Default/XkbVariant"));
    if get("/Default/XkbDisable") == "false" && !own.is_empty() {
        return (own, get("/Default/XkbOptions/Group"));
    }
    let text = try_sh(&["setxkbmap", "-query"]);
    let find = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string()).unwrap_or_default();
    let keys = find("options:").split(',').find(|o| o.starts_with("grp:")).unwrap_or("").to_string();
    (pair(&find("layout:"), &find("variant:")), keys)
}

fn save_layouts(all: &[Layout], keys: &str) -> Res<()> {
    let (codes, variants) = unpair(all);
    let keys = if keys.is_empty() && all.len() > 1 { SWITCH[0].0 } else { keys };
    // XFCE applies each one as it comes, so the last must complete the picture.
    if !keys.is_empty() { xf_set(LAYOUT, "/Default/XkbOptions/Group", "string", keys)? }
    xf_set(LAYOUT, "/Default/XkbLayout", "string", &codes)?;
    xf_set(LAYOUT, "/Default/XkbVariant", "string", &variants)?;
    xf_set(LAYOUT, "/Default/XkbDisable", "bool", "false")
}

/// The numbers of a list like "[1,213,101]".
pub fn numbers(list: &str) -> Vec<i64> {
    list.trim_matches(['[', ']']).split(',').filter_map(|n| n.trim().parse().ok()).collect()
}

/// The language sign of XFCE's top bar: the panel's list it is in, and its number.
fn sign(all: &[(String, String)]) -> Option<(String, i64)> {
    all.iter().filter(|x| x.0.ends_with("/plugin-ids")).find_map(|(p, v)| {
        let n = numbers(v).into_iter().find(|n| all.iter().any(|x| x.0 == format!("/plugins/plugin-{n}") && x.1 == "xkb"))?;
        Some((p.clone(), n))
    })
}

/// Where the sign goes: next to the other small icons, else at the end. Gives the panel's list and its new content.
pub fn with_sign(all: &[(String, String)], new: i64) -> Option<(String, Vec<i64>)> {
    let kind = |n: i64| all.iter().find(|x| x.0 == format!("/plugins/plugin-{n}")).map(|x| x.1.as_str()).unwrap_or("");
    let lists: Vec<(String, Vec<i64>)> = all.iter().filter(|x| x.0.ends_with("/plugin-ids")).map(|(p, v)| (p.clone(), numbers(v))).collect();
    let (p, mut ids) = lists.iter().find(|l| l.1.iter().any(|n| kind(*n) == "systray")).or(lists.first()).cloned()?;
    let at = ids.iter().position(|n| kind(*n) == "systray").map(|i| i + 1).unwrap_or(ids.len());
    ids.insert(at, new);
    Some((p, ids))
}

fn has_sign() -> bool {
    std::fs::read_dir("/usr/lib").into_iter().flatten().flatten().any(|d| d.path().join("xfce4/panel/plugins/libxkb.so").exists())
        || std::path::Path::new("/usr/lib/xfce4/panel/plugins/libxkb.so").exists()
}

fn set_sign(on: bool) -> Res<()> {
    let all = xf_all("xfce4-panel");
    let (list, ids) = match (on, sign(&all)) {
        (true, None) => {
            let used: Vec<i64> = all.iter().filter_map(|x| x.0.strip_prefix("/plugins/plugin-")?.split('/').next()?.parse().ok()).collect();
            let n = used.iter().max().unwrap_or(&0) + 1;
            let x = with_sign(&all, n).ok_or("There is no top bar to put it in")?;
            let p = format!("/plugins/plugin-{n}");
            xf_set("xfce4-panel", &p, "string", "xkb")?;
            xf_set("xfce4-panel", &format!("{p}/display-type"), "uint", "1")?; // letters, no flag
            xf_set("xfce4-panel", &format!("{p}/display-name"), "uint", "0")?; // the layout's code: its language name is wrong for some, such as Arabic (Algeria)
            xf_set("xfce4-panel", &format!("{p}/display-scale"), "uint", "45")?; // about as high as the clock
            xf_set("xfce4-panel", &format!("{p}/group-policy"), "uint", "0")?; // one language for all windows
            x
        }
        (false, Some((p, n))) => {
            let ids = all.iter().find(|x| x.0 == p).map(|x| numbers(&x.1)).unwrap_or_default();
            sys::try_sh(&["xfconf-query", "-c", "xfce4-panel", "-p", &format!("/plugins/plugin-{n}"), "-r", "-R"]);
            (p, ids.into_iter().filter(|i| *i != n).collect())
        }
        _ => return Ok(()),
    };
    sys::xf_ints("xfce4-panel", &list, &ids)?;
    sh(&["xfce4-panel", "-r"]).map(|_| ())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shortcut {
    /// "commands" or "xfwm4", the window manager
    pub owner: &'static str,
    pub key: String,
    pub does: String,
}

pub fn parse_shortcuts(all: &[(String, String)]) -> Vec<Shortcut> {
    let inner = |v: &str| ["up_key", "down_key", "left_key", "right_key", "cancel_key"].contains(&v);
    let mut out: Vec<Shortcut> = all.iter().filter_map(|(p, v)| {
        let (owner, key) = if let Some(k) = p.strip_prefix("/commands/custom/") { ("commands", k) } else { ("xfwm4", p.strip_prefix("/xfwm4/custom/")?) };
        // These five only work while a window is being moved.
        (key != "override" && !key.contains('/') && !v.is_empty() && !inner(v)).then(|| Shortcut { owner, key: key.into(), does: v.clone() })
    }).collect();
    let mut seen: std::collections::HashSet<String> = out.iter().filter(|s| s.owner == "xfwm4").map(|s| s.does.clone()).collect();
    for (p, v) in all {
        let Some(key) = p.strip_prefix("/xfwm4/default/") else { continue };
        if key != "override" && !key.contains('/') && !v.is_empty() && !inner(v) && seen.insert(v.clone()) {
            out.push(Shortcut { owner: "xfwm4", key: String::new(), does: v.clone() });
        }
    }
    out
}

/// "move_window_left_workspace_key" in words.
pub fn window_action(name: &str) -> String {
    let t = name.trim_end_matches("_key").replace("prev_", "previous_").replace('_', " ");
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A name for well-known commands. The first that fits counts.
pub fn command_name(cmd: &str) -> Option<&'static str> {
    const NAMES: [(&str, &str); 32] = [("--leave", "Power menu"), ("--menu clipboard", "Clipboard history"), ("--volume up", "Volume up"), ("--volume down", "Volume down"),
        ("--volume mute", "Mute"), ("--volume mic", "Mute the microphone"), ("--media play", "Play or pause"), ("--media next", "Next track"),
        ("--media previous", "Previous track"), ("--media stop", "Stop playing"), ("--launch FileManager", "Files"), ("--launch TerminalEmulator", "Terminal"),
        ("--launch WebBrowser", "Web browser"), ("--launch MailReader", "Email"), ("screenshooter --window --clipboard", "Copy a picture of the window"),
        ("screenshooter --fullscreen --clipboard", "Copy a picture of the screen"), ("screenshooter --region --clipboard", "Copy a picture of an area"),
        ("screenshooter --window", "Picture of the window"), ("screenshooter --region", "Picture of an area"), ("screenshooter", "Take a screenshot"),
        ("xflock4", "Lock"), ("session-logout", "Log out menu"), ("popup-whiskermenu", "App menu"), ("popup-applicationsmenu", "App menu"), ("xfrun4", "Run a command"),
        ("appfinder", "Find an app"), ("taskmanager", "Task manager"), ("display-settings --minimal", "Switch screens"), ("xkill", "Force a window to close"),
        ("pkexec x-terminal-emulator", "Terminal as administrator"), ("find-cursor", "Find the pointer"), ("calc", "Calculator")];
    if program(cmd) == "resources" { return Some("Task manager") }
    NAMES.iter().find(|n| cmd.contains(n.0)).map(|n| n.1)
}

fn program(cmd: &str) -> &str {
    cmd.split_whitespace().next().and_then(|p| p.rsplit('/').next()).unwrap_or(cmd)
}

impl Shortcut {
    fn title(&self) -> String {
        if self.owner == "xfwm4" { window_action(&self.does) } else { command_name(&self.does).unwrap_or(program(&self.does)).to_string() }
    }
    fn path(&self) -> String {
        format!("/{}/custom/{}", self.owner, self.key)
    }
}

/// Give a shortcut another key, or make it when it had none. Whatever used the key before loses it.
fn set_key(s: &Shortcut, key: &str, before: Option<Shortcut>) -> Res<()> {
    if let Some(b) = before { drop_key(&b)? }
    xf_set(KEYS, &format!("/{}/custom/{key}", s.owner), "string", &s.does)?;
    if !s.key.is_empty() && s.key != key { drop_key(s)? }
    Ok(())
}

fn drop_key(s: &Shortcut) -> Res<()> {
    if s.key.is_empty() || s.key.contains('/') {
        return Ok(());
    }
    sh(&["xfconf-query", "-c", KEYS, "-p", &s.path(), "-r", "-R"]).map(|_| ())
}

/// The same key can be written in several ways: "<Primary>" is "<Control>", and the order doesn't matter.
fn same_key(a: &str, b: &str) -> bool {
    let p = |k: &str| gtk::accelerator_parse(k).map(|(k, m)| (k.to_lower(), m));
    p(a).is_some() && p(a) == p(b)
}

/// "AudioRaiseVolume" as "Raise Volume"
pub fn media_name(name: &str) -> String {
    let mut text = String::new();
    for c in name.trim_start_matches("Audio").chars() {
        if c.is_uppercase() && !text.is_empty() { text.push(' ') }
        text.push(c);
    }
    text
}

/// "<Primary><Alt>t" as "Ctrl + Alt + T", and "XF86AudioRaiseVolume" as "Raise Volume key".
fn key_text(key: &str) -> String {
    let Some((k, m)) = gtk::accelerator_parse(key) else { return key.to_string() };
    let name = k.name().unwrap_or_default();
    let Some(media) = name.strip_prefix("XF86") else { return gtk::accelerator_get_label(k, m).replace("Super", "Win").replace('+', " + ") };
    let mut text = if m.is_empty() { String::new() } else { gtk::accelerator_get_label(gdk::Key::a, m).trim_end_matches('A').replace("Super", "Win").replace('+', " + ") };
    text += &media_name(media);
    text + " key"
}

// ------------------------------------------------------------------ page ---
pub struct State {
    layouts: Vec<(Layout, String)>,
    keys: String,
    sign: bool,
    repeat: bool,
    delay: i64,
    rate: i64,
    numlock: bool,
    sticky: bool,
    shortcuts: Vec<Shortcut>,
}

pub struct KeyboardPage {
    base: Base,
    list: adw::PreferencesGroup,
    rows: Rows,
    now: RefCell<Vec<(Layout, String)>>,
    keys: Combo,
    keys_now: RefCell<String>,
    sign: Toggle,
    login: adw::ActionRow,
    repeat: Toggle,
    delay: Combo,
    rate: Combo,
    numlock: Toggle,
    sticky: Toggle,
    boxes: [(adw::ExpanderRow, RefCell<Vec<adw::ActionRow>>); 2],
    shortcuts: RefCell<Vec<Shortcut>>,
}

fn near(items: &[(i64, &str)], v: i64) -> usize {
    (0..items.len()).min_by_key(|i| (items[*i].0 - v).abs()).unwrap_or(0)
}

impl Page for KeyboardPage {
    type State = State;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<State> + Send> {
        Box::new(|| {
            let (all, keys) = layouts();
            let kb = xf_all("keyboards");
            let get = |p: &str| kb.iter().find(|x| x.0 == p).map(|x| x.1.as_str());
            let num = |p: &str, d: i64| get(p).and_then(|v| v.parse().ok()).unwrap_or(d);
            Ok(State { layouts: all.into_iter().map(|l| { let n = layout_name(&l); (l, n) }).collect(), keys, sign: sign(&xf_all("xfce4-panel")).is_some(),
                       repeat: get("/Default/KeyRepeat") != Some("false"), delay: num("/Default/KeyRepeat/Delay", 500), rate: num("/Default/KeyRepeat/Rate", 20),
                       numlock: get("/Default/Numlock") == Some("true"), sticky: xf_get("accessibility", "/StickyKeys").as_deref() == Some("true"),
                       shortcuts: parse_shortcuts(&xf_all(KEYS)) })
        })
    }

    fn show(self: &Rc<Self>, s: State) {
        if *self.now.borrow() != s.layouts {
            self.now.replace(s.layouts);
            self.draw_layouts();
        }
        let many = self.now.borrow().len() > 1;
        self.keys.row.set_sensitive(many);
        self.keys.row.set_subtitle(if many { "" } else { "Add a second language first" });
        let mut names: Vec<String> = SWITCH.iter().map(|x| x.1.to_string()).collect();
        let at = SWITCH.iter().position(|x| x.0 == s.keys).or_else(|| (!s.keys.is_empty()).then(|| {
            names.push(s.keys.trim_start_matches("grp:").replace('_', " "));
            SWITCH.len()
        }));
        self.keys.fill(names, at.or((!many).then_some(0)));
        self.keys_now.replace(s.keys);
        self.sign.set(s.sign);
        self.repeat.set(s.repeat);
        self.delay.set(Some(near(&DELAY, s.delay)));
        self.rate.set(Some(near(&RATE, s.rate)));
        self.delay.row.set_sensitive(s.repeat);
        self.rate.row.set_sensitive(s.repeat);
        self.numlock.set(s.numlock);
        self.sticky.set(s.sticky);
        if *self.shortcuts.borrow() != s.shortcuts {
            self.shortcuts.replace(s.shortcuts);
            self.draw_shortcuts();
        }
    }
}

impl KeyboardPage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let list = base.group("Languages", "The first one is used after login");
        let add = gtk::Button::builder().child(&adw::ButtonContent::builder().icon_name("list-add-symbolic").label("Add language").build()).css_classes(["flat"]).build();
        list.set_header_suffix(Some(&add));
        base.find("Add keyboard language", &list);
        base.find("Keyboard layout", &list);
        let g = base.group("", "");
        let keys = Combo::new(&g, "Switch language with", "", &SWITCH.map(|x| x.1));
        let sign = Toggle::new(&g, "Show the language in the top bar", "Click it to switch. The bar restarts for a moment.");
        sign.row.set_visible(has_sign());
        let (login, use_login) = button_row(&g, "Login screen", "Use these languages there too. Asks for your password.", "Use there");
        login.set_visible(sys::has("localectl"));

        let g = base.group("Typing", "");
        let repeat = Toggle::new(&g, "Repeat keys", "While a key is held down");
        let delay = Combo::new(&g, "Wait before repeating", "", &DELAY.map(|x| x.1));
        let rate = Combo::new(&g, "Repeat speed", "", &RATE.map(|x| x.1));
        let try_it = adw::EntryRow::builder().title("Try it here").build();
        g.add(&try_it);
        let numlock = Toggle::new(&g, "Num Lock on after login", "");
        let sticky = Toggle::new(&g, "Sticky keys", "Press Ctrl, Alt, Shift or Win first and the other key after it");

        let g = base.group("Shortcuts", "Click the keys to change them");
        let new = gtk::Button::builder().child(&adw::ButtonContent::builder().icon_name("list-add-symbolic").label("Add shortcut").build()).css_classes(["flat"]).build();
        g.set_header_suffix(Some(&new));
        let boxes = [("Apps and commands", "applications-system-symbolic"), ("Windows and workspaces", "focus-windows-symbolic")].map(|(t, i)| {
            let e = adw::ExpanderRow::builder().use_markup(false).title(t).build();
            e.add_prefix(&ui::image(i));
            g.add(&e);
            (e, RefCell::default())
        });
        base.find("Keyboard shortcuts", &boxes[0].0);
        let me = Rc::new(KeyboardPage { base, list, rows: Rows::default(), now: RefCell::default(), keys, keys_now: RefCell::default(), sign, login, repeat, delay, rate,
                                        numlock, sticky, boxes, shortcuts: RefCell::default() });
        me.connect(&add, &use_login, &new);
        me
    }

    fn connect(self: &Rc<Self>, add: &gtk::Button, login: &gtk::Button, new: &gtk::Button) {
        let p = self.clone();
        add.connect_clicked(move |_| p.add_layout());
        let p = self.clone();
        self.keys.connect(move |i| if let Some(k) = SWITCH.get(i) {
            let all = p.codes();
            p.act(move || save_layouts(&all, k.0), None);
        });
        let p = self.clone();
        self.sign.connect(move |on| p.act(move || set_sign(on), None));
        let p = self.clone();
        login.connect_clicked(move |b| {
            let ((codes, variants), keys, b) = (unpair(&p.codes()), p.keys_now.borrow().clone(), b.clone());
            b.set_sensitive(false);
            p.act_then(move || sys::ask_system(&["localectl", "set-x11-keymap", &codes, "pc105", &variants, &keys]),
                       Some("The login screen will have these languages after a restart".into()), move |_| b.set_sensitive(true));
        });
        let p = self.clone();
        self.repeat.connect(move |on| p.act(move || xf_set("keyboards", "/Default/KeyRepeat", "bool", &on.to_string()), None));
        let p = self.clone();
        self.delay.connect(move |i| p.act(move || xf_set("keyboards", "/Default/KeyRepeat/Delay", "int", &DELAY[i].0.to_string()), None));
        let p = self.clone();
        self.rate.connect(move |i| p.act(move || xf_set("keyboards", "/Default/KeyRepeat/Rate", "int", &RATE[i].0.to_string()), None));
        let p = self.clone();
        self.numlock.connect(move |on| p.act(move || xf_set("keyboards", "/Default/Numlock", "bool", &on.to_string()), None));
        let p = self.clone();
        self.sticky.connect(move |on| p.act(move || xf_set("accessibility", "/StickyKeys", "bool", &on.to_string()), None));
        let p = self.clone();
        new.connect_clicked(move |_| p.add_shortcut());
    }

    fn codes(&self) -> Vec<Layout> {
        self.now.borrow().iter().map(|x| x.0.clone()).collect()
    }

    fn save(self: &Rc<Self>, all: Vec<Layout>) {
        let keys = self.keys_now.borrow().clone();
        self.act(move || save_layouts(&all, &keys), None);
    }

    fn draw_layouts(self: &Rc<Self>) {
        let all = self.now.borrow().clone();
        let rows = all.iter().enumerate().map(|(i, (l, name))| {
            let r = row(name, &if l.variant.is_empty() { l.code.clone() } else { format!("{} · {}", l.code, l.variant) });
            r.add_prefix(&ui::badge("input-keyboard-symbolic", "keyboard", true));
            if i > 0 {
                let up = ui::flat_button("go-up-symbolic", "Move up");
                let p = self.clone();
                up.connect_clicked(move |_| { let mut c = p.codes(); c.swap(i, i - 1); p.save(c) });
                r.add_suffix(&up);
            }
            if all.len() > 1 {
                let del = ui::flat_button("user-trash-symbolic", "Remove");
                let p = self.clone();
                del.connect_clicked(move |_| { let mut c = p.codes(); c.remove(i); p.save(c) });
                r.add_suffix(&del);
            }
            r.upcast()
        }).collect();
        self.rows.set(&self.list, rows);
        self.login.set_sensitive(!all.is_empty());
    }

    fn add_layout(self: &Rc<Self>) {
        if self.now.borrow().len() >= MOST {
            return self.base.host.toast("Four languages is the most. Remove one first.");
        }
        let me = self.clone();
        in_thread(catalog, move |all| {
            let items: Vec<(String, String)> = all.iter().map(|(l, n)| (n.clone(), format!("{} {}", l.code, l.variant).trim().to_string())).collect();
            let p = me.clone();
            pick(&me.base.host.win, "Add language", "Search, such as Arabic or French", &items, move |i| {
                let mut c = p.codes();
                if c.contains(&all[i].0) {
                    return p.base.host.toast("You already have this one");
                }
                c.push(all[i].0.clone());
                p.save(c);
            });
        });
    }

    // --- shortcuts
    fn draw_shortcuts(self: &Rc<Self>) {
        for ((e, rows), owner) in self.boxes.iter().zip(["commands", "xfwm4"]) {
            rows.take().iter().for_each(|r| e.remove(r));
            let mut all: Vec<Shortcut> = self.shortcuts.borrow().iter().filter(|s| s.owner == owner).cloned().collect();
            all.sort_by_cached_key(|s| s.title().to_lowercase());
            let count = all.iter().filter(|s| !s.key.is_empty()).count();
            e.set_subtitle(&format!("{count} shortcut{}", if count == 1 { "" } else { "s" }));
            let new: Vec<adw::ActionRow> = all.into_iter().map(|s| self.shortcut_row(s)).collect();
            new.iter().for_each(|r| e.add_row(r));
            rows.replace(new);
        }
    }

    fn shortcut_row(self: &Rc<Self>, s: Shortcut) -> adw::ActionRow {
        let r = row(&s.title(), if s.owner == "commands" { &s.does } else { "" });
        r.set_subtitle_lines(1);
        let label = if s.key.is_empty() { "Not set".into() } else { key_text(&s.key) };
        let b = ui::text_button(&label);
        b.set_tooltip_text(Some(if s.key.is_empty() { "Set keys" } else { "Change the keys" }));
        let (p, x) = (self.clone(), s.clone());
        b.connect_clicked(move |_| p.ask_key(x.clone()));
        r.add_suffix(&b);
        if !s.key.is_empty() {
            let del = ui::flat_button("user-trash-symbolic", "Remove");
            let p = self.clone();
            del.connect_clicked(move |_| {
                let (q, x) = (p.clone(), s.clone());
                confirm(&p.base.host.win, "Remove this shortcut?", &format!("{} will no longer do anything ({}).", key_text(&s.key), s.title()), "Remove",
                        move || q.act(move || drop_key(&x), None));
            });
            r.add_suffix(&del);
        }
        r
    }

    fn add_shortcut(self: &Rc<Self>) {
        let mut apps: Vec<(String, String)> = gtk::gio::AppInfo::all().iter().filter(|a| a.should_show())
            .filter_map(|a| Some((a.name().to_string(), sys::plain_command(&a.commandline()?.to_string_lossy())))).collect();
        apps.sort_by_key(|a| a.0.to_lowercase());
        apps.insert(0, ("A command of your own".into(), "Type it yourself".into()));
        let me = self.clone();
        let list = apps.clone();
        pick(&self.base.host.win, "What should it open?", "Search apps", &apps, move |i| {
            let new = |does: &str| Shortcut { owner: "commands", key: String::new(), does: does.trim().into() };
            if i > 0 {
                return me.ask_key(new(&list[i].1));
            }
            let p = me.clone();
            form(&me.base.host.win, "Your command", "", &[Ask::Text("Command", "")], "Next",
                 |f| f[0].trim().is_empty().then(|| "Type a command first".into()), move |f| p.ask_key(new(&f[0])));
        });
    }

    /// Wait for the new keys. Meanwhile the desktop's own shortcuts are held back, so that they can be chosen too.
    fn ask_key(self: &Rc<Self>, s: Shortcut) {
        let page = adw::StatusPage::builder().icon_name("input-keyboard-symbolic").title("Press the new keys").description("Esc to cancel").build();
        let d = adw::Dialog::builder().title(s.title()).content_width(ui::px(400.0)).content_height(ui::px(300.0)).build();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&page));
        view.set_focusable(true);
        d.set_child(Some(&view));
        d.set_focus(Some(&view));
        let win = self.base.host.win.clone();
        let top = win.surface().and_downcast::<gdk::Toplevel>();
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (me, dialog, done) = (self.clone(), d.clone(), Cell::new(false));
        keys.connect_key_pressed(move |_, key, code, mods| {
            if done.get() { return glib::Propagation::Stop }
            match read_key(&win, key, code, mods) {
                Read::Wait => {}
                Read::Cancel => { done.set(true); dialog.close(); }
                Read::Wrong(t) => page.set_description(Some(t)),
                Read::Key(k) => {
                    done.set(true);
                    dialog.close();
                    me.use_key(s.clone(), k);
                }
            }
            glib::Propagation::Stop
        });
        d.add_controller(keys);
        if let Some(t) = &top { t.inhibit_system_shortcuts(None::<&gdk::ButtonEvent>) }
        d.connect_closed(move |_| if let Some(t) = &top { t.restore_system_shortcuts() });
        d.present(Some(&self.base.host.win));
    }

    fn use_key(self: &Rc<Self>, s: Shortcut, key: String) {
        let before = self.shortcuts.borrow().iter().find(|x| !x.key.is_empty() && same_key(&x.key, &key)).cloned();
        match before {
            Some(b) if !s.key.is_empty() && b.path() == s.path() => {}
            Some(b) => {
                let me = self.clone();
                confirm(&self.base.host.win, "These keys are taken", &format!("{} is used for “{}”. Use it for “{}” instead?", key_text(&key), b.title(), s.title()), "Replace",
                        move || me.act(move || set_key(&s, &key, Some(b)), None));
            }
            None => self.act(move || set_key(&s, &key, None), None),
        }
    }
}

enum Read {
    Wait,
    Cancel,
    Wrong(&'static str),
    Key(String),
}

fn read_key(win: &impl IsA<gtk::Widget>, key: gdk::Key, code: u32, mods: gdk::ModifierType) -> Read {
    use gdk::ModifierType as M;
    let mods = mods & (M::CONTROL_MASK | M::SHIFT_MASK | M::ALT_MASK | M::SUPER_MASK);
    if key == gdk::Key::Escape && mods.is_empty() {
        return Read::Cancel;
    }
    // The plain key of the first language: shortcuts must not depend on Shift or on the language in use.
    let plain = WidgetExt::display(win).map_keycode(code).and_then(|all| all.into_iter().find(|(k, _)| k.group() == 0 && k.level() == 0)).map(|x| x.1).unwrap_or(key);
    let name = plain.name().map(|n| n.to_string()).unwrap_or_default();
    if ["Control_", "Shift_", "Alt_", "Super_", "Meta_", "Hyper_", "ISO_", "Caps_Lock", "Num_Lock"].iter().any(|n| name.starts_with(n)) || name.is_empty() {
        return Read::Wait;
    }
    let special = name.starts_with("XF86") || ["Print", "Pause", "Menu", "Scroll_Lock"].contains(&name.as_str())
        || name.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
    if !special && (mods - M::SHIFT_MASK).is_empty() {
        return Read::Wrong("Hold Ctrl, Alt or Win with it, or you couldn't type this key any more");
    }
    Read::Key(gtk::accelerator_name(plain, mods).replace("<Control>", "<Primary>"))
}
