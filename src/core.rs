//! What all pages share: reading in the background, quiet updates of switches and sliders.
use crate::sys::Res;
use crate::ui;
use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Run `work` off the UI thread, then `done` on it.
pub fn in_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + 'static) {
    glib::spawn_future_local(async move {
        if let Ok(r) = gio::spawn_blocking(work).await {
            done(r);
        }
    });
}

/// The window around the pages.
pub struct Host {
    pub win: adw::ApplicationWindow,
    pub toasts: adw::ToastOverlay,
    pub stack: Option<gtk::Stack>,
    pub open: RefCell<Option<Rc<dyn Fn(&str)>>>,
    /// Where messages go while this window is closed.
    pub other: RefCell<Option<Rc<Host>>>,
}

impl Host {
    pub fn toast(&self, text: &str) {
        let other = self.other.borrow().clone();
        if let Some(o) = other.filter(|o| !self.win.is_visible() && o.win.is_visible()) {
            return o.toast(text);
        }
        let t = adw::Toast::builder().title(text).use_markup(false).timeout(4).build();
        self.toasts.add_toast(t);
    }
    pub fn showing(&self, page: &impl IsA<gtk::Widget>) -> bool {
        self.win.is_visible() && self.stack.as_ref().is_none_or(|s| s.visible_child().as_ref() == Some(page.upcast_ref()))
    }
    pub fn go(&self, name: &str) {
        let f = self.open.borrow().clone();
        if let Some(f) = f { f(name) }
    }
    pub fn launch(&self, cmd: &[&str]) {
        if let Err(e) = crate::sys::launch(cmd) { self.toast(&e) }
    }
}

pub struct Base {
    pub host: Rc<Host>,
    pub page: adw::PreferencesPage,
    pub finds: RefCell<Vec<(String, gtk::Widget)>>,
    loading: Cell<bool>,
    acting: Cell<u32>,
    turn: Cell<u64>,
}

impl Base {
    pub fn new(host: &Rc<Host>) -> Self {
        Base { host: host.clone(), page: adw::PreferencesPage::new(), finds: RefCell::default(), loading: Cell::new(false),
               acting: Cell::new(0), turn: Cell::new(0) }
    }
    pub fn group(&self, title: &str, description: &str) -> adw::PreferencesGroup {
        let g = group(title, description);
        self.page.add(&g);
        g
    }
    pub fn find(&self, title: &str, w: &impl IsA<gtk::Widget>) {
        self.finds.borrow_mut().push((title.into(), w.clone().upcast()));
    }
    /// A row that opens another program, if it is installed.
    pub fn link(&self, g: &adw::PreferencesGroup, title: &str, subtitle: &str, icon: &str, program: &'static str) {
        if !crate::sys::has(program) {
            return;
        }
        let row = row(title, subtitle);
        row.set_activatable(true);
        row.add_prefix(&ui::image(icon));
        row.add_suffix(&ui::image("go-next-symbolic"));
        let host = self.host.clone();
        row.connect_activated(move |_| host.launch(&[program]));
        g.add(&row);
    }
}

pub trait Page: Sized + 'static {
    type State: Send + 'static;
    fn base(&self) -> &Base;
    fn reader(&self) -> Box<dyn FnOnce() -> Res<Self::State> + Send>;
    fn show(self: &Rc<Self>, s: Self::State);

    /// Read the state in the background, then show it. One read at a time, and none during a change.
    fn refresh(self: &Rc<Self>) {
        let b = self.base();
        if b.loading.get() || b.acting.get() > 0 {
            return;
        }
        b.loading.set(true);
        let (turn, me) = (b.turn.get(), self.clone());
        in_thread(self.reader(), move |r| {
            let b = me.base();
            if b.turn.get() != turn {
                return; // something was changed meanwhile, so this is old news
            }
            b.loading.set(false);
            match r {
                Ok(s) => me.show(s),
                Err(e) => b.host.toast(&e),
            }
        });
    }

    /// Change something in the background, then show the result.
    fn act(self: &Rc<Self>, work: impl FnOnce() -> Res<()> + Send + 'static, ok: Option<String>) {
        self.act_then(work, ok, |_| {});
    }

    fn act_then(self: &Rc<Self>, work: impl FnOnce() -> Res<()> + Send + 'static, ok: Option<String>, then: impl FnOnce(bool) + 'static) {
        let (b, me) = (self.base(), self.clone());
        b.acting.set(b.acting.get() + 1);
        b.turn.set(b.turn.get() + 1);
        b.loading.set(false);
        in_thread(work, move |r| {
            let b = me.base();
            b.acting.set(b.acting.get() - 1);
            then(r.is_ok());
            match (r, ok) {
                (Err(e), _) => b.host.toast(&e),
                (_, Some(t)) => b.host.toast(&t),
                _ => {}
            }
            me.refresh();
        });
    }

    fn every(self: &Rc<Self>, secs: u32) {
        let me = Rc::downgrade(self);
        glib::timeout_add_seconds_local(secs, move || {
            let Some(me) = me.upgrade() else { return glib::ControlFlow::Break };
            if me.base().host.showing(&me.base().page) {
                me.refresh();
            }
            glib::ControlFlow::Continue
        });
    }
}

