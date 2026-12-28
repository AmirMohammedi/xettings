//! Look and custom widgets: style, tiles, gauges, charts, screen map.
use gtk::{cairo, gdk, pango, prelude::*};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;

pub type Rgb = (f64, f64, f64);
pub const BLUE: Rgb = (0.2, 0.549, 0.929);
pub const ORANGE: Rgb = (0.906, 0.4, 0.141);
const WARN: Rgb = (0.98, 0.698, 0.098);
const BAD: Rgb = (0.878, 0.31, 0.31);

const CSS: &str = "
.badge { border-radius: 10px; padding: 8px; color: white; background: #5e6573; }
.badge.small { border-radius: 8px; padding: 6px; }
.badge.wifi { background: #2f7de1; }      .badge.bluetooth { background: #4b5bdc; }
.badge.hotspot { background: #1d8f68; }   .badge.display { background: #8a4fc4; }
.badge.sound { background: #c9542a; }     .badge.power { background: #3f8f3a; }
.badge.home { background: #5e6573; }      .badge.system { background: #5e6573; }
.badge.appearance { background: #a8479b; }
.badge.apps { background: #b8467f; }      .badge.storage { background: #1f8a99; }
.badge.keyboard { background: #6a5acd; }  .badge.mouse { background: #2b7f9e; }
.badge.region { background: #a86a14; }    .badge.users { background: #3d6fb4; }
.badge.startup { background: #b3473f; }
.badge.off { background: alpha(currentColor, .14); color: alpha(currentColor, .75); }

.side-row { border-radius: 10px; margin: 1px 0; padding: 0 4px; }
.news { padding: 10px 12px; border-radius: 14px; font-weight: normal; background: alpha(@accent_bg_color, .20); }
.news:hover { background: alpha(@accent_bg_color, .32); }
.news-title { font-weight: 700; }
.news-page { padding: 6px 24px 18px 24px; }
.news-bar { padding: 12px 18px; }
.side-status { font-size: .82em; opacity: .6; }
.big-title { font-size: 1.55em; font-weight: 800; }
.page-top { padding-top: 6px; padding-bottom: 6px; }
.page-top label.title { font-size: 1.15em; font-weight: 700; }
flowboxchild { padding: 0; }
scale > value { margin-left: 8px; }
.hero { padding: 20px; border-radius: 16px; }

.tile { border-radius: 14px; padding: 0; }
.tile > button { background: none; box-shadow: none; border-radius: 14px; }
.tile > button.main { padding: 14px 4px 14px 14px; }
.tile > button.more { padding: 0 10px; min-width: 16px; opacity: .55; }
.tile > button.more:hover { opacity: 1; }
.tile .name { font-weight: 700; }
.tile .info { font-size: .86em; opacity: .65; }
.tile.on { background: alpha(var(--accent-bg-color), .20); box-shadow: inset 0 0 0 1px alpha(var(--accent-bg-color), .55); }

.stat { border-radius: 14px; padding: 14px 16px; }
button.stat { font-weight: normal; }
.stat .value { font-size: 1.45em; font-weight: 800; }
.stat .label, .stat .note { font-size: .86em; opacity: .65; }
levelbar.plain trough, levelbar.tight trough, levelbar.plain block, levelbar.tight block { min-height: 6px; border-radius: 3px; }
.row-size { margin-right: 8px; }
levelbar.plain block.filled { background: var(--accent-bg-color); }
levelbar.tight block.filled { background: #fab219; }

.choice { border-radius: 14px; padding: 14px 8px; background: alpha(currentColor, .07); font-weight: normal; }
.choice .name { font-weight: 700; }
.choice .info { font-size: .82em; opacity: .65; }
.choice:checked { background: alpha(var(--accent-bg-color), .20); box-shadow: inset 0 0 0 2px var(--accent-bg-color); }

.swatches { padding: 14px 10px; border-radius: 14px; }
.swatch { min-width: 34px; min-height: 34px; padding: 0; border-radius: 99px; color: transparent; }
.swatch:checked { color: white; box-shadow: 0 0 0 3px @window_bg_color, 0 0 0 5px @window_fg_color; }
.thumb { padding: 0; border-radius: 12px; background: alpha(currentColor, .07); }
.thumb:hover { opacity: .88; }
.thumb:checked { box-shadow: 0 0 0 3px var(--accent-bg-color); }
.link-card { border-radius: 12px; padding: 12px 14px; font-weight: normal; }
.legend-value { font-weight: 700; }
scale.warmth trough { background: linear-gradient(to right, #fff3e2, #ffc27a, #ff9140); }
scale.warmth highlight { background: none; }
@keyframes found { from { background: alpha(var(--accent-bg-color), .55); } to { background: transparent; } }
.found { animation: found 1.8s ease-out; }

window.leave { background: alpha(black, .62); color: white; }
window.leave.solid { background: #16181d; }
.leave-card { padding: 34px 40px 26px 40px; border-radius: 28px; background: alpha(#23262e, .94); box-shadow: 0 24px 70px alpha(black, .45), inset 0 0 0 1px alpha(white, .08); }
.leave-name { font-size: 1.5em; font-weight: 800; }
.leave-button { padding: 16px 6px 12px 6px; border-radius: 20px; font-weight: normal; color: white; }
.leave-button:hover, .leave-button:focus-visible { background: alpha(white, .10); }
.leave-button .leave-icon { padding: 19px; border-radius: 99px; transition: transform 160ms ease-out; }
.leave-button:hover .leave-icon, .leave-button:focus-visible .leave-icon { transform: scale(1.09); }
.leave-title { font-weight: 700; }
.leave-key { font-size: .78em; opacity: .5; }
.leave-wait { font-size: .78em; color: #fab219; }
.leave-small { padding: 20px 22px; }

window.menu.again { background-color: mix(@window_bg_color, @window_fg_color, .008); }
window.menu { border-radius: 14px; box-shadow: inset 0 0 0 1px alpha(currentColor, .15); }
.menu-head { padding: 14px 16px 6px 18px; }
.menu-foot { padding: 6px 10px 10px 10px; }
.menu preferencespage clamp > box { margin: 8px 12px; border-spacing: 14px; }
";

thread_local! {
    static ACCENT: (gtk::CssProvider, Cell<Rgb>) = (gtk::CssProvider::new(), Cell::new(BLUE));
}

pub fn accent() -> Rgb {
    ACCENT.with(|a| a.1.get())
}

pub fn dark() -> bool {
    adw::StyleManager::default().is_dark()
}

/// Light or dark, and the color, of all windows of this program.
pub fn set_look(dark: bool, accent: &str) {
    adw::StyleManager::default().set_color_scheme(if dark { adw::ColorScheme::ForceDark } else { adw::ColorScheme::ForceLight });
    let hex = crate::theme::shade(accent, dark);
    ACCENT.with(|a| {
        a.0.load_from_string(&format!(":root {{ --accent-bg-color: {hex}; --accent-fg-color: white; }}"));
        if let Ok(c) = gdk::RGBA::parse(hex) { a.1.set((c.red() as f64, c.green() as f64, c.blue() as f64)) }
    });
}

pub fn load_css() {
    let p = gtk::CssProvider::new();
    let swatches: String = crate::theme::ACCENTS.iter().map(|a| format!(".swatch.{} {{ background: {}; }}\n", a.0, a.3)).collect();
    p.load_from_string(&(CSS.to_string() + &swatches));
    if let Some(d) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        ACCENT.with(|a| gtk::style_context_add_provider_for_display(&d, &a.0, gtk::STYLE_PROVIDER_PRIORITY_USER));
    }
}

/// A hand over everything that can be clicked. GTK's styles can't do this, so each window looks what is below the pointer.
pub fn hand(win: &impl IsA<gtk::Widget>) {
    let motion = gtk::EventControllerMotion::new();
    motion.set_propagation_phase(gtk::PropagationPhase::Capture);
    motion.connect_motion(|m, x, y| {
        let Some(win) = m.widget() else { return };
        let on = win.pick(x, y, gtk::PickFlags::DEFAULT).is_some_and(|w| clickable(w, &win));
        let name = if on { Some("pointer") } else { None };
        if win.cursor().and_then(|c| c.name()).as_deref() != name { win.set_cursor_from_name(name) }
    });
    win.add_controller(motion);
}

/// The list of a dropdown is a window of its own, and all of it can be clicked.
pub fn hand_in_list(w: &gtk::Widget) {
    let mut next = w.first_child();
    while let Some(c) = next {
        if c.is::<gtk::Popover>() { c.set_cursor_from_name(Some("pointer")) } else { hand_in_list(&c) }
        next = c.next_sibling();
    }
}

fn clickable(w: gtk::Widget, top: &gtk::Widget) -> bool {
    let mut next = Some(w);
    while let Some(w) = next.filter(|w| w != top) {
        if w.is::<gtk::Button>() || w.is::<gtk::Switch>() || w.is::<gtk::CheckButton>() || w.is::<gtk::DropDown>() || w.css_name() == "toggle"
            || w.downcast_ref::<gtk::ListBoxRow>().is_some_and(|r| r.is_activatable()) {
            return w.is_sensitive();
        }
        next = w.parent();
    }
    false
}

/// The widget's own font, resized. Its size can be in pixels or in points.
fn font(w: &impl IsA<gtk::Widget>, scale: f64, bold: bool) -> pango::FontDescription {
    let mut f = w.pango_context().font_description().unwrap_or_default();
    let n = f.size() as f64 * scale;
    if f.is_size_absolute() { f.set_absolute_size(n) } else { f.set_size(n.round() as i32) }
    if bold {
        f.set_weight(pango::Weight::Bold);
    }
    f
}

/// Sizes grow with the text: 1.5 times on a screen set to 150%.
pub fn px(n: f64) -> i32 {
    let dpi = gtk::Settings::default().map(|s| s.gtk_xft_dpi()).unwrap_or(0);
    let k = if dpi > 0 { (dpi as f64 / 1024.0 / 96.0).max(1.0) } else { 1.0 };
    (n * k).round() as i32
}

fn pf(n: f64) -> f64 {
    px(n) as f64
}

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).css_classes(classes.to_vec()).ellipsize(pango::EllipsizeMode::End).build()
}

pub fn image(icon: &str) -> gtk::Image {
    gtk::Image::from_icon_name(icon)
}

pub fn vbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}

pub fn hbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}

pub fn flat_button(icon: &str, tip: &str) -> gtk::Button {
    gtk::Button::builder().icon_name(icon).tooltip_text(tip).valign(gtk::Align::Center).css_classes(["flat"]).build()
}

pub fn text_button(text: &str) -> gtk::Button {
    gtk::Button::builder().label(text).valign(gtk::Align::Center).build()
}

pub fn badge(icon: &str, kind: &str, small: bool) -> gtk::Image {
    let img = gtk::Image::builder().icon_name(icon).valign(gtk::Align::Center).halign(gtk::Align::Center).css_classes(["badge", kind]).build();
    if small {
        img.add_css_class("small");
    }
    img
}

pub fn set_badge(img: &gtk::Image, kind: &str, on: bool) {
    img.remove_css_class(if on { "off" } else { kind });
    img.add_css_class(if on { kind } else { "off" });
}

pub fn grid(least: u32, most: u32) -> gtk::FlowBox {
    gtk::FlowBox::builder().homogeneous(true).selection_mode(gtk::SelectionMode::None).column_spacing(px(8.0) as u32)
        .row_spacing(px(8.0) as u32).min_children_per_line(least).max_children_per_line(most).build()
}

pub fn put(flow: &gtk::FlowBox, w: &impl IsA<gtk::Widget>) {
    flow.append(&gtk::FlowBoxChild::builder().child(w).focusable(false).build());
}

/// Quick toggle: press the tile to switch, the arrow to open its page.
pub struct Tile {
    pub root: gtk::Box,
    title: String,
    kind: String,
    icon: gtk::Image,
    info: gtk::Label,
    main: gtk::Button,
    more: gtk::Button,
    on: Rc<Cell<bool>>,
}

impl Tile {
    pub fn new(title: &str, icon: &str, kind: &str) -> Self {
        let root = gtk::Box::builder().css_classes(["card", "tile"]).build();
        let (icon, info) = (badge(icon, "off", false), label("", &["info"]));
        info.set_width_chars(8);
        let words = vbox(2);
        words.set_valign(gtk::Align::Center);
        words.append(&label(title, &["name"]));
        words.append(&info);
        let inner = hbox(12);
        inner.append(&icon);
        inner.append(&words);
        let main = gtk::Button::builder().child(&inner).hexpand(true).css_classes(["main"]).build();
        let more = gtk::Button::builder().icon_name("go-next-symbolic").css_classes(["more"]).tooltip_text(format!("Open {title}")).build();
        root.append(&main);
        root.append(&more);
        Tile { root, title: title.into(), kind: kind.into(), icon, info, main, more, on: Rc::default() }
    }
    pub fn connect(&self, toggled: impl Fn(bool) + 'static, opened: impl Fn() + 'static) {
        let on = self.on.clone();
        self.main.connect_clicked(move |_| toggled(!on.get()));
        self.more.connect_clicked(move |_| opened());
    }
    pub fn update(&self, on: bool, info: &str, enabled: bool) {
        self.on.set(on);
        if on { self.root.add_css_class("on") } else { self.root.remove_css_class("on") }
        set_badge(&self.icon, &self.kind, on);
        self.info.set_label(info);
        self.info.set_tooltip_text(Some(info));
        self.main.set_sensitive(enabled);
        self.main.update_property(&[gtk::accessible::Property::Label(&format!("{}, {info}", self.title))]);
    }
}

/// A number with a name, a bar and a note.
pub struct Stat {
    pub root: gtk::Button,
    value: gtk::Label,
    note: gtk::Label,
    pub bar: gtk::LevelBar,
}

impl Stat {
    pub fn new(name: &str, icon: &str) -> Self {
        let head = hbox(8);
        let img = image(icon);
        img.set_opacity(0.65);
        head.append(&img);
        head.append(&label(name, &["label"]));
        let (value, note) = (label("", &["value"]), label("", &["note"]));
        note.set_width_chars(10);
        let bar = gtk::LevelBar::builder().min_value(0.0).max_value(100.0).css_classes(["plain"]).margin_top(4).margin_bottom(2).build();
        for n in ["low", "high", "full"] {
            bar.remove_offset_value(Some(n));
        }
        let b = vbox(4);
        b.append(&head);
        b.append(&value);
        b.append(&bar);
        b.append(&note);
        let root = gtk::Button::builder().child(&b).css_classes(["card", "stat"]).build();
        Stat { root, value, note, bar }
    }
    /// Only shows a number: nothing happens on a click.
    pub fn plain(self) -> Self {
        self.root.set_can_target(false);
        self.root.set_focusable(false);
        self
    }
    pub fn update(&self, value: &str, note: &str, percent: f64, tight: bool) {
        self.value.set_label(value);
        self.note.set_label(note);
        self.note.set_tooltip_text(Some(note));
        self.bar.set_value(percent.clamp(0.0, 100.0));
        self.bar.set_css_classes(&[if tight { "tight" } else { "plain" }]);
    }
}

/// Large cards, one of which is chosen.
pub struct Choice {
    pub root: gtk::Box,
    quiet: Rc<Cell<bool>>,
    buttons: Vec<(String, gtk::ToggleButton)>,
}

impl Choice {
    pub fn new(items: &[(&str, &str, &str, &str)]) -> Self {
        let root = hbox(px(8.0));
        root.set_homogeneous(true);
        let mut buttons: Vec<(String, gtk::ToggleButton)> = vec![];
        for (key, icon, name, info) in items {
            let b = vbox(4);
            b.append(&gtk::Image::builder().icon_name(*icon).pixel_size(px(22.0)).margin_bottom(4).build());
            let n = label(name, &["name"]);
            n.set_xalign(0.5);
            b.append(&n);
            if !info.is_empty() { b.append(&gtk::Label::builder().label(*info).css_classes(["info"]).wrap(true).justify(gtk::Justification::Center).build()) }
            let t = gtk::ToggleButton::builder().child(&b).css_classes(["choice"]).build();
            t.set_group(buttons.first().map(|x| &x.1));
            root.append(&t);
            buttons.push((key.to_string(), t));
        }
        Choice { root, quiet: Rc::default(), buttons }
    }
    pub fn connect(&self, chosen: impl Fn(&str) + 'static) {
        let chosen = Rc::new(chosen);
        for (k, b) in &self.buttons {
            let (k, quiet, chosen) = (k.clone(), self.quiet.clone(), chosen.clone());
            b.connect_toggled(move |b| if b.is_active() && !quiet.get() { chosen(&k) });
        }
    }
    pub fn select(&self, key: &str) {
        self.quiet.set(true);
        for (k, b) in &self.buttons {
            b.set_active(k == key);
        }
        self.quiet.set(false);
    }
}

pub fn link_card(title: &str, icon: &str, tip: &str) -> gtk::Button {
    let b = hbox(12);
    let img = image(icon);
    img.set_opacity(0.8);
    b.append(&img);
    let l = label(title, &[]);
    l.set_hexpand(true);
    b.append(&l);
    gtk::Button::builder().child(&b).css_classes(["card", "link-card"]).tooltip_text(tip).build()
}

fn ink(cr: &cairo::Context, c: &gdk::RGBA, a: f64) {
    cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, a);
}

fn paint(cr: &cairo::Context, c: Rgb, a: f64) {
    cr.set_source_rgba(c.0, c.1, c.2, a);
}

fn text(w: &gtk::DrawingArea, s: &str, scale: f64, bold: bool) -> (pango::Layout, f64, f64) {
    let t = w.create_pango_layout(Some(s));
    t.set_font_description(Some(&font(w, scale, bold)));
    let (a, b) = t.pixel_size();
    (t, a as f64, b as f64)
}

/// A gauge from 0 to 100 with its value in the middle.
pub struct Ring {
    pub area: gtk::DrawingArea,
    data: Rc<Cell<(i32, Rgb)>>,
}

impl Ring {
    pub fn new(size: f64) -> Self {
        let area = gtk::DrawingArea::builder().content_width(px(size)).content_height(px(size)).valign(gtk::Align::Center).build();
        let data = Rc::new(Cell::new((0, BLUE)));
        let d = data.clone();
        area.set_draw_func(move |a, cr, w, h| {
            let ((percent, color), (w, h), line) = (d.get(), (w as f64, h as f64), pf(8.0));
            let (r, fg) = (w.min(h) / 2.0 - line / 2.0 - 1.0, a.color());
            cr.set_line_width(line);
            cr.set_line_cap(cairo::LineCap::Round);
            ink(cr, &fg, 0.12);
            cr.arc(w / 2.0, h / 2.0, r, 0.0, 2.0 * PI);
            let _ = cr.stroke();
            if percent > 0 {
                paint(cr, color, 1.0);
                cr.arc(w / 2.0, h / 2.0, r, -PI / 2.0, -PI / 2.0 + 2.0 * PI * percent.min(100) as f64 / 100.0);
                let _ = cr.stroke();
            }
            let (t, tw, th) = text(a, &format!("{percent}%"), 1.25, true);
            cr.move_to((w - tw) / 2.0, (h - th) / 2.0);
            ink(cr, &fg, 1.0);
            pangocairo::functions::show_layout(cr, &t);
        });
        Ring { area, data }
    }
    pub fn update(&self, percent: i32) {
        let c = if percent <= 10 { BAD } else if percent <= 20 { WARN } else { accent() };
        if self.data.replace((percent, c)) != (percent, c) {
            self.area.update_property(&[gtk::accessible::Property::Label(&format!("{percent}%"))]);
            self.area.queue_draw();
        }
    }
}

type Pt = (f64, f64);

pub struct Series {
    pub name: &'static str,
    pub color: Rgb,
    /// Each inner list is an unbroken stretch.
    pub runs: Vec<Vec<Pt>>,
}

type Tip = Box<dyn Fn(&[(&'static str, Pt)]) -> String>;

pub struct ChartData {
    pub series: Vec<Series>,
    pub x0: f64,
    pub x1: f64,
    pub top: f64,
    pub xticks: Vec<(f64, String)>,
    pub yticks: Vec<(f64, String)>,
    pub tip: Tip,
}

/// Lines over time on one axis, with a crosshair and values under the pointer.
pub struct LineChart {
    pub area: gtk::DrawingArea,
    data: Rc<RefCell<Option<ChartData>>>,
}

impl LineChart {
    pub fn new(height: f64) -> Self {
        let area = gtk::DrawingArea::builder().content_height(px(height)).hexpand(true).build();
        let data: Rc<RefCell<Option<ChartData>>> = Rc::default();
        let mouse: Rc<Cell<Option<f64>>> = Rc::default();
        let (d, m) = (data.clone(), mouse.clone());
        area.set_draw_func(move |a, cr, w, h| if let Some(d) = &*d.borrow() { draw_chart(a, cr, w as f64, h as f64, d, m.get()) });
        let motion = gtk::EventControllerMotion::new();
        let (m, a) = (mouse.clone(), area.downgrade());
        motion.connect_motion(move |_, x, _| {
            m.set(Some(x));
            if let Some(a) = a.upgrade() { a.queue_draw() }
        });
        let a = area.downgrade();
        motion.connect_leave(move |_| {
            mouse.set(None);
            if let Some(a) = a.upgrade() { a.queue_draw() }
        });
        area.add_controller(motion);
        LineChart { area, data }
    }
    pub fn update(&self, d: ChartData) {
        *self.data.borrow_mut() = Some(d);
        self.area.queue_draw();
    }
}

fn draw_chart(a: &gtk::DrawingArea, cr: &cairo::Context, w: f64, h: f64, d: &ChartData, mouse: Option<f64>) {
    let fg = a.color();
    let labels: Vec<_> = d.yticks.iter().map(|(v, s)| (*v, text(a, s, 0.8, false))).collect();
    let left = labels.iter().map(|l| l.1 .1).fold(0.0, f64::max) + pf(8.0);
    let th = text(a, "0", 0.8, false).2;
    let (top, bottom, right) = (th / 2.0 + 2.0, h - th - pf(6.0), w - pf(6.0));
    let span = (d.x1 - d.x0).max(1e-6);
    let x_at = |x: f64| left + (x - d.x0) / span * (right - left);
    let y_at = |y: f64| bottom - (y / d.top).min(1.0) * (bottom - top);
    cr.set_line_width(1.0);
    for (v, (t, lw, lh)) in &labels {
        ink(cr, &fg, 0.10);
        cr.move_to(left, y_at(*v).round() + 0.5);
        cr.line_to(right, y_at(*v).round() + 0.5);
        let _ = cr.stroke();
        ink(cr, &fg, 0.6);
        cr.move_to(left - pf(8.0) - lw, y_at(*v) - lh / 2.0);
        pangocairo::functions::show_layout(cr, t);
    }
    let mut end = f64::MIN;
    for (v, s) in &d.xticks {
        let (t, lw, lh) = text(a, s, 0.8, false);
        if *v > d.x0 && x_at(*v) - lw / 2.0 < left {
            continue; // no room for it at the edge
        }
        let x = (x_at(*v) - lw / 2.0).max(left).min(right - lw);
        if x > end + pf(8.0) {
            ink(cr, &fg, 0.6);
            cr.move_to(x, h - lh);
            pangocairo::functions::show_layout(cr, &t);
            end = x + lw;
        }
    }
    for s in &d.series {
        for run in &s.runs {
            let pts: Vec<Pt> = run.iter().map(|p| (x_at(p.0), y_at(p.1))).collect();
            if pts.len() < 2 {
                if let Some(p) = pts.first() {
                    paint(cr, s.color, 1.0);
                    cr.arc(p.0, p.1, pf(2.0), 0.0, 2.0 * PI);
                    let _ = cr.fill();
                }
                continue;
            }
            cr.move_to(pts[0].0, bottom);
            pts.iter().for_each(|p| cr.line_to(p.0, p.1));
            cr.line_to(pts[pts.len() - 1].0, bottom);
            paint(cr, s.color, 0.12);
            let _ = cr.fill();
            paint(cr, s.color, 1.0);
            cr.set_line_width(pf(2.0));
            cr.set_line_join(cairo::LineJoin::Round);
            cr.move_to(pts[0].0, pts[0].1);
            pts[1..].iter().for_each(|p| cr.line_to(p.0, p.1));
            let _ = cr.stroke();
        }
    }
    let Some(mouse) = mouse.filter(|m| left <= *m && *m <= right) else { return };
    let at = d.x0 + (mouse - left) / (right - left) * span;
    let mut near = vec![];
    for s in &d.series {
        for run in &s.runs {
            if run.first().is_some_and(|p| p.0 <= at) && run.last().is_some_and(|p| at <= p.0) {
                let p = run.iter().min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs())).unwrap();
                near.push((s.name, s.color, *p));
            }
        }
    }
    let Some(first) = near.first() else { return };
    let x = x_at(first.2 .0);
    ink(cr, &fg, 0.35);
    cr.set_line_width(1.0);
    cr.move_to(x.round() + 0.5, top);
    cr.line_to(x.round() + 0.5, bottom);
    let _ = cr.stroke();
    for (_, c, p) in &near {
        for (color, r) in [(if dark() { (0.2, 0.204, 0.235) } else { (1.0, 1.0, 1.0) }, 6.0), (*c, 4.0)] {
            paint(cr, color, 1.0);
            cr.arc(x_at(p.0), y_at(p.1), pf(r), 0.0, 2.0 * PI);
            let _ = cr.fill();
        }
    }
    let tip = (d.tip)(&near.iter().map(|n| (n.0, n.2)).collect::<Vec<_>>());
    let ((t, tw, th), pad) = (text(a, &tip, 0.85, false), pf(8.0));
    let bx = if x + pf(10.0) + tw + 2.0 * pad < right { x + pf(10.0) } else { (x - pf(10.0) - tw - 2.0 * pad).max(0.0) };
    rounded(cr, bx, top, tw + 2.0 * pad, th + 2.0 * pad, pf(8.0));
    paint(cr, (0.07, 0.075, 0.09), 0.95);
    let _ = cr.fill();
    cr.move_to(bx + pad, top + pad);
    paint(cr, (1.0, 1.0, 1.0), 1.0);
    pangocairo::functions::show_layout(cr, &t);
}

fn mix(a: Rgb, b: Rgb, k: f64) -> Rgb {
    (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
}

fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    for (cx, cy, q) in [(x + w - r, y + r, -1.0), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 1.0), (x + r, y + r, 2.0)] {
        cr.arc(cx, cy, r, q * PI / 2.0, (q + 1.0) * PI / 2.0);
    }
    cr.close_path();
}

/// A coloured line, the name, and a value label to keep up to date.
pub fn legend(name: &str, color: Rgb) -> (gtk::Box, gtk::Label) {
    let mark = gtk::DrawingArea::builder().content_width(px(14.0)).content_height(px(3.0)).valign(gtk::Align::Center).build();
    mark.set_draw_func(move |_, cr, w, h| {
        rounded(cr, 0.0, 0.0, w as f64, h as f64, h as f64 / 2.0);
        paint(cr, color, 1.0);
        let _ = cr.fill();
    });
    let (b, value) = (hbox(8), label("", &["legend-value"]));
    b.append(&mark);
    b.append(&label(name, &["dim-label"]));
    b.append(&value);
    (b, value)
}

#[derive(Clone, PartialEq)]
pub struct MapScreen {
    pub title: String,
    pub sub: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub main: bool,
}

#[derive(Default)]
struct MapData {
    screens: Vec<MapScreen>,
    drag: Pt,
    held: Option<usize>,
}

pub type Rect = (f64, f64, f64, f64);

impl MapData {
    fn boxes(&self, w: f64, h: f64) -> Vec<Rect> {
        let s = &self.screens;
        let (x0, y0) = (s.iter().map(|s| s.x).min().unwrap_or(0), s.iter().map(|s| s.y).min().unwrap_or(0));
        let tw = (s.iter().map(|s| s.x + s.w).max().unwrap_or(1) - x0) as f64;
        let th = (s.iter().map(|s| s.y + s.h).max().unwrap_or(1) - y0) as f64;
        let k = ((w - pf(24.0)) / tw).min((h - pf(24.0)) / th);
        let (ox, oy) = ((w - tw * k) / 2.0, (h - th * k) / 2.0);
        s.iter().enumerate().map(|(i, s)| {
            let d = if self.held == Some(i) { self.drag } else { (0.0, 0.0) };
            (ox + (s.x - x0) as f64 * k + d.0, oy + (s.y - y0) as f64 * k + d.1, s.w as f64 * k, s.h as f64 * k)
        }).collect()
    }
}

/// The screens, to scale. With two of them, drag one to the other side.
pub struct ScreenMap {
    pub area: gtk::DrawingArea,
    data: Rc<RefCell<MapData>>,
}

impl ScreenMap {
    pub fn new(moved: impl Fn(&'static str) + 'static) -> Self {
        let area = gtk::DrawingArea::builder().content_height(px(190.0)).hexpand(true).build();
        let data: Rc<RefCell<MapData>> = Rc::default();
        let d = data.clone();
        area.set_draw_func(move |a, cr, w, h| draw_map(a, cr, w as f64, h as f64, &d.borrow()));
        let g = gtk::GestureDrag::new();
        let (d, a) = (data.clone(), area.downgrade());
        g.connect_drag_begin(move |_, x, y| {
            let (mut d, Some(a)) = (d.borrow_mut(), a.upgrade()) else { return };
            let same = |a: &MapScreen, b: &MapScreen| (a.x, a.y, a.w, a.h) == (b.x, b.y, b.w, b.h);
            if d.screens.len() != 2 || same(&d.screens[0], &d.screens[1]) {
                return;
            }
            let hit = d.boxes(a.width() as f64, a.height() as f64).iter().position(|b| b.0 <= x && x <= b.0 + b.2 && b.1 <= y && y <= b.1 + b.3);
            (d.held, d.drag) = (hit, (0.0, 0.0));
        });
        let (d, a) = (data.clone(), area.downgrade());
        g.connect_drag_update(move |_, dx, dy| if d.borrow().held.is_some() {
            d.borrow_mut().drag = (dx, dy);
            if let Some(a) = a.upgrade() { a.queue_draw() }
        });
        let (d, a) = (data.clone(), area.downgrade());
        g.connect_drag_end(move |_, dx, dy| {
            let Some(a) = a.upgrade() else { return };
            let side = {
                let mut d = d.borrow_mut();
                if d.held.is_none() {
                    return;
                }
                let b = d.boxes(a.width() as f64, a.height() as f64);
                (d.held, d.drag) = (None, (0.0, 0.0));
                let main = d.screens.iter().position(|s| s.main).unwrap_or(0);
                (dx.abs() + dy.abs() > pf(20.0) && b.len() == 2).then(|| side_from(b[main], b[1 - main]))
            };
            a.queue_draw();
            if let Some(s) = side { moved(s) }
        });
        area.add_controller(g);
        ScreenMap { area, data }
    }
    pub fn update(&self, screens: Vec<MapScreen>) {
        let mut d = self.data.borrow_mut();
        if d.held.is_none() && d.screens != screens {
            self.area.set_cursor_from_name(if screens.len() == 2 { Some("grab") } else { None });
            d.screens = screens;
            self.area.queue_draw();
        }
    }
}

fn draw_map(a: &gtk::DrawingArea, cr: &cairo::Context, w: f64, h: f64, d: &MapData) {
    let fg = a.color();
    let boxes = d.boxes(w, h);
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by_key(|i| d.held == Some(*i));
    for i in order {
        let ((x, y, bw, bh), s) = (boxes[i], &d.screens[i]);
        rounded(cr, x + 2.0, y + 2.0, bw - 4.0, bh - 4.0, pf(8.0));
        paint(cr, if s.main { mix(accent(), (0.0, 0.0, 0.0), 0.45) } else if dark() { (0.24, 0.25, 0.29) } else { (0.42, 0.44, 0.48) }, 1.0);
        let _ = cr.fill_preserve();
        if s.main { paint(cr, accent(), 1.0) } else { ink(cr, &fg, 0.3) }
        cr.set_line_width(pf(1.5));
        let _ = cr.stroke();
        let mut lines = vec![(s.title.as_str(), 1.0, true), (s.sub.as_str(), 0.8, false)];
        if s.main {
            lines.push(("Main screen", 0.8, false));
        }
        let out: Vec<_> = lines.into_iter().map(|(s, scale, bold)| {
            let t = text(a, s, scale, bold).0;
            t.set_width((bw - pf(12.0)).round().max(1.0) as i32 * pango::SCALE);
            t.set_ellipsize(pango::EllipsizeMode::End);
            t.set_alignment(pango::Alignment::Center);
            let lh = t.pixel_size().1 as f64;
            (t, lh, bold)
        }).collect();
        let mut ty = y + (bh - out.iter().map(|o| o.1).sum::<f64>()) / 2.0;
        for (t, lh, bold) in out {
            cr.move_to(x + pf(6.0), ty);
            paint(cr, (1.0, 1.0, 1.0), if bold { 1.0 } else { 0.75 });
            pangocairo::functions::show_layout(cr, &t);
            ty += lh;
        }
    }
}

/// Which side of the main screen the other one was dropped on.
pub fn side_from(main: Rect, other: Rect) -> &'static str {
    let dx = (other.0 + other.2 / 2.0 - main.0 - main.2 / 2.0) / (main.2 + other.2);
    let dy = (other.1 + other.3 / 2.0 - main.1 - main.3 / 2.0) / (main.3 + other.3);
    if dx.abs() >= dy.abs() {
        if dx > 0.0 { "right" } else { "left" }
    } else if dy > 0.0 {
        "below"
    } else {
        "above"
    }
}
