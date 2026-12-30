//! The Settings window: sidebar, search, pages.
use crate::bluetooth::BluetoothPage;
use crate::core::*;
use crate::hotspot::HotspotPage;
use crate::menu::X11;
use crate::ui;
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

pub const PAGES: [(&str, &str, &str); 16] = [
    ("home", "Home", "go-home-symbolic"), ("wifi", "Wi-Fi", "network-wireless-symbolic"), ("bluetooth", "Bluetooth", "bluetooth-symbolic"),
    ("hotspot", "Hotspot", "network-wireless-hotspot-symbolic"), ("appearance", "Appearance", "applications-graphics-symbolic"),
    ("display", "Display", "video-display-symbolic"),
    ("sound", "Sound", "audio-volume-high-symbolic"), ("power", "Power and battery", "battery-symbolic"),
    ("keyboard", "Keyboard", "input-keyboard-symbolic"), ("mouse", "Mouse and touchpad", "input-mouse-symbolic"),
    ("region", "Time and region", "preferences-system-time-symbolic"), ("users", "Users and groups", "system-users-symbolic"),
    ("startup", "Session and startup", "system-run-symbolic"),
    ("apps", "Apps", "view-app-grid-symbolic"), ("storage", "Storage", "drive-harddisk-symbolic"), ("system", "System", "computer-symbolic")];

type Finds = Vec<(String, gtk::Widget)>;
type Found = (String, &'static str, &'static str, Option<gtk::Widget>);

struct Entry {
    refresh: Box<dyn Fn()>,
    finds: Box<dyn Fn() -> Finds>,
}