// ----------------------------------------------------------------- widgets ---
pub fn group(title: &str, description: &str) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(title).build();
    if !description.is_empty() {
        g.set_description(Some(description));
    }
    g
}

pub fn row(title: &str, subtitle: &str) -> adw::ActionRow {
    // Markup goes off first, or a network called "<b>" would be read as markup for a moment.
    let r = adw::ActionRow::builder().use_markup(false).build();
    r.set_title(title);
    r.set_subtitle(subtitle);
    r
}

pub fn note_row(title: &str) -> adw::ActionRow {
    let r = row(title, "");
    r.set_sensitive(false);
    r
}

pub fn info_row(g: &adw::PreferencesGroup, title: &str) -> adw::ActionRow {
    let r = row(title, "");
    r.add_css_class("property");
    r.set_subtitle_selectable(true);
    g.add(&r);
    r
}

/// Replace the rows of a group.
#[derive(Default)]
pub struct Rows(RefCell<Vec<gtk::Widget>>);

impl Rows {
    pub fn first(&self) -> Option<gtk::Widget> {
        self.0.borrow().first().cloned()
    }
    pub fn set(&self, g: &adw::PreferencesGroup, rows: Vec<gtk::Widget>) {
        for r in self.0.replace(vec![]) {
            g.remove(&r);
        }
        for r in &rows {
            g.add(r);
        }
        self.0.replace(rows);
    }
}

/// A card holding custom widgets.
pub fn hero(g: &adw::PreferencesGroup, widgets: &[&gtk::Widget], vertical: bool, gap: f64) {
    let b = if vertical { ui::vbox(ui::px(gap)) } else { ui::hbox(ui::px(gap)) };
    b.set_css_classes(&["card", "hero"]);
    for w in widgets {
        b.append(*w);
    }
    g.add(&b);
}

/// Labels under each other, filling the free width.
pub fn words(labels: &[&gtk::Label]) -> gtk::Box {
    let b = ui::vbox(4);
    b.set_valign(gtk::Align::Center);
    b.set_hexpand(true);
    for l in labels {
        b.append(*l);
    }
    b
}

/// The top of a menu: name, a line of text and the main switch.
pub struct Head {
    pub root: gtk::Box,
    pub info: gtk::Label,
    pub power: gtk::Switch,
    quiet: Rc<Cell<bool>>,
}

impl Head {
    pub fn new(title: &str, tip: &str) -> Self {
        let root = ui::hbox(10);
        root.add_css_class("menu-head");
        let (words, info) = (ui::vbox(0), ui::label("", &["dim-label"]));
        words.set_hexpand(true);
        words.append(&ui::label(title, &["big-title"]));
        words.append(&info);
        let power = gtk::Switch::builder().valign(gtk::Align::Center).tooltip_text(tip).visible(!tip.is_empty()).build();
        root.append(&words);
        root.append(&power);
        Head { root, info, power, quiet: Rc::default() }
    }
    pub fn connect(&self, f: impl Fn(bool) + 'static) {
        let q = self.quiet.clone();
        self.power.connect_active_notify(move |w| if !q.get() { f(w.is_active()) });
    }
    pub fn set(&self, on: bool, enabled: bool, text: &str) {
        self.quiet.set(true);
        self.power.set_active(on);
        self.quiet.set(false);
        self.power.set_sensitive(enabled);
        self.info.set_label(text);
    }
}

