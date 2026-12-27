//! Clipboard history (Win+V). Kept in memory only; pinned texts are saved.
use crate::core::*;
use crate::{sys, ui};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

const MOST: usize = 30;
const LONGEST: usize = 500_000;

#[derive(Clone)]
enum What {
    Text(String),
    Picture(gdk::Texture),
}

#[derive(Clone)]
struct Clip {
    what: What,
    pinned: bool,
}

pub struct ClipboardMenu {
    host: Rc<Host>,
    pub page: adw::PreferencesPage,
    pub head: gtk::Box,
    group: adw::PreferencesGroup,
    rows: Rows,
    clear: gtk::Button,
    info: gtk::Label,
    clips: RefCell<Vec<Clip>>,
    fresh: Cell<bool>,
    turn: Cell<u64>,
    close: RefCell<Option<Rc<dyn Fn()>>>,
}

/// One line for the list: blank space folded, not too long.
pub fn preview(text: &str) -> String {
    let mut out = String::new();
    for w in text.split_whitespace() {
        if out.chars().count() > 160 {
            break;
        }
        if !out.is_empty() { out.push(' ') }
        out.push_str(w);
    }
    if out.chars().count() > 160 { out.chars().take(159).collect::<String>() + "…" } else { out }
}

/// Terminals use Ctrl+V for something else.
pub fn paste_keys(window_class: &str) -> &'static str {
    let c = window_class.trim().to_lowercase();
    if ["term", "konsole", "kitty", "alacritty", "tilix", "terminator"].iter().any(|t| c.contains(t)) { "ctrl+shift+v" } else { "ctrl+v" }
}

/// Whether the list of offered types carries a password manager's mark.
pub fn private(types: &str) -> bool {
    types.lines().any(|l| l.trim() == "x-kde-passwordManagerHint")
}

fn same(a: &What, b: &What) -> bool {
    match (a, b) {
        (What::Text(a), What::Text(b)) => a == b,
        (What::Picture(a), What::Picture(b)) => {
            let size = (a.width(), a.height());
            let read = |t: &gdk::Texture| {
                let mut d = vec![0; size.0 as usize * size.1 as usize * 4];
                t.download(&mut d, size.0 as usize * 4);
                d
            };
            size == (b.width(), b.height()) && read(a) == read(b)
        }
        _ => false,
    }
}

