//! The menus of the top bar, all in one window that stays ready so they open at once.
use crate::core::*;
use crate::bluetooth::BluetoothMenu;
use crate::clipboard::ClipboardMenu;
use crate::hotspot::HotspotMenu;
use crate::power::BatteryMenu;
use crate::sound::SoundPage;
use crate::wifi::WifiPage;
use crate::window::SettingsWindow;
use crate::{sys, ui};
use adw::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::ffi::{c_int, c_uint, c_ulong, c_void};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[link(name = "X11")]
extern "C" {
    fn XOpenDisplay(name: *const i8) -> *mut c_void;
    fn XCloseDisplay(d: *mut c_void) -> c_int;
    fn XDefaultRootWindow(d: *mut c_void) -> c_ulong;
    fn XFlush(d: *mut c_void) -> c_int;
    fn XMoveWindow(d: *mut c_void, w: c_ulong, x: c_int, y: c_int) -> c_int;
    fn XQueryPointer(d: *mut c_void, w: c_ulong, root: *mut c_ulong, child: *mut c_ulong, rx: *mut c_int, ry: *mut c_int,
                     x: *mut c_int, y: *mut c_int, mask: *mut c_uint) -> c_int;
}

/// The two things GTK 4 leaves to the window manager: where the pointer is and where to put a window.
pub struct X11(*mut c_void);

impl X11 {
    pub fn new() -> Self {
        // SAFETY: a null name means $DISPLAY; a null result is checked before every use.
        X11(unsafe { XOpenDisplay(std::ptr::null()) })
    }
    pub fn pointer(&self) -> (i32, i32) {
        let (mut a, mut b, mut x, mut y, mut u, mut v, mut m) = (0, 0, 0, 0, 0, 0, 0);
        if !self.0.is_null() {
            // SAFETY: the display is open and every pointer is to a live local of the right type.
            unsafe { XQueryPointer(self.0, XDefaultRootWindow(self.0), &mut a, &mut b, &mut x, &mut y, &mut u, &mut v, &mut m) };
        }
        (x, y)
    }
    pub fn move_to(&self, window: c_ulong, x: i32, y: i32) {
        if !self.0.is_null() {
            // SAFETY: the display is open and the window belongs to this program.
            unsafe {
                XMoveWindow(self.0, window, x, y);
                XFlush(self.0);
            }
        }
    }
}

impl Drop for X11 {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the display was opened in X11::new and is closed once here.
            unsafe { XCloseDisplay(self.0) };
        }
    }
}

/// Next to the pointer, inside the screen: for a menu that belongs to no icon.
pub fn near(at: (i32, i32), (sx, sy, sw, sh): (i32, i32, i32, i32), (w, h): (i32, i32)) -> (i32, i32) {
    let fit = |p: i32, start: i32, len: i32, size: i32| (p + 12).min(start + len - size - 8).max(start + 8);
    (fit(at.0, sx, sw, w), fit(at.1, sy, sh, h))
}

/// Under the pointer, below the top bar, and always inside the screen.
pub fn place(px: i32, screen: (i32, i32, i32), width: i32, bar: i32) -> (i32, i32) {
    let ((sx, sy, sw), gap) = (screen, 6);
    ((px - width / 2).min(sx + sw - width - gap).max(sx + gap), sy + bar + gap)
}

struct Item {
    name: &'static str,
    /// Its page in the Settings window, and what the link to it says.
    page: &'static str,
    link: &'static str,
    height: f64,
    refresh: Box<dyn Fn()>,
    closed: Box<dyn Fn()>,
}

pub struct MenuWindow {
    host: Rc<Host>,
    items: Vec<Item>,
    now: Cell<usize>,
    heads: gtk::Stack,
    pages: gtk::Stack,
    foot: gtk::Label,
    bottom: gtk::Box,
    clips: Rc<ClipboardMenu>,
    x11: X11,
    bar: Cell<i32>,
    active: Cell<bool>,
    closed: Cell<Option<(Instant, usize)>>,
    warming: Cell<bool>,
}