/// A switch that only reports what the person does.
pub struct Toggle {
    pub row: adw::SwitchRow,
    quiet: Rc<Cell<bool>>,
}

impl Toggle {
    pub fn new(g: &adw::PreferencesGroup, title: &str, subtitle: &str) -> Self {
        let row = adw::SwitchRow::builder().use_markup(false).title(title).subtitle(subtitle).build();
        g.add(&row);
        Toggle { row, quiet: Rc::default() }
    }
    /// The main switch at the top of a page.
    pub fn top(self, icon: &str, kind: &str) -> Self {
        self.row.add_css_class("page-top");
        self.row.add_prefix(&ui::badge(icon, kind, false));
        self
    }
    pub fn connect(&self, f: impl Fn(bool) + 'static) {
        let q = self.quiet.clone();
        self.row.connect_active_notify(move |r| if !q.get() { f(r.is_active()) });
    }
    pub fn set(&self, on: bool) {
        self.quiet.set(true);
        self.row.set_active(on);
        self.quiet.set(false);
    }
    pub fn get(&self) -> bool {
        self.row.is_active()
    }
}

pub struct Combo {
    pub row: adw::ComboRow,
    quiet: Rc<Cell<bool>>,
    items: RefCell<Vec<String>>,
}

impl Combo {
    pub fn new(g: &adw::PreferencesGroup, title: &str, subtitle: &str, items: &[&str]) -> Self {
        let row = adw::ComboRow::builder().use_markup(false).title(title).subtitle(subtitle).model(&gtk::StringList::new(items)).build();
        g.add(&row);
        ui::hand_in_list(row.upcast_ref());
        Combo { row, quiet: Rc::default(), items: RefCell::new(items.iter().map(|s| s.to_string()).collect()) }
    }
    pub fn connect(&self, f: impl Fn(usize) + 'static) {
        let q = self.quiet.clone();
        self.row.connect_selected_notify(move |r| {
            if !q.get() && r.selected() != gtk::INVALID_LIST_POSITION {
                f(r.selected() as usize)
            }
        });
    }
    pub fn set(&self, i: Option<usize>) {
        let i = i.map(|i| i as u32).unwrap_or(gtk::INVALID_LIST_POSITION);
        if self.row.selected() != i {
            self.quiet.set(true);
            self.row.set_selected(i);
            self.quiet.set(false);
        }
    }
    pub fn fill(&self, items: Vec<String>, i: Option<usize>) {
        if *self.items.borrow() != items {
            self.quiet.set(true);
            self.row.set_model(Some(&gtk::StringList::new(&items.iter().map(|s| s.as_str()).collect::<Vec<_>>())));
            self.quiet.set(false);
            self.items.replace(items);
        }
        self.set(i);
    }
    pub fn get(&self) -> usize {
        self.row.selected() as usize
    }
}

/// A slider that applies at most ten times a second while dragged.
pub struct Slider {
    pub row: adw::ActionRow,
    pub scale: gtk::Scale,
    quiet: Rc<Cell<bool>>,
    touched: Rc<Cell<Option<Instant>>>,
}

impl Slider {
    pub fn new(g: &adw::PreferencesGroup, title: &str, icon: &str, low: f64) -> Self {
        let row = row(title, "");
        if !icon.is_empty() {
            row.add_prefix(&ui::image(icon));
        }
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, low, 100.0, 1.0);
        scale.set_size_request(240, -1);
        scale.set_valign(gtk::Align::Center);
        scale.set_draw_value(true);
        scale.set_value_pos(gtk::PositionType::Right);
        scale.set_format_value_func(|_, v| format!("  {v:.0}%"));
        row.add_suffix(&scale);
        g.add(&row);
        Slider { row, scale, quiet: Rc::default(), touched: Rc::default() }
    }
    /// For a menu.
    pub fn narrow(&self) {
        self.scale.set_size_request(ui::px(170.0), -1);
        self.row.set_title_lines(1);
    }
    pub fn connect(&self, f: impl Fn(f64) + 'static) {
        let (quiet, touched, waiting, f) = (self.quiet.clone(), self.touched.clone(), Rc::new(Cell::new(false)), Rc::new(f));
        self.scale.connect_value_changed(move |s| {
            if quiet.get() {
                return;
            }
            touched.set(Some(Instant::now()));
            if !waiting.replace(true) {
                let (s, waiting, f) = (s.clone(), waiting.clone(), f.clone());
                glib::timeout_add_local_once(Duration::from_millis(100), move || {
                    waiting.set(false);
                    f(s.value());
                });
            }
        });
    }
    /// Show a new value, unless the person has just moved the slider.
    pub fn put(&self, v: f64) {
        let busy = self.touched.get().is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        if !busy && self.scale.value().round() != v.round() {
            self.quiet.set(true);
            self.scale.set_value(v);
            self.quiet.set(false);
        }
    }
}