impl ClipboardMenu {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let page = adw::PreferencesPage::new();
        let g = group("", "");
        page.add(&g);
        let head = Head::new("Clipboard", "");
        let clear = ui::text_button("Clear");
        clear.set_tooltip_text(Some("Pinned items stay"));
        head.root.append(&clear);
        let clips = sys::pins_load().into_iter().map(|t| Clip { what: What::Text(t), pinned: true }).collect();
        let me = Rc::new(ClipboardMenu { host: host.clone(), page, head: head.root.clone(), group: g, rows: Rows::default(), clear, info: head.info.clone(),
                                         clips: RefCell::new(clips), fresh: Cell::new(false), turn: Cell::new(0), close: RefCell::default() });
        let m = me.clone();
        me.clear.connect_clicked(move |_| {
            m.clips.borrow_mut().retain(|c| c.pinned);
            m.changed(false);
        });
        if let Some(d) = gdk::Display::default() {
            let m = me.clone();
            d.clipboard().connect_changed(move |c| m.copied(c));
        }
        me.draw();
        me
    }

    pub fn on_pick(&self, close: impl Fn() + 'static) {
        self.close.replace(Some(Rc::new(close)));
    }

    /// Something was copied in another program.
    fn copied(self: &Rc<Self>, c: &gdk::Clipboard) {
        let turn = self.turn.get() + 1;
        self.turn.set(turn);
        if c.is_local() {
            return;
        }
        // Password managers mark what must not be remembered. GTK hides that mark, so ask for it.
        let (me, c) = (self.clone(), c.clone());
        in_thread(|| sys::exec(&["xclip", "-selection", "clipboard", "-o", "-t", "TARGETS"], None, 2), move |r| {
            if me.turn.get() != turn || r.is_ok_and(|o| private(&o.out)) {
                return;
            }
            // Other programs only name raw types such as text/plain; add what GTK can turn them into.
            let f = c.formats().union_deserialize_types();
            if f.contains_type(glib::Type::STRING) {
                c.read_text_async(gio::Cancellable::NONE, move |r| if let Ok(Some(t)) = r {
                    if me.turn.get() == turn && !t.trim().is_empty() && t.len() <= LONGEST { me.add(What::Text(t.into())) }
                });
            } else if f.contains_type(gdk::Texture::static_type()) {
                c.read_texture_async(gio::Cancellable::NONE, move |r| if let Ok(Some(t)) = r {
                    if me.turn.get() == turn { me.add(What::Picture(t)) }
                });
            }
        });
    }

    fn add(self: &Rc<Self>, what: What) {
        let mut all = self.clips.borrow_mut();
        let old = all.iter().position(|c| same(&c.what, &what));
        let pinned = old.map(|i| all.remove(i).pinned).unwrap_or(false);
        all.insert(0, Clip { what, pinned });
        // Pictures are large: a few are enough.
        let (mut texts, mut pictures) = (0, 0);
        all.retain(|c| {
            let n = if matches!(c.what, What::Picture(_)) { &mut pictures } else { &mut texts };
            *n += 1;
            c.pinned || *n <= if matches!(c.what, What::Picture(_)) { 6 } else { MOST }
        });
        drop(all);
        self.changed(false);
    }

    /// The list is drawn now if it can be seen, else when it is opened.
    fn changed(self: &Rc<Self>, pins: bool) {
        self.fresh.set(false);
        if pins {
            let list: Vec<String> = self.clips.borrow().iter().filter(|c| c.pinned)
                .filter_map(|c| if let What::Text(t) = &c.what { Some(t.clone()) } else { None }).collect();
            in_thread(move || sys::pins_save(&list), |_| {});
        }
        if self.host.showing(&self.page) {
            self.draw();
        }
    }

    pub fn draw(self: &Rc<Self>) {
        if self.fresh.replace(true) {
            return;
        }
        let all = self.clips.borrow().clone();
        self.clear.set_sensitive(all.iter().any(|c| !c.pinned));
        self.info.set_label(if all.is_empty() { "Nothing copied yet" } else { "Click one to paste it" });
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by_key(|i| !all[*i].pinned);
        let mut rows: Vec<gtk::Widget> = order.into_iter().map(|i| self.row(i, &all[i])).collect();
        if rows.is_empty() {
            rows.push(note_row("Copy something and it shows up here").upcast());
        }
        self.rows.set(&self.group, rows);
    }

    /// Put the keyboard on the first item, so that Enter pastes it.
    pub fn focus(&self) {
        if let Some(r) = self.rows.first() { r.grab_focus(); }
    }

    fn row(self: &Rc<Self>, i: usize, c: &Clip) -> gtk::Widget {
        let r = match &c.what {
            What::Text(t) => {
                let lines = t.trim().lines().count();
                row(&preview(t), &if lines > 1 { format!("{lines} lines") } else { String::new() })
            }
            What::Picture(t) => {
                let r = row("Picture", &format!("{} × {}", t.width(), t.height()));
                let img = gtk::Image::from_paintable(Some(t));
                img.set_pixel_size(ui::px(44.0));
                r.add_prefix(&img);
                r
            }
        };
        r.set_title_lines(2);
        r.set_activatable(true);
        let me = self.clone();
        r.connect_activated(move |_| me.pick(i));
        if let What::Text(_) = c.what {
            let pin = ui::flat_button("view-pin-symbolic", if c.pinned { "Unpin" } else { "Pin: keep it, also after a restart" });
            pin.set_opacity(if c.pinned { 1.0 } else { 0.4 });
            let me = self.clone();
            pin.connect_clicked(move |_| {
                if let Some(c) = me.clips.borrow_mut().get_mut(i) { c.pinned = !c.pinned }
                me.changed(true);
            });
            r.add_suffix(&pin);
        }
        let del = ui::flat_button("window-close-symbolic", "Remove");
        let me = self.clone();
        del.connect_clicked(move |_| {
            let was = me.clips.borrow_mut().remove(i).pinned;
            me.changed(was);
        });
        r.add_suffix(&del);
        r.upcast()
    }

    fn pick(self: &Rc<Self>, i: usize) {
        let Some(c) = self.clips.borrow().get(i).cloned() else { return };
        let Some(d) = gdk::Display::default() else { return };
        match &c.what {
            What::Text(t) => d.clipboard().set_text(t),
            What::Picture(t) => d.clipboard().set_texture(t),
        }
        let x = self.clips.borrow_mut().remove(i);
        self.clips.borrow_mut().insert(0, x);
        self.fresh.set(false);
        let close = self.close.borrow().clone();
        if let Some(f) = close { f() }
        // Wait until the window from before has the focus again, then press its paste keys.
        glib::timeout_add_local_once(Duration::from_millis(180), || in_thread(|| {
            let id = sys::try_sh(&["xdotool", "getactivewindow"]);
            if !id.trim().is_empty() {
                let class = sys::try_sh(&["xprop", "-id", id.trim(), "WM_CLASS"]);
                sys::try_sh(&["xdotool", "key", "--clearmodifiers", paste_keys(&class)]);
            }
        }, |_| {}));
    }
}
