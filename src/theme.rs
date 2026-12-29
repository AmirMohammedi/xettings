//! Light and dark, colors, wallpapers and fonts of the whole desktop.
use crate::sys::*;
use gtk::glib;
use serde_json::json;
use std::path::{Path, PathBuf};

/// Name, title, and the shade for light and for dark windows.
pub const ACCENTS: [(&str, &str, &str, &str); 9] = [
    ("blue", "Blue", "#1a73e8", "#3281ea"), ("teal", "Teal", "#1a8294", "#2795a9"), ("green", "Green", "#2f8540", "#3f9a50"),
    ("yellow", "Yellow", "#a87200", "#b9820c"), ("orange", "Orange", "#d35200", "#e0601a"), ("red", "Red", "#d6293e", "#e4475a"),
    ("pink", "Pink", "#c74a87", "#d2659a"), ("purple", "Purple", "#8a3ca6", "#a45fc0"), ("slate", "Slate", "#5d7183", "#71879b")];
const THEMES: &str = "/usr/share/themes";
const DEFAULT_PICTURE: &str = "/usr/share/images/desktop-base/default";
/// The desktop uses the second slot, so that the lock screen, which always reads the first, can have its own picture.
const DESK: u8 = 1;
const LOCK: u8 = 0;

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// light, dark or auto
    pub mode: String,
    pub accent: String,
    pub icons: String,
}

impl Look {
    pub fn dark(&self, hour: i64) -> bool {
        match self.mode.as_str() { "light" => false, "auto" => !(7..19).contains(&hour), _ => true }
    }
}

fn hour() -> i64 {
    glib::DateTime::now_local().map(|d| d.hour() as i64).unwrap_or(12)
}

pub fn theme_is_dark() -> bool {
    xf_get("xsettings", "/Net/ThemeName").is_none_or(|t| t.contains("Dark") || t.contains("dark"))
}

pub fn saved() -> Look {
    let d = load_json(&config("appearance.json"));
    let icons = || if xf_get("xsettings", "/Net/IconThemeName").is_some_and(|i| i.starts_with("Flat-Remix")) { "Flat Remix" } else { "Papirus" };
    Look { mode: d["mode"].as_str().map(|s| s.into()).unwrap_or_else(|| if theme_is_dark() { "dark" } else { "light" }.into()),
           accent: d["accent"].as_str().filter(|a| ACCENTS.iter().any(|x| x.0 == *a)).unwrap_or("blue").into(),
           icons: d["icons"].as_str().map(|s| s.into()).unwrap_or_else(|| icons().into()) }
}

pub fn shade(accent: &str, dark: bool) -> &'static str {
    let a = ACCENTS.iter().find(|a| a.0 == accent).unwrap_or(&ACCENTS[0]);
    if dark { a.3 } else { a.2 }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Dark or not, and the color, from "Orchis-Light-Purple" or "Kali-Purple-Dark".
pub fn read_name(theme: &str) -> (bool, &'static str) {
    let low = theme.to_lowercase();
    (low.contains("dark"), low.split('-').find_map(|w| ACCENTS.iter().find(|a| a.0 == w)).map_or("blue", |a| a.0))
}

/// Is this one of the themes that this page picks itself?
pub fn ours(theme: &str) -> bool {
    let rest = theme.trim_end_matches("-xHiDPI").trim_end_matches("-hdpi");
    let Some(rest) = rest.strip_prefix("Orchis-").or_else(|| rest.strip_prefix("Kali-")) else { return false };
    let words: Vec<_> = rest.split('-').collect();
    let modes = words.iter().filter(|w| ["Light", "Dark"].contains(w)).count();
    modes == 1 && words.len() <= 2 && words.iter().all(|w| ["Light", "Dark"].contains(w) || ACCENTS.iter().any(|a| capital(a.0) == *w))
}

/// Themes the person chose somewhere else, for windows or for their borders. A new look would replace them.
pub fn others() -> Vec<String> {
    let mut all: Vec<String> = [("xsettings", "/Net/ThemeName"), ("xfwm4", "/general/theme")].iter().filter_map(|(c, p)| xf_get(c, p)).filter(|t| !t.is_empty() && !ours(t)).collect();
    all.dedup();
    all
}

