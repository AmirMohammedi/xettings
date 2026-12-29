//! Appearance: light or dark, color, wallpapers, fonts and icons.
use crate::core::*;
use crate::sys::{xf_get, xf_set, Res};
use crate::theme::{self, Look};
use crate::ui;
use adw::prelude::*;
use gtk::{gdk, gdk_pixbuf::Pixbuf, gio, glib, pango};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const SIZES: std::ops::RangeInclusive<i32> = 8..=16;
const POINTER: [(i32, &str); 4] = [(24, "Small"), (36, "Medium"), (48, "Large"), (64, "Very large")];

pub struct State {
    look: Look,
    desk: String,
    lock: String,
    can_split: bool,
    fill: i32,
    pictures: Vec<String>,
    fonts: [(String, i32); 2],
    icons: Vec<String>,
    pointer: i32,
}

struct Font {
    button: gtk::FontDialogButton,
    size: Combo,
}

pub struct AppearancePage {
    base: Base,
    mode: ui::Choice,
    colors: Vec<(&'static str, gtk::ToggleButton)>,
    place: adw::ToggleGroup,
    flow: gtk::FlowBox,
    thumbs: RefCell<Vec<(String, gtk::ToggleButton)>>,
    shown: RefCell<(String, String)>,
    fill: Combo,
    fonts: [Font; 2],
    icons: Combo,
    sets: RefCell<Vec<String>>,
    pointer: Combo,
    quiet: Cell<bool>,
}

pub fn screens() -> Vec<String> {
    let Some(d) = gdk::Display::default() else { return vec![] };
    d.monitors().iter::<gdk::Monitor>().flatten().filter_map(|m| m.connector()).map(|c| c.to_string()).collect()
}

impl Page for AppearancePage {
    type State = State;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<State> + Send> {
        let screens = screens();
        Box::new(move || {
            let (desk, lock) = theme::pictures_now(&screens);
            let mut pictures = theme::pictures();
            for cur in [&lock, &desk] {
                if std::path::Path::new(cur).is_file() && !pictures.iter().any(|p| p == cur) {
                    pictures.insert(0, cur.clone());
                }
            }
            Ok(State { look: theme::saved(), desk, lock, can_split: theme::can_split(), fill: theme::fill_now(&screens), pictures,
                       fonts: [theme::font("/Gtk/FontName"), theme::font("/Gtk/MonospaceFontName")], icons: theme::icon_sets(),
                       pointer: xf_get("xsettings", "/Gtk/CursorThemeSize").and_then(|s| s.parse().ok()).unwrap_or(24) })
        })
    }
    fn show(self: &Rc<Self>, s: State) {
        self.quiet.set(true);
        self.mode.select(&s.look.mode);
        for (n, b) in &self.colors {
            b.set_active(*n == s.look.accent);
        }
        for (f, (family, size)) in self.fonts.iter().zip(&s.fonts) {
            f.button.set_font_desc(&pango::FontDescription::from_string(family));
            f.size.set(Some((size - SIZES.start()).clamp(0, SIZES.end() - SIZES.start()) as usize));
        }
        self.quiet.set(false);
        self.fill.set(theme::FILL.iter().position(|f| f.0 == s.fill));
        self.icons.fill(s.icons.clone(), s.icons.iter().position(|i| *i == s.look.icons));
        self.sets.replace(s.icons);
        self.pointer.set((0..POINTER.len()).min_by_key(|i| (POINTER[*i].0 - s.pointer).abs()));
        if self.thumbs.borrow().iter().map(|t| &t.0).ne(s.pictures.iter()) {
            self.fill_flow(&s.pictures);
        }
        self.place.set_visible(s.can_split);
        if !s.can_split {
            self.place.set_active_name(Some("both"));
        }
        self.shown.replace((s.desk, s.lock));
        self.mark();
    }
}

impl AppearancePage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let g = base.group("Mode", "");
        let mode = ui::Choice::new(&[("light", "weather-clear-symbolic", "Light", "Bright windows and menus"),
                                     ("dark", "weather-clear-night-symbolic", "Dark", "Easier on the eyes at night"),
                                     ("auto", "alarm-symbolic", "Automatic", "Light from 7:00 to 19:00")]);
        g.add(&mode.root);
        base.find("Light or dark mode", &mode.root);