/// A yes/no question. `done` runs only on yes.
pub fn confirm(win: &impl IsA<gtk::Widget>, title: &str, body: &str, yes: &str, done: impl FnOnce() + 'static) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.add_responses(&[("no", "Cancel"), ("yes", yes)]);
    d.set_response_appearance("yes", adw::ResponseAppearance::Destructive);
    let done = Cell::new(Some(done));
    d.connect_response(None, move |_, r| if r == "yes" {
        if let Some(f) = done.take() { f() }
    });
    d.present(Some(win));
}

/// A row that does something on a click, with an arrow or a button at its end.
pub fn open_row(g: &adw::PreferencesGroup, title: &str, subtitle: &str) -> adw::ActionRow {
    let r = row(title, subtitle);
    r.set_activatable(true);
    r.add_suffix(&ui::image("go-next-symbolic"));
    g.add(&r);
    r
}

pub fn button_row(g: &adw::PreferencesGroup, title: &str, subtitle: &str, button: &str) -> (adw::ActionRow, gtk::Button) {
    let (r, b) = (row(title, subtitle), ui::text_button(button));
    r.add_suffix(&b);
    g.add(&r);
    (r, b)
}

/// Does a line fit what was typed? All words must be in it.
pub fn fits(text: &str, search: &str) -> bool {
    let text = text.to_lowercase();
    search.to_lowercase().split_whitespace().all(|w| text.contains(w))
}

/// Choose one of many: a list with a search field. Items are a title and a smaller second line.
pub fn pick(win: &impl IsA<gtk::Widget>, title: &str, hint: &str, items: &[(String, String)], done: impl Fn(usize) + 'static) {
    let d = adw::Dialog::builder().title(title).content_width(ui::px(460.0)).content_height(ui::px(560.0)).build();
    let search = gtk::SearchEntry::builder().placeholder_text(hint).margin_start(12).margin_end(12).margin_bottom(8).build();
    let lines: Vec<String> = items.iter().enumerate().map(|(i, (a, b))| format!("{i}\t{a}\t{b}")).collect();
    let model = gtk::StringList::new(&lines.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    let words = search.clone();
    let filter = gtk::CustomFilter::new(move |o| {
        let line = o.downcast_ref::<gtk::StringObject>().map(|s| s.string()).unwrap_or_default();
        fits(line.split_once('\t').map(|x| x.1).unwrap_or(""), &words.text())
    });
    let shown = gtk::FilterListModel::new(Some(model), Some(filter.clone()));
    let make = gtk::SignalListItemFactory::new();
    make.connect_setup(|_, i| {
        let Some(i) = i.downcast_ref::<gtk::ListItem>() else { return };
        let b = ui::vbox(2);
        (b.set_margin_top(8), b.set_margin_bottom(8), b.set_margin_start(8), b.set_margin_end(8));
        b.append(&ui::label("", &[]));
        b.append(&ui::label("", &["dim-label", "caption"]));
        i.set_child(Some(&b));
    });
    make.connect_bind(|_, i| {
        let Some(i) = i.downcast_ref::<gtk::ListItem>() else { return };
        let line = i.item().and_downcast::<gtk::StringObject>().map(|s| s.string()).unwrap_or_default();
        let mut parts = line.split('\t').skip(1);
        let mut next = i.child().and_then(|b| b.first_child());
        while let Some(l) = next {
            let text = parts.next().unwrap_or("");
            if let Some(l) = l.downcast_ref::<gtk::Label>() { l.set_label(text) }
            l.set_visible(!text.is_empty());
            next = l.next_sibling();
        }
    });
    let list = gtk::ListView::builder().model(&gtk::NoSelection::new(Some(shown.clone()))).factory(&make).single_click_activate(true)
        .css_classes(["navigation-sidebar"]).build();
    let none = adw::StatusPage::builder().title("Nothing found").icon_name("edit-find-symbolic").css_classes(["compact"]).build();
    let stack = gtk::Stack::builder().vexpand(true).build();
    stack.add_child(&gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).build());
    stack.add_child(&none);
    let body = ui::vbox(0);
    body.append(&search);
    body.append(&stack);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&body));
    d.set_child(Some(&view));
    let (all, dialog) = (shown.clone(), d.clone());
    let choose = Rc::new(move |at: u32| {
        let Some(line) = all.item(at).and_downcast::<gtk::StringObject>().map(|s| s.string()) else { return };
        let Some(i) = line.split('\t').next().and_then(|n| n.parse().ok()) else { return };
        dialog.close();
        done(i);
    });
    let c = choose.clone();
    list.connect_activate(move |_, at| c(at));
    search.connect_activate(move |_| choose(0));
    let l = list.clone();
    search.connect_search_changed(move |_| {
        filter.changed(gtk::FilterChange::Different);
        let first = shown.item(0);
        stack.set_visible_child(&if first.is_some() { stack.first_child().unwrap() } else { none.clone().upcast() });
        if first.is_some() { l.scroll_to(0, gtk::ListScrollFlags::NONE, None) }
    });
    d.set_focus(Some(&search));
    d.present(Some(win));
}