/// The theme's own two blues, in every way it writes them, become the chosen color.
pub fn recolor(css: &str, accent: &str) -> String {
    let mut out = css.to_string();
    for (from, rgb, dark) in [("#3281EA", "50, 129, 234", true), ("#1A73E8", "26, 115, 232", false)] {
        let to = shade(accent, dark);
        let n = |i: usize| u8::from_str_radix(&to[i..i + 2], 16).unwrap_or(0);
        out = out.replace(from, to).replace(&from.to_lowercase(), to).replace(rgb, &format!("{}, {}, {}", n(1), n(3), n(5)));
    }
    out
}

/// Orchis only comes in blue, so other colors get a copy of their own in ~/.themes.
fn theme_for(accent: &str, dark: bool) -> Res<String> {
    let mode = if dark { "Dark" } else { "Light" };
    let base = Path::new(THEMES).join(format!("Orchis-{mode}"));
    if !base.is_dir() {
        let kali = if accent == "blue" { format!("Kali-{mode}") } else { format!("Kali-{}-{mode}", capital(accent)) };
        return if Path::new(THEMES).join(&kali).is_dir() { Ok(kali) } else { Err("The Orchis theme is not installed (orchis-gtk-theme)".into()) };
    }
    if accent == "blue" {
        return Ok(format!("Orchis-{mode}"));
    }
    let name = format!("Orchis-{mode}-{}", capital(accent));
    let dir = glib::home_dir().join(".themes").join(&name);
    let made = |p: PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    // Made again when the theme was updated.
    if made(dir.join("index.theme")).is_some_and(|t| made(base.join("gtk-3.0/gtk.css")).is_some_and(|b| b <= t)) {
        return Ok(name);
    }
    for part in ["gtk-3.0", "gtk-4.0"] {
        for f in ["gtk.css", "gtk-dark.css"] {
            if let Ok(css) = std::fs::read_to_string(base.join(part).join(f)) {
                write_file(&dir.join(part).join(f), &recolor(&css, accent))?;
            }
        }
        link(&base.join(part).join("assets"), &dir.join(part).join("assets"))?;
    }
    link(&base.join("xfwm4"), &dir.join("xfwm4"))?;
    write_file(&dir.join("index.theme"), &format!("[Desktop Entry]\nType=X-GNOME-Metatheme\nName={name}\nComment=Made by Settings from Orchis\n"))?;
    Ok(name)
}

fn link(to: &Path, at: &Path) -> Res<()> {
    if at.symlink_metadata().is_ok() || !to.exists() {
        return Ok(());
    }
    std::os::unix::fs::symlink(to, at).map_err(|e| format!("{}: {e}", at.display()))
}

pub const ICONS: [&str; 4] = ["Papirus", "Flat Remix", "Adwaita", "Windows 10"];

fn icon_theme(icons: &str, accent: &str, dark: bool) -> String {
    let mode = if dark { "Dark" } else { "Light" };
    match icons {
        "Flat Remix" => format!("Flat-Remix-{}-{mode}", capital(accent)),
        "Adwaita" => "Adwaita".into(),
        "Windows 10" => "Windows-10-Icons".into(),
        _ => format!("Papirus-{mode}"),
    }
}

fn icons_there(name: &str) -> bool {
    Path::new("/usr/share/icons").join(name).join("index.theme").is_file()
}

pub fn icon_sets() -> Vec<String> {
    ICONS.iter().filter(|i| icons_there(&icon_theme(i, "blue", true))).map(|i| i.to_string()).collect()
}

/// Change `key=` lines that are there already; the rest of the file stays as it is.
pub fn set_lines(text: &str, new: &[(&str, String)]) -> String {
    let lines: Vec<String> = text.lines().map(|l| match new.iter().find(|(k, _)| l.split_once('=').is_some_and(|x| x.0.trim() == *k)) {
        Some((k, v)) => format!("{k}={v}"),
        None => l.to_string(),
    }).collect();
    lines.join("\n") + "\n"
}