        let g = base.group("Color", "For buttons, switches and what is selected");
        let line = ui::grid(5, 9);
        line.add_css_class("card");
        line.add_css_class("swatches");
        let mut colors: Vec<(&'static str, gtk::ToggleButton)> = vec![];
        for (name, title, _, _) in theme::ACCENTS {
            let b = gtk::ToggleButton::builder().tooltip_text(title).halign(gtk::Align::Center).css_classes(["swatch", name]).icon_name("object-select-symbolic").build();
            b.update_property(&[gtk::accessible::Property::Label(title)]);
            b.set_group(colors.first().map(|c| &c.1));
            ui::put(&line, &b);
            colors.push((name, b));
        }
        g.add(&line);
        base.find("Color", &line);

        let g = base.group("Wallpaper", "");
        let place = adw::ToggleGroup::new();
        for (n, t) in [("both", "Both"), ("desk", "Desktop"), ("lock", "Lock screen")] {
            place.add(adw::Toggle::builder().name(n).label(t).build());
        }
        place.set_active_name(Some("both"));
        let add = gtk::Button::builder().child(&adw::ButtonContent::builder().icon_name("list-add-symbolic").label("Add picture").build()).build();
        let top = ui::hbox(12);
        top.append(&place);
        top.append(&gtk::Box::builder().hexpand(true).build());
        top.append(&add);
        top.set_margin_bottom(10);
        g.add(&top);
        let flow = ui::grid(2, 4);
        g.add(&flow);
        base.find("Wallpaper", &flow);
        base.find("Lock screen picture", &flow);
        let g = base.group("", "");
        let fill = Combo::new(&g, "Fit", "On the desktop", &theme::FILL.map(|f| f.1));
        let login = row("Login screen", "Show the lock screen picture there too. Asks for your password.");
        let set_login = ui::text_button("Use there");
        login.add_suffix(&set_login);
        login.set_visible(theme::has_login());
        g.add(&login);

        let g = base.group("Fonts", "");
        let sizes: Vec<String> = SIZES.map(|n| n.to_string()).collect();
        let sizes: Vec<&str> = sizes.iter().map(|s| s.as_str()).collect();
        let fonts = [("Windows and menus", "Font size"), ("Code and terminal text", "Code font size")].map(|(t, s)| {
            let d = gtk::FontDialog::builder().title(t).build();
            let button = gtk::FontDialogButton::builder().dialog(&d).level(gtk::FontLevel::Family).use_font(true).valign(gtk::Align::Center).build();
            let r = row(t, "");
            r.add_suffix(&button);
            g.add(&r);
            Font { button, size: Combo::new(&g, s, "", &sizes) }
        });

        let g = base.group("Icons and pointer", "");
        let icons = Combo::new(&g, "Icons", "", &[]);
        let pointer = Combo::new(&g, "Pointer size", "Open programs may need a restart", &POINTER.map(|p| p.1));
        let g = base.group("", "");
        let r = row("Size of everything", "Text and screen size are on the Display page");
        r.set_activatable(true);
        r.add_suffix(&ui::image("go-next-symbolic"));
        let h = host.clone();
        r.connect_activated(move |_| h.go("display"));
        g.add(&r);
        let r = row("Start over", "Dark, blue, JetBrains Mono and Papirus icons. Wallpapers stay.");
        let reset = ui::text_button("Reset");
        r.add_suffix(&reset);
        g.add(&r);

        let me = Rc::new(AppearancePage { base, mode, colors, place, flow, thumbs: RefCell::default(), shown: RefCell::default(), fill, fonts, icons,
                                          sets: RefCell::default(), pointer, quiet: Cell::new(false) });
        me.connect(&add, &set_login, &reset);
        me
    }