impl MenuWindow {
    pub fn new(app: &adw::Application, settings: &Rc<SettingsWindow>) -> Rc<Self> {
        let win = adw::ApplicationWindow::builder().application(app).title("Top bar menu").decorated(false).resizable(false).hide_on_close(true)
            .width_request(ui::px(360.0)).build();
        win.add_css_class("menu");
        let stack = || gtk::Stack::builder().vhomogeneous(false).build();
        let (heads, pages, toasts) = (stack(), stack(), adw::ToastOverlay::new());
        toasts.set_vexpand(true);
        toasts.set_child(Some(&pages));
        let s = settings.clone();
        let host = Rc::new(Host { win: win.clone(), toasts: toasts.clone(), stack: Some(pages.clone()), open: RefCell::new(Some(Rc::new(move |p| s.open(Some(p))))),
                                  other: RefCell::new(None) });
        settings.host.other.replace(Some(host.clone()));
        let mut items: Vec<Item> = vec![];
        let mut add = |name, page, link, height, head: &gtk::Box, body: &adw::PreferencesPage, refresh: Box<dyn Fn()>, closed: Box<dyn Fn()>| {
            heads.add_named(head, Some(name));
            pages.add_named(body, Some(name));
            items.push(Item { name, page, link, height, refresh, closed });
        };
        let h = Head::new("Wi-Fi", "Turn Wi-Fi on or off");
        let again = ui::flat_button("view-refresh-symbolic", "Search again");
        again.set_visible(false);
        h.root.insert_child_after(&again, h.power.prev_sibling().as_ref());
        let p = WifiPage::menu(&host, h.power, again, h.info);
        let q = p.clone();
        add("wifi", "wifi", "Wi-Fi settings", 500.0, &h.root, &p.base().page.clone(), Box::new(move || p.refresh()), Box::new(move || q.reset()));
        if let Some(bt) = &settings.bt {
            let h = Head::new("Bluetooth", "Turn Bluetooth on or off");
            let root = h.root.clone();
            let p = BluetoothMenu::new(&host, h, bt);
            add("bluetooth", "bluetooth", "Bluetooth settings", 370.0, &root, &p.page.clone(), Box::new(move || p.draw()), Box::new(|| {}));
        }
        let h = Head::new("Hotspot", "Turn the hotspot on or off");
        let root = h.root.clone();
        let p = HotspotMenu::new(&host, h, &settings.hs);
        add("hotspot", "hotspot", "Hotspot settings", 470.0, &root, &p.base().page.clone(), Box::new(move || p.refresh()), Box::new(|| {}));
        let h = Head::new("Sound", "Sound on or muted");
        let root = h.root.clone();
        let p = SoundPage::make(&host, Some(h));
        add("sound", "sound", "Sound settings", 420.0, &root, &p.base().page.clone(), Box::new(move || p.refresh()), Box::new(|| {}));
        let h = Head::new("Battery", "");
        h.info.set_visible(false);
        let p = BatteryMenu::new(&host);
        add("battery", "power", "Power settings", 380.0, &h.root, &p.base().page.clone(), Box::new(move || p.refresh()), Box::new(|| {}));
        let clips = ClipboardMenu::new(&host);
        let p = clips.clone();
        add("clipboard", "", "", 440.0, &clips.head, &clips.page, Box::new(move || p.draw()), Box::new(|| {}));
        let more = ui::hbox(10);
        more.append(&ui::image("preferences-system-symbolic"));
        let l = ui::label("", &[]);
        l.set_hexpand(true);
        more.append(&l);
        let arrow = ui::image("go-next-symbolic");
        arrow.set_opacity(0.6);
        more.append(&arrow);
        let foot = gtk::Button::builder().child(&more).css_classes(["flat"]).hexpand(true).build();
        let bottom = gtk::Box::builder().css_classes(["menu-foot"]).build();
        bottom.append(&foot);
        let all = ui::vbox(0);
        all.append(&heads);
        all.append(&toasts);
        all.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        all.append(&bottom);
        win.set_content(Some(&all));
        ui::hand(&win);
        let me = Rc::new(MenuWindow { host, items, now: Cell::new(0), heads, pages, foot: l, bottom: bottom.clone(), clips, x11: X11::new(), bar: Cell::new(30), active: Cell::new(false), closed: Cell::new(None), warming: Cell::new(false) });
        let m = me.clone();
        foot.connect_clicked(move |_| {
            m.close();
            m.host.go(m.items[m.now.get()].page);
        });
        let keys = gtk::EventControllerKey::new();
        let m = me.clone();
        keys.connect_key_pressed(move |_, k, _, _| {
            if k == gdk::Key::Escape {
                m.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        win.add_controller(keys);
        let m = me.clone();
        win.connect_is_active_notify(move |w| {
            if w.is_active() {
                m.active.set(true);
            } else if m.active.get() && !m.warming.get() {
                m.close(); // clicked somewhere else
            }
        });
        // Everything slow happens now, not at the first click.
        let m = Rc::downgrade(&me);
        me.clips.on_pick(move || if let Some(m) = m.upgrade() { m.close() });
        me.choose(0);
        WidgetExt::realize(&win);
        me.read_bar();
        me.items.iter().for_each(|i| (i.refresh)());
        me
    }

    /// Get one of the menus ready to be shown.
    fn choose(&self, i: usize) {
        let x = &self.items[i];
        self.now.set(i);
        self.heads.set_visible_child_name(x.name);
        self.pages.set_visible_child_name(x.name);
        self.foot.set_label(x.link);
        self.bottom.set_visible(!x.link.is_empty());
        self.host.win.set_height_request(ui::px(x.height));
        self.host.win.set_default_size(ui::px(360.0), ui::px(x.height));
    }

    /// Draw once, unseen, so that even the first opening is quick.
    pub fn warm_up(self: &Rc<Self>) {
        let me = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(700), move || {
            let win = me.host.win.clone();
            if win.is_visible() {
                return;
            }
            win.set_opacity(0.0);
            win.set_can_target(false);
            if let Some(s) = win.surface().and_downcast::<gdkx11::X11Surface>() {
                s.set_skip_taskbar_hint(true);
                s.set_skip_pager_hint(true);
                s.set_user_time(0); // don't take the focus
            }
            me.warming.set(true);
            win.set_visible(true);
            glib::timeout_add_local_once(Duration::from_millis(250), move || {
                win.set_can_target(true);
                if me.warming.replace(false) {
                    win.set_visible(false);
                }
            });
        });
    }

    fn read_bar(self: &Rc<Self>) {
        let me = self.clone();
        in_thread(|| sys::xf_get("xfce4-panel", "/panels/panel-1/size").and_then(|s| s.parse().ok()).unwrap_or(30), move |n| me.bar.set(n));
    }

    fn close(self: &Rc<Self>) {
        if self.host.win.is_visible() {
            self.active.set(false);
            self.closed.set(Some((Instant::now(), self.now.get())));
            self.host.win.set_visible(false);
            (self.items[self.now.get()].closed)();
        }
    }

    pub fn toggle(self: &Rc<Self>, name: &str) {
        let Some(i) = self.items.iter().position(|x| x.name == name) else { return };
        if self.host.win.is_visible() && !self.warming.replace(false) {
            self.close();
            if self.now.get() == i {
                return;
            }
        }
        // A click on the icon first takes the focus away, which already closed its menu.
        if self.closed.get().is_none_or(|(t, n)| n != i || t.elapsed() > Duration::from_millis(300)) {
            self.choose(i);
            self.open();
        }
    }

    fn open(self: &Rc<Self>) {
        let (at, win) = (self.x11.pointer(), &self.host.win);
        win.set_opacity(0.0);
        if let Some(s) = win.surface().and_downcast::<gdkx11::X11Surface>() {
            s.set_skip_taskbar_hint(true);
            s.set_skip_pager_hint(true);
        }
        win.present();
        // The window manager puts it somewhere first. So: draw it unseen, move it, then show it.
        // Waiting for a drawn frame matters; otherwise GTK sees no change and leaves parts black.
        let done = Rc::new(Cell::new(false));
        let (me, d) = (self.clone(), done.clone());
        let show = Rc::new(move || if !d.replace(true) {
            me.put(at);
            let win = me.host.win.clone();
            glib::idle_add_local_once(move || {
                win.set_opacity(1.0);
                // A shown-again window starts empty, but GTK only draws what differs from last time.
                // A background one shade apart makes everything differ, so all of it is drawn.
                if win.has_css_class("again") { win.remove_css_class("again") } else { win.add_css_class("again") }
            });
            (me.items[me.now.get()].refresh)();
            if me.items[me.now.get()].name == "clipboard" { me.clips.focus() }
            me.read_bar();
        });
        if let Some(clock) = win.frame_clock() {
            let (show, id) = (show.clone(), Rc::new(RefCell::new(None)));
            let i = id.clone();
            id.replace(Some(clock.connect_after_paint(move |c| {
                let old = i.take();
                if let Some(old) = old { c.disconnect(old) }
                show();
            })));
        }
        glib::timeout_add_local_once(Duration::from_millis(100), move || show());
    }

    fn put(&self, at: (i32, i32)) {
        let win = &self.host.win;
        let Some(s) = win.surface().and_downcast::<gdkx11::X11Surface>() else { return };
        let screens: Vec<gdk::Rectangle> = WidgetExt::display(win).monitors().iter::<gdk::Monitor>().flatten().map(|m| m.geometry()).collect();
        if let Some(g) = screens.iter().find(|g| g.contains_point(at.0, at.1)).or(screens.first()) {
            let (sx, sy) = win.surface_transform(); // the shadow around the window
            let x = &self.items[self.now.get()];
            let width = win.width().max(ui::px(360.0));
            let (x, y) = if x.link.is_empty() { near(at, (g.x(), g.y(), g.width(), g.height()), (width, ui::px(x.height))) }
                         else { place(at.0, (g.x(), g.y(), g.width()), width, self.bar.get()) };
            self.x11.move_to(s.xid(), x - sx.round() as i32, y - sy.round() as i32);
        }
    }
}