/// What a form asks for.
pub enum Ask<'a> {
    Text(&'a str, &'a str),
    Secret(&'a str),
    Switch(&'a str, &'a str),
}

/// A small window with fields. `check` says what is wrong with them, `done` gets them when all is well.
/// A switch counts as "yes" or "".
pub fn form(win: &impl IsA<gtk::Widget>, title: &str, note: &str, fields: &[Ask], button: &str,
            check: impl Fn(&[String]) -> Option<String> + 'static, done: impl Fn(Vec<String>) + 'static) {
    let d = adw::Dialog::builder().title(title).content_width(ui::px(440.0)).build();
    let g = group("", note);
    let rows: Vec<gtk::Widget> = fields.iter().map(|f| match f {
        Ask::Text(t, v) => adw::EntryRow::builder().use_markup(false).title(*t).text(*v).activates_default(true).build().upcast::<gtk::Widget>(),
        Ask::Secret(t) => adw::PasswordEntryRow::builder().use_markup(false).title(*t).activates_default(true).build().upcast(),
        Ask::Switch(t, s) => adw::SwitchRow::builder().use_markup(false).title(*t).subtitle(*s).build().upcast(),
    }).collect();
    rows.iter().for_each(|r| g.add(r));
    let (wrong, ok) = (ui::label("", &["error"]), ui::text_button(button));
    wrong.set_wrap(true);
    wrong.set_ellipsize(gtk::pango::EllipsizeMode::None);
    wrong.set_visible(false);
    ok.set_css_classes(&["suggested-action", "pill"]);
    ok.set_halign(gtk::Align::Center);
    let b = ui::vbox(14);
    (b.set_margin_top(6), b.set_margin_bottom(20), b.set_margin_start(18), b.set_margin_end(18));
    b.append(&g);
    b.append(&wrong);
    b.append(&ok);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&b));
    d.set_child(Some(&view));
    d.set_default_widget(Some(&ok));
    if let Some(r) = rows.first() { d.set_focus(Some(r)) }
    let dialog = d.clone();
    ok.connect_clicked(move |_| {
        let all: Vec<String> = rows.iter().map(|r| match (r.downcast_ref::<adw::EntryRow>(), r.downcast_ref::<adw::SwitchRow>()) {
            (Some(e), _) => e.text().to_string(),
            (_, Some(s)) if s.is_active() => "yes".into(),
            _ => String::new(),
        }).collect();
        match check(&all) {
            Some(e) => {
                wrong.set_label(&e);
                wrong.set_visible(true);
            }
            None => {
                dialog.close();
                done(all);
            }
        }
    });
    d.present(Some(win));
}