    fn connect(self: &Rc<Self>, add: &gtk::Button, login: &gtk::Button, reset: &gtk::Button) {
        let me = self.clone();
        self.mode.connect(move |m| { let m = m.to_string(); me.look(move |l| l.mode = m) });
        for (n, b) in &self.colors {
            let (me, n) = (self.clone(), *n);
            b.connect_toggled(move |b| if b.is_active() && !me.quiet.get() { me.look(move |l| l.accent = n.into()) });
        }
        let me = self.clone();
        self.icons.connect(move |i| if let Some(s) = me.sets.borrow().get(i).cloned() { me.look(move |l| l.icons = s) });
        let me = self.clone();
        self.place.connect_active_name_notify(move |_| me.mark());
        let me = self.clone();
        self.fill.connect(move |i| if let Some(f) = theme::FILL.get(i) { let s = screens(); me.act(move || theme::set_fill(&s, f.0), None) });
        let me = self.clone();
        self.pointer.connect(move |i| if let Some(p) = POINTER.get(i) { me.act(move || xf_set("xsettings", "/Gtk/CursorThemeSize", "int", &p.0.to_string()), None) });
        for (i, f) in self.fonts.iter().enumerate() {
            let me = self.clone();
            f.button.connect_font_desc_notify(move |_| if !me.quiet.get() { me.set_font(i) });
            let me = self.clone();
            f.size.connect(move |_| if !me.quiet.get() { me.set_font(i) });
        }
        let me = self.clone();
        add.connect_clicked(move |_| me.choose_file());
        let me = self.clone();
        login.connect_clicked(move |b| {
            let (p, b) = (me.shown.borrow().1.clone(), b.clone());
            b.set_sensitive(false);
            me.act_then(move || theme::set_login(&p), Some("The login screen has the new picture".into()), move |_| b.set_sensitive(true));
        });
        let me = self.clone();
        reset.connect_clicked(move |_| {
            let m = me.clone();
            confirm(&me.base.host.win, "Start over?", "Theme, mode, color, fonts and icons go back to how they were set up.", "Reset", move || {
                m.look_with(|l| *l = Look { mode: "dark".into(), accent: "blue".into(), icons: "Papirus".into() },
                            || { theme::set_font(true, "JetBrains Mono", 10)?; theme::set_font(false, "JetBrains Mono", 10) });
            });
        });
    }

    fn look(self: &Rc<Self>, change: impl FnOnce(&mut Look) + Send + 'static) {
        let me = self.clone();
        in_thread(theme::others, move |others| {
            if others.is_empty() {
                return me.look_with(change, || Ok(()));
            }
            let text = format!("You use {}. This change uses the theme of Settings instead, for windows and their borders. You can choose yours again in XFCE's own Appearance and Window Manager settings.", others.join(" and "));
            let d = adw::AlertDialog::new(Some("Replace your theme?"), Some(&text));
            d.add_responses(&[("no", "Keep mine"), ("yes", "Replace")]);
            d.set_response_appearance("yes", adw::ResponseAppearance::Destructive);
            let (p, change) = (me.clone(), Cell::new(Some(change)));
            d.connect_response(None, move |_, r| match change.take() {
                Some(c) if r == "yes" => p.look_with(c, || Ok(())),
                _ => p.refresh(), // the buttons show the old choice again
            });
            d.present(Some(&me.base.host.win));
        });
    }

    fn look_with(self: &Rc<Self>, change: impl FnOnce(&mut Look) + Send + 'static, more: impl FnOnce() -> Res<()> + Send + 'static) {
        self.act_then(move || {
            let mut l = theme::saved();
            change(&mut l);
            theme::apply(&l)?;
            more()
        }, None, |_| follow());
    }

    fn set_font(self: &Rc<Self>, i: usize) {
        let f = &self.fonts[i];
        let Some(family) = f.button.font_desc().and_then(|d| d.family()).map(|f| f.to_string()) else { return };
        let size = SIZES.start() + f.size.get() as i32;
        self.act(move || theme::set_font(i == 1, &family, size), None);
    }