/// Programs made with Qt, such as KDE Connect and the terminal, have files of their own.
fn other_programs(look: &Look, dark: bool) {
    let mode = if dark { "Dark" } else { "Light" };
    let scheme = if look.accent == "blue" { format!("Kali-{mode}") } else { format!("Kali-{}-{mode}", capital(&look.accent)) };
    let (ui, mono) = (font("/Gtk/FontName"), font("/Gtk/MonospaceFontName"));
    for (v, end) in [(5, "-1,5,50,0,0,0,0,0"), (6, "-1,5,400,0,0,0,0,0,0,0,0,0,0,1")] {
        let name = format!("qt{v}ct/qt{v}ct.conf");
        let (mine, colors) = (config(&name), format!("/usr/share/qt{v}ct/colors/{scheme}.conf"));
        let old = std::fs::read_to_string(&mine).or_else(|_| std::fs::read_to_string(Path::new("/etc/xdg").join(&name)));
        let (Ok(old), true) = (old, Path::new(&colors).is_file()) else { continue };
        keep_copy(&mine);
        let f = |x: &(String, i32)| format!("\"{},{},{end}\"", x.0, x.1);
        let _ = write_file(&mine, &set_lines(&old, &[("color_scheme_path", colors), ("icon_theme", icon_theme(&look.icons, &look.accent, dark)),
                                                     ("general", f(&ui)), ("fixed", f(&mono))]));
    }
    let term = config("qterminal.org/qterminal.ini");
    if let Ok(old) = std::fs::read_to_string(&term) {
        // Only between Kali's own two, so that a scheme picked by hand stays.
        if old.contains("colorScheme=Kali-") {
            keep_copy(&term);
            let _ = write_file(&term, &set_lines(&old, &[("colorScheme", format!("Kali-{mode}"))]));
        }
    }
}

fn keep_copy(file: &Path) {
    let mut bak = file.as_os_str().to_owned();
    bak.push(".bak");
    if file.exists() && !Path::new(&bak).exists() {
        let _ = std::fs::copy(file, bak);
    }
}

/// Put a look on everything. Says whether it is dark now.
pub fn apply(look: &Look) -> Res<bool> {
    let dark = look.dark(hour());
    let name = theme_for(&look.accent, dark)?;
    write_file(&config("appearance.json"), &json!({"mode": look.mode, "accent": look.accent, "icons": look.icons}).to_string())?;
    let fade = if xf_get("xsettings", "/Net/ThemeName").as_ref() != Some(&name) { crate::fade::Fade::cover() } else { None };
    // The top bar takes longest, so it hears of it first.
    xf_set("xfce4-panel", "/panels/dark-mode", "bool", if dark { "true" } else { "false" })?;
    xf_set("xsettings", "/Net/ThemeName", "string", &name)?;
    xf_set("xfwm4", "/general/theme", "string", &name)?;
    let icons = icon_theme(&look.icons, &look.accent, dark);
    if icons_there(&icons) {
        xf_set("xsettings", "/Net/IconThemeName", "string", &icons)?;
    }
    // Browsers, VS Code and GNOME programs ask here.
    let iface = "org.gnome.desktop.interface";
    try_sh(&["gsettings", "set", iface, "color-scheme", if dark { "prefer-dark" } else { "prefer-light" }]);
    try_sh(&["gsettings", "set", iface, "accent-color", &look.accent]);
    other_programs(look, dark);
    if let Some(f) = fade { f.reveal() }
    Ok(dark)
}

/// With "Automatic": change over in the morning and in the evening.
pub fn tick() -> Option<(bool, String)> {
    let look = saved();
    // Never swap a theme from somewhere else behind the person's back.
    (look.mode == "auto" && look.dark(hour()) != theme_is_dark() && others().is_empty()).then(|| apply(&look).ok().map(|d| (d, look.accent)))?
}

// ------------------------------------------------------------------ fonts ---
/// Family and size from "JetBrains Mono 10".
pub fn parse_font(text: &str) -> (String, i32) {
    let d = gtk::pango::FontDescription::from_string(text);
    (d.family().map(|f| f.to_string()).filter(|f| !f.is_empty()).unwrap_or_else(|| "Sans".into()), (d.size() / gtk::pango::SCALE).max(6))
}

pub fn font(prop: &str) -> (String, i32) {
    parse_font(&xf_get("xsettings", prop).unwrap_or_else(|| "Sans 10".into()))
}