pub struct SettingsWindow {
    pub host: Rc<Host>,
    stack: gtk::Stack,
    menu: gtk::ListBox,
    results: gtk::ListBox,
    goals: RefCell<Vec<(&'static str, Option<gtk::Widget>)>>,
    search: gtk::SearchEntry,
    title: adw::NavigationPage,
    split: adw::NavigationSplitView,
    status: HashMap<&'static str, gtk::Label>,
    pages: RefCell<HashMap<&'static str, Rc<Entry>>>,
    pub bt: Option<Rc<BluetoothPage>>,
    pub hs: Rc<HotspotPage>,
    current: Cell<Option<&'static str>>,
    x11: X11,
}

fn entry<P: Page>(p: Rc<P>) -> Rc<Entry> {
    let q = p.clone();
    Rc::new(Entry { refresh: Box::new(move || p.refresh()), finds: Box::new(move || q.base().finds.borrow().clone()) })
}

impl SettingsWindow {
    pub fn new(app: &adw::Application) -> Rc<Self> {
        // Plain icon themes don't have this one, and then the taskbar would guess. So we bring our own.
        let icon = gdk::Display::default().map(|d| gtk::IconTheme::for_display(&d)).is_none_or(|t| t.has_icon("preferences-system"));
        let icon = if icon { "preferences-system" } else { "xettings" };
        gtk::Window::set_default_icon_name(icon);
        let win = adw::ApplicationWindow::builder().application(app).title("Settings").icon_name(icon).width_request(360).height_request(400).hide_on_close(true).build();
        // Grow with the text size, but stay inside the screen.
        let (mut w, mut h) = (ui::px(1000.0), ui::px(780.0));
        if let Some(m) = WidgetExt::display(&win).monitors().item(0).and_downcast::<gdk::Monitor>() {
            let g = m.geometry();
            (w, h) = (w.min(g.width() * 92 / 100), h.min(g.height() * 84 / 100));
        }
        win.set_default_size(w, h);
        let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).transition_duration(120).build();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&stack));
        let host = Rc::new(Host { win: win.clone(), toasts: toasts.clone(), stack: Some(stack.clone()), open: RefCell::new(None), other: RefCell::new(None) });

        let menu = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).margin_start(6).margin_end(6).build();
        let results = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).margin_start(6).margin_end(6).visible(false).build();
        let mut status = HashMap::new();
        for (name, title, icon) in PAGES {
            let l = ui::label("", &["side-status"]);
            l.set_visible(false);
            menu.append(&side_row(icon, name, title, &l));
            status.insert(name, l);
        }
        let search = gtk::SearchEntry::builder().placeholder_text("Search settings").margin_start(8).margin_end(8).margin_top(4).margin_bottom(6).build();
        let lists = ui::vbox(0);
        lists.append(&search);
        lists.append(&menu);
        lists.append(&results);
        let side = adw::ToolbarView::new();
        side.set_content(Some(&gtk::ScrolledWindow::builder().child(&lists).hscrollbar_policy(gtk::PolicyType::Never).build()));
        side.add_top_bar(&adw::HeaderBar::new());
        side.add_bottom_bar(&crate::news::card(&win));
        let body = adw::ToolbarView::new();
        body.set_content(Some(&toasts));
        body.add_top_bar(&adw::HeaderBar::new());
        let title = adw::NavigationPage::new(&body, "Settings");
        let split = adw::NavigationSplitView::builder().sidebar(&adw::NavigationPage::new(&side, "Settings")).content(&title)
            .min_sidebar_width(220.0).max_sidebar_width(280.0).build();
        win.set_content(Some(&split));
        ui::hand(&win);
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 700sp").expect("a valid condition"));
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        win.add_breakpoint(narrow);

        let hs = HotspotPage::new(&host);
        stack.add_named(&hs.base().page, Some("hotspot"));
        let bt = match BluetoothPage::new(&host) {
            Ok(b) => {
                stack.add_named(&b.page, Some("bluetooth"));
                Some(b)
            }
            Err(e) => {
                let p = adw::StatusPage::builder().title("Not available on this computer").icon_name("dialog-warning-symbolic")
                    .description(glib::markup_escape_text(e.message())).build();
                stack.add_named(&p, Some("bluetooth"));
                None
            }
        };
        let me = Rc::new(SettingsWindow { host, stack, menu, results, goals: RefCell::default(), search, title, split, status, pages: RefCell::default(), bt, hs,
                                          current: Cell::new(None), x11: X11::new() });
        me.pages.borrow_mut().insert("hotspot", entry(me.hs.clone()));
        me.connect(app);
        // The other pages are made one at a time while the window is already usable.
        let m = me.clone();
        glib::timeout_add_local(Duration::from_millis(60), move || match PAGES.iter().find(|p| m.stack.child_by_name(p.0).is_none()) {
            Some(p) => {
                m.ensure(p.0);
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        me
    }

    fn connect(self: &Rc<Self>, app: &adw::Application) {
        let m = Rc::downgrade(self);
        self.host.open.replace(Some(Rc::new(move |name| if let Some(m) = m.upgrade() { m.go(name) })));
        let m = self.clone();
        self.menu.connect_row_selected(move |_, r| if let Some(r) = r { m.go(PAGES[r.index() as usize].0) });
        let m = self.clone();
        self.menu.connect_row_activated(move |_, _| m.split.set_show_content(true));
        let m = self.clone();
        self.search.connect_search_changed(move |_| m.on_search());
        let m = self.clone();
        self.search.connect_activate(move |_| m.open_result(0));
        self.search.connect_stop_search(|e| e.set_text(""));
        let m = self.clone();
        self.results.connect_row_activated(move |_, r| m.open_result(r.index() as usize));
        let find = gio::SimpleAction::new("find", None);
        let m = self.clone();
        find.connect_activate(move |_, _| { m.search.grab_focus(); });
        self.host.win.add_action(&find);
        app.set_accels_for_action("win.find", &["<Control>f"]);
        let m = self.clone();
        self.host.win.connect_close_request(move |_| {
            if let Some(b) = &m.bt { b.scan(false) }
            glib::Propagation::Proceed
        });
    }

    fn ensure(&self, name: &'static str) {
        if self.stack.child_by_name(name).is_some() {
            return;
        }
        let h = &self.host;
        let (page, e) = match name {
            "home" => made(crate::home::HomePage::new(h, self.bt.clone(), self.hs.clone(), self.status.clone())),
            "wifi" => made(crate::wifi::WifiPage::page(h)),
            "appearance" => made(crate::appearance::AppearancePage::new(h)),
            "display" => made(crate::display::DisplayPage::new(h)),
            "sound" => made(crate::sound::SoundPage::new(h)),
            "apps" => made(crate::apps::AppsPage::new(h)),
            "storage" => made(crate::storage::StoragePage::new(h)),
            "power" => made(crate::power::PowerPage::new(h)),
            "keyboard" => made(crate::keyboard::KeyboardPage::new(h)),
            "mouse" => made(crate::mouse::MousePage::new(h)),
            "region" => made(crate::region::RegionPage::new(h)),
            "users" => made(crate::users::UsersPage::new(h)),
            "startup" => made(crate::startup::StartupPage::new(h)),
            _ => made(crate::system::SystemPage::new(h)),
        };
        self.stack.add_named(&page, Some(name));
        (e.refresh)(); // so that search and the sidebar know its state
        self.pages.borrow_mut().insert(name, e);
    }

    pub fn go(self: &Rc<Self>, name: &str) {
        let Some((i, p)) = PAGES.iter().enumerate().find(|(_, p)| p.0 == name) else { return };
        self.ensure(p.0);
        self.stack.set_visible_child_name(name);
        self.title.set_title(p.1);
        self.split.set_show_content(true);
        self.current.set(Some(p.0));
        self.menu.select_row(self.menu.row_at_index(i as i32).as_ref());
        if let Some(b) = &self.bt {
            b.scan(name == "bluetooth");
            b.queue();
        }
        let e = self.pages.borrow().get(name).cloned();
        if let Some(e) = e { (e.refresh)() }
    }

    /// Bring the window up, on Home unless it is open already or a page is asked for.
    pub fn open(self: &Rc<Self>, page: Option<&str>) {
        crate::news::look();
        match page {
            Some(p) => self.go(p),
            None if !self.host.win.is_visible() => self.go("home"),
            None => {}
        }
        if self.host.win.is_visible() {
            self.host.win.present();
        } else {
            self.open_centered();
        }
        // Pages only read while they can be seen, so ask again now.
        let e = self.current.get().and_then(|n| self.pages.borrow().get(n).cloned());
        if let Some(e) = e { (e.refresh)() }
    }

    /// The window manager picks a place first. So: show it unseen, move it to the middle, then let it be seen.
    fn open_centered(self: &Rc<Self>) {
        let (win, at) = (&self.host.win, self.x11.pointer());
        win.set_opacity(0.0);
        win.present();
        let (me, tries) = (self.clone(), Cell::new(0));
        glib::timeout_add_local(Duration::from_millis(60), move || {
            let win = &me.host.win;
            let surface = win.surface().and_downcast::<gdkx11::X11Surface>();
            // The first opening can take longer; its size is needed.
            if surface.as_ref().is_none_or(|s| s.width() < 300) && tries.replace(tries.get() + 1) < 30 {
                return glib::ControlFlow::Continue;
            }
            let screens: Vec<gdk::Rectangle> = WidgetExt::display(win).monitors().iter::<gdk::Monitor>().flatten().map(|m| m.geometry()).collect();
            let screen = screens.iter().find(|g| g.contains_point(at.0, at.1)).or(screens.first());
            if let (Some(s), Some(g), false) = (surface, screen, win.is_maximized() || win.is_fullscreen()) {
                // The surface includes the shadow, which is the same on all sides.
                let (x, y) = middle((g.x(), g.y(), g.width(), g.height()), (s.width(), s.height()));
                me.x11.move_to(s.xid(), x, y);
            }
            let win = win.clone();
            glib::timeout_add_local_once(Duration::from_millis(30), move || win.set_opacity(1.0));
            glib::ControlFlow::Break
        });
    }

    // --- search
    /// Everything with a title that can be seen now.
    fn index(&self) -> Vec<Found> {
        let mut found: Vec<Found> = vec![];
        for (name, title, _) in PAGES {
            self.ensure(name);
            found.push((title.into(), name, "Page", None));
            if let Some(e) = self.pages.borrow().get(name) {
                found.extend((e.finds)().into_iter().map(|(t, w)| (t, name, title, Some(w))));
            }
            let first = self.stack.child_by_name(name).and_then(|p| p.first_child());
            walk(first, &mut |t, w| found.push((t, name, title, Some(w))));
        }
        found
    }

    fn on_search(&self) {
        let text = self.search.text().to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        self.menu.set_visible(words.is_empty());
        self.results.set_visible(!words.is_empty());
        self.results.remove_all();
        self.goals.borrow_mut().clear();
        if words.is_empty() {
            return;
        }
        let mut hits: Vec<Found> = self.index().into_iter().filter(|x| {
            let all = format!("{} {}", x.0, x.2).to_lowercase();
            words.iter().all(|w| all.contains(w))
        }).collect();
        // Settings come before installed apps with the same name.
        hits.sort_by_key(|x| (!x.0.to_lowercase().starts_with(words[0]), x.1 == "home", x.1 == "apps" && x.2 != "Page"));
        let mut seen = HashSet::new();
        for (title, name, place, target) in hits {
            if seen.len() >= 12 || !seen.insert((title.clone(), name)) {
                continue;
            }
            let icon = PAGES.iter().find(|p| p.0 == name).unwrap().2;
            self.results.append(&side_row(icon, name, &title, &ui::label(place, &["side-status"])));
            self.goals.borrow_mut().push((name, target));
        }
        if seen.is_empty() {
            let l = ui::label("Nothing found", &["dim-label"]);
            l.set_margin_top(12);
            self.results.append(&gtk::ListBoxRow::builder().child(&l).selectable(false).activatable(false).build());
        }
    }

    fn open_result(self: &Rc<Self>, i: usize) {
        let Some((name, target)) = self.goals.borrow().get(i).cloned() else { return };
        self.search.set_text("");
        self.go(name);
        if let Some(w) = target {
            glib::timeout_add_local_once(Duration::from_millis(250), move || {
                if !w.child_focus(gtk::DirectionType::TabForward) {
                    w.grab_focus();
                }
                w.add_css_class("found");
                glib::timeout_add_local_once(Duration::from_millis(1900), move || w.remove_css_class("found"));
            });
        }
    }
}

/// Where a window of this size sits in the middle of a screen.
pub fn middle((x, y, w, h): (i32, i32, i32, i32), size: (i32, i32)) -> (i32, i32) {
    (x + (w - size.0) / 2, y + (h - size.1) / 2)
}

fn made<P: Page>(p: Rc<P>) -> (adw::PreferencesPage, Rc<Entry>) {
    (p.base().page.clone(), entry(p))
}

fn walk(mut w: Option<gtk::Widget>, add: &mut dyn FnMut(String, gtk::Widget)) {
    while let Some(x) = w {
        if x.get_visible() && !x.is::<gtk::Popover>() {
            match x.downcast_ref::<adw::PreferencesRow>().map(|r| r.title()).filter(|t| !t.is_empty()) {
                Some(t) => add(t.into(), x.clone()),
                None => walk(x.first_child(), add),
            }
        }
        w = x.next_sibling();
    }
}

fn side_row(icon: &str, kind: &str, title: &str, below: &gtk::Label) -> gtk::ListBoxRow {
    let b = ui::hbox(12);
    (b.set_margin_top(7), b.set_margin_bottom(7), b.set_margin_start(8), b.set_margin_end(6));
    b.append(&ui::badge(icon, kind, true));
    let words = ui::vbox(0);
    words.set_valign(gtk::Align::Center);
    words.append(&ui::label(title, &[]));
    words.append(below);
    b.append(&words);
    gtk::ListBoxRow::builder().child(&b).css_classes(["side-row"]).build()
}