    fn choose_file(self: &Rc<Self>) {
        let only = gtk::FileFilter::new();
        only.set_name(Some("Pictures"));
        only.add_mime_type("image/jpeg");
        only.add_mime_type("image/png");
        let d = gtk::FileDialog::builder().title("Choose a picture").default_filter(&only).build();
        let me = self.clone();
        d.open(Some(&self.base.host.win), gio::Cancellable::NONE, move |r| {
            if let Some(p) = r.ok().and_then(|f| f.path()) {
                me.set(move || theme::add_picture(&p));
            }
        });
    }

    /// Use a picture in the chosen place.
    fn set(self: &Rc<Self>, path: impl FnOnce() -> Res<String> + Send + 'static) {
        let (s, place) = (screens(), self.place.active_name().unwrap_or_default().to_string());
        self.act(move || theme::set_picture(&s, &path()?, place != "lock", place != "desk"), None);
    }

    /// Mark the picture in use for the chosen place.
    fn mark(&self) {
        let s = self.shown.borrow();
        let place = self.place.active_name().unwrap_or_default();
        self.quiet.set(true);
        for (p, b) in self.thumbs.borrow().iter() {
            b.set_active(match place.as_str() { "lock" => *p == s.1, "desk" => *p == s.0, _ => *p == s.0 && *p == s.1 });
        }
        self.quiet.set(false);
    }

    fn fill_flow(self: &Rc<Self>, all: &[String]) {
        self.flow.remove_all();
        let (w, h) = (ui::px(160.0), ui::px(90.0));
        let mut thumbs = vec![];
        for path in all {
            let pic = gtk::Picture::builder().width_request(w).height_request(h).can_shrink(true).content_fit(gtk::ContentFit::Cover).build();
            let name = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().replace("-16x9", "").replace(['-', '_'], " ")).unwrap_or_default();
            let b = gtk::ToggleButton::builder().child(&pic).tooltip_text(&name).css_classes(["thumb"]).overflow(gtk::Overflow::Hidden).build();
            b.update_property(&[gtk::accessible::Property::Label(&name)]);
            let (me, p) = (self.clone(), path.clone());
            b.connect_clicked(move |_| {
                let p = p.clone();
                me.set(move || Ok(p));
            });
            ui::put(&self.flow, &b);
            let p = path.clone();
            in_thread(move || small(&p, w), move |t| if let Some((bytes, w, h, alpha, stride)) = t {
                let f = if alpha { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
                pic.set_paintable(Some(&gdk::MemoryTexture::new(w, h, f, &bytes, stride)));
            });
            thumbs.push((path.clone(), b));
        }
        self.thumbs.replace(thumbs);
    }
}

fn small(path: &str, width: i32) -> Option<(glib::Bytes, i32, i32, bool, usize)> {
    let p = Pixbuf::from_file_at_scale(path, width, -1, true).ok()?;
    Some((p.read_pixel_bytes(), p.width(), p.height(), p.has_alpha(), p.rowstride() as usize))
}

/// Follow the theme, whoever changes it.
#[allow(deprecated)]
pub fn watch() {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else { return };
    bus.signal_subscribe(None, Some("org.xfce.Xfconf"), Some("PropertyChanged"), Some("/org/xfce/Xfconf"), Some("xsettings"), gio::DBusSignalFlags::NONE, |_, _, _, _, _, v| {
        if v.child_value(1).str() == Some("/Net/ThemeName") {
            // The name says it all; asking for more would make this window the last to change.
            if let Some((dark, accent)) = v.child_value(2).as_variant().and_then(|n| n.get::<String>()).map(|n| theme::read_name(&n)) { ui::set_look(dark, accent) }
        }
    });
}

/// Give this program's own windows the look of the desktop.
pub fn follow() {
    in_thread(|| (theme::theme_is_dark(), theme::saved().accent), |(dark, accent)| ui::set_look(dark, &accent));
}