pub fn set_font(mono: bool, family: &str, size: i32) -> Res<()> {
    let plain = format!("{family} {size}");
    if mono {
        xf_set("xsettings", "/Gtk/MonospaceFontName", "string", &plain)?;
    } else {
        xf_set("xsettings", "/Gtk/FontName", "string", &plain)?;
        let bold = format!("{family} Bold {size}");
        xf_set("xfwm4", "/general/title_font", "string", &bold)?;
        // Clocks in the top bar that have a font of their own.
        for (key, _) in xf_all("xfce4-panel").iter().filter(|x| x.0.starts_with("/plugins/") && x.0.ends_with("/digital-time-font")) {
            xf_set("xfce4-panel", key, "string", &bold)?;
        }
    }
    let look = saved();
    other_programs(&look, look.dark(hour()));
    Ok(())
}

// -------------------------------------------------------------- wallpapers ---
fn slot(screen: &str, n: u8, key: &str) -> String {
    format!("/backdrop/screen0/monitor{screen}/workspace{n}/{key}")
}

fn real(p: &str) -> String {
    std::fs::canonicalize(p).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| p.into())
}

pub fn can_split() -> bool {
    xf_get("xfwm4", "/general/workspace_count").and_then(|s| s.parse::<u32>().ok()).unwrap_or(1) > 1
}

/// The pictures of the desktop and of the lock screen now.
pub fn pictures_now(screens: &[String]) -> (String, String) {
    let get = |n| screens.first().and_then(|s| xf_get("xfce4-desktop", &slot(s, n, "last-image"))).unwrap_or_else(|| DEFAULT_PICTURE.into());
    let lock = get(LOCK);
    (real(&if is_split() { get(DESK) } else { lock.clone() }), real(&lock))
}

fn is_split() -> bool {
    can_split() && xf_get("xfce4-desktop", "/backdrop/single-workspace-number").as_deref() == Some("1")
}

/// Give both places a picture of their own on every screen, starting with what is shown now.
fn split(screens: &[String]) -> Res<()> {
    if !can_split() {
        if xf_get("xfce4-desktop", "/backdrop/single-workspace-number").as_deref() == Some("1") {
            let _ = xf_set("xfce4-desktop", "/backdrop/single-workspace-number", "int", "0");
        }
        return Ok(());
    }
    let (desk, lock) = pictures_now(screens);
    for s in screens {
        for (n, p) in [(DESK, &desk), (LOCK, &lock)] {
            if xf_get("xfce4-desktop", &slot(s, n, "last-image")).is_none() {
                xf_set("xfce4-desktop", &slot(s, n, "last-image"), "string", p)?;
                xf_set("xfce4-desktop", &slot(s, n, "image-style"), "int", &xf_get("xfce4-desktop", &slot(screens.first().unwrap_or(s), n, "image-style")).unwrap_or_else(|| "5".into()))?;
            }
        }
    }
    if !is_split() {
        xf_set("xfce4-desktop", "/backdrop/single-workspace-mode", "bool", "true")?;
        xf_set("xfce4-desktop", "/backdrop/single-workspace-number", "int", "1")?;
    }
    Ok(())
}

/// A screen plugged in later gets the same pictures as the others.
pub fn new_screens(screens: &[String]) {
    if is_split() && !screens.is_empty() {
        let known = |s: &&String| xf_get("xfce4-desktop", &slot(s, DESK, "last-image")).is_some();
        let mut order: Vec<String> = screens.iter().filter(known).cloned().collect();
        if !order.is_empty() && order.len() < screens.len() {
            order.extend(screens.iter().filter(|s| !known(s)).cloned());
            let _ = split(&order);
        }
    }
}

pub fn set_picture(screens: &[String], path: &str, desk: bool, lock: bool) -> Res<()> {
    if !Path::new(path).is_file() {
        return Err("That picture is gone".into());
    }
    split(screens)?;
    if !can_split() {
        if desk || lock {
            for s in screens {
                xf_set("xfce4-desktop", &slot(s, LOCK, "last-image"), "string", path)?;
            }
        }
        return Ok(());
    }
    for s in screens {
        for (n, on) in [(DESK, desk), (LOCK, lock)] {
            if on { xf_set("xfce4-desktop", &slot(s, n, "last-image"), "string", path)? }
        }
    }
    Ok(())
}

/// How a picture fills the screen, with the numbers of XFCE's desktop.
pub const FILL: [(i32, &str); 5] = [(5, "Fill the screen"), (4, "Show all of it"), (3, "Stretch"), (1, "Center"), (2, "Tile")];

pub fn fill_now(screens: &[String]) -> i32 {
    screens.first().and_then(|s| xf_get("xfce4-desktop", &slot(s, if is_split() { DESK } else { LOCK }, "image-style"))).and_then(|s| s.parse().ok()).unwrap_or(5)
}

pub fn set_fill(screens: &[String], n: i32) -> Res<()> {
    split(screens)?;
    let slot_n = if can_split() { DESK } else { LOCK };
    screens.iter().try_for_each(|s| xf_set("xfce4-desktop", &slot(s, slot_n, "image-style"), "int", &n.to_string()))
}

fn mine() -> PathBuf {
    glib::user_data_dir().join("backgrounds")
}

/// All pictures to choose from, each once: the person's own first.
pub fn pictures() -> Vec<String> {
    let mut found: Vec<PathBuf> = vec![];
    let home = glib::home_dir();
    for d in [mine(), home.join("Pictures/Wallpapers"), "/usr/share/backgrounds".into()] {
        let mut here = vec![];
        list(&d, 2, &mut here);
        here.sort();
        found.extend(here);
    }
    let mut seen = std::collections::HashSet::new();
    // Kali has most of its pictures twice, as "name.jpg" and "name-16x9.jpg".
    found.into_iter().map(|p| real(&p.to_string_lossy())).filter(|p| {
        let stem = Path::new(p).file_stem().map(|s| s.to_string_lossy().replace("-16x9", "")).unwrap_or_default();
        let own = p.starts_with(&*home.to_string_lossy());
        seen.insert(if own { p.clone() } else { stem })
    }).take(60).collect()
}

fn list(dir: &Path, deep: u8, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if deep > 0 { list(&p, deep - 1, out) }
        } else if p.extension().is_some_and(|x| ["jpg", "jpeg", "png"].contains(&x.to_string_lossy().to_lowercase().as_str())) {
            out.push(p);
        }
    }
}

/// Keep a copy, so the wallpaper stays when the original is moved or deleted.
pub fn add_picture(from: &Path) -> Res<String> {
    let name = safe_name(&from.file_name().unwrap_or_default().to_string_lossy());
    std::fs::create_dir_all(mine()).map_err(|e| e.to_string())?;
    let to = free_path(&mine(), &name);
    std::fs::copy(from, &to).map_err(|e| format!("Couldn't read the picture: {e}"))?;
    Ok(to.to_string_lossy().into_owned())
}

const LOGIN: &str = r#"set -e
f=/etc/lightdm/lightdm-gtk-greeter.conf
[ -f "$f" ]
[ ! -L "$1" ] && [ -f "$1" ]
[ -e "$f.bak" ] || cp -a "$f" "$f.bak"
install -d -m 755 /usr/local/share/backgrounds
install -m 644 -- "$1" /usr/local/share/backgrounds/login-picture
line() { if grep -qE "^$1 *=" "$f"; then sed -i -E "s#^$1 *=.*#$1 = $2#" "$f"; else sed -i "/^\[greeter\]/a $1 = $2" "$f"; fi; }
line background /usr/local/share/backgrounds/login-picture
if [ -d "/usr/share/themes/Orchis-$2" ]; then line theme-name "Orchis-$2"; fi
if [ -d "/usr/share/icons/Papirus-$2" ]; then line icon-theme-name "Papirus-$2"; fi
"#;

pub fn has_login() -> bool {
    Path::new("/etc/lightdm/lightdm-gtk-greeter.conf").is_file()
}

/// The login screen belongs to the system, so this asks for the password.
pub fn set_login(path: &str) -> Res<()> {
    let meta = std::fs::symlink_metadata(path).map_err(|_| "Couldn't read the picture".to_string())?;
    if !meta.file_type().is_file() {
        return Err("The login picture must be a regular file".into());
    }
    as_admin(&["sh", "-c", LOGIN, "sh", path, if theme_is_dark() { "Dark" } else { "Light" }])
}
