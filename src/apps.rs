//! Apps: everything installed, to open or uninstall.
use crate::core::*;
use crate::sys::{self, App, Res};
use crate::ui;
use adw::prelude::*;
use gtk::gio;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct AppsPage {
    base: Base,
    group: adw::PreferencesGroup,
    search: gtk::SearchEntry,
    kind: gtk::DropDown,
    order: gtk::DropDown,
    rows: Rows,
    all: RefCell<Vec<App>>,
    shown: RefCell<Vec<(App, adw::ActionRow)>>,
    none: gtk::Label,
    busy: Cell<bool>,
}

impl Page for AppsPage {
    type State = Vec<App>;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<Vec<App>> + Send> {
        Box::new(|| Ok(sys::apps()))
    }
    fn show(self: &Rc<Self>, s: Vec<App>) {
        if *self.all.borrow() != s {
            self.all.replace(s);
            self.draw();
        }
    }
}

impl AppsPage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let top = base.group("", "");
        let search = gtk::SearchEntry::builder().placeholder_text("Search apps").hexpand(true).build();
        let (kind, order) = (gtk::DropDown::from_strings(&["Apps", "Kali tools", "All"]), gtk::DropDown::from_strings(&["By name", "By size"]));
        ui::hand_in_list(kind.upcast_ref());
        ui::hand_in_list(order.upcast_ref());
        let line = ui::hbox(8);
        line.append(&search);
        line.append(&kind);
        line.append(&order);
        top.add(&line);
        let group = base.group("Installed", "");
        let none = ui::label("No app with that name", &["dim-label"]);
        none.set_visible(false);
        group.add(&none);
        let me = Rc::new(AppsPage { base, group, search, kind, order, rows: Rows::default(), all: RefCell::default(), shown: RefCell::default(), none, busy: Cell::new(false) });
        let p = me.clone();
        me.search.connect_search_changed(move |_| p.filter());
        for d in [&me.kind, &me.order] {
            let p = me.clone();
            d.connect_selected_notify(move |_| p.draw());
        }
        me
    }

    fn draw(self: &Rc<Self>) {
        let mut list: Vec<App> = self.all.borrow().iter().filter(|a| match self.kind.selected() { 0 => !a.tool, 1 => a.tool, _ => true }).cloned().collect();
        if self.order.selected() == 1 {
            list.sort_by(|a, b| b.size.total_cmp(&a.size));
        }
        let rows: Vec<(App, adw::ActionRow)> = list.into_iter().map(|a| { let r = self.row(&a); (a, r) }).collect();
        self.rows.set(&self.group, rows.iter().map(|r| r.1.clone().upcast()).collect());
        self.shown.replace(rows);
        self.filter();
    }

    fn filter(&self) {
        let text = self.search.text().to_lowercase();
        let mut n = 0;
        for (a, r) in self.shown.borrow().iter() {
            let all = format!("{} {} {}", a.name, a.about, a.package).to_lowercase();
            let yes = text.split_whitespace().all(|w| all.contains(w));
            r.set_visible(yes);
            n += yes as usize;
        }
        self.none.set_visible(n == 0);
        self.group.set_description(Some(&if n == 1 { "1 app".to_string() } else { format!("{n} apps") }));
    }

    fn row(self: &Rc<Self>, a: &App) -> adw::ActionRow {
        let r = row(&a.name, &a.about);
        (r.set_title_lines(1), r.set_subtitle_lines(1));
        let icon = gio::Icon::for_string(&a.icon).unwrap_or_else(|_| gio::ThemedIcon::new("application-x-executable").upcast());
        let img = gtk::Image::builder().gicon(&icon).pixel_size(ui::px(28.0)).build();
        r.add_prefix(&img);
        let size = ui::label(&if a.size > 0.0 { sys::bytes(a.size) } else { String::new() }, &["dim-label", "row-size"]);
        r.add_suffix(&size);
        let open = ui::flat_button("media-playback-start-symbolic", "Open");
        let (id, h) = (a.id.clone(), self.base.host.clone());
        open.connect_clicked(move |_| if let Err(e) = sys::open_app(&id) { h.toast(&e) });
        r.add_suffix(&open);
        let del = ui::flat_button("user-trash-symbolic", if a.package.is_empty() { "Not installed by the system, so it can't be uninstalled here" } else { "Uninstall" });
        del.set_sensitive(!a.package.is_empty());
        let (me, app) = (self.clone(), a.clone());
        del.connect_clicked(move |b| me.uninstall(&app, b));
        r.add_suffix(&del);
        r
    }

    /// First ask the system what would go, then the person, and only then remove it.
    fn uninstall(self: &Rc<Self>, a: &App, button: &gtk::Button) {
        if self.busy.replace(true) {
            return self.base.host.toast("One at a time, please");
        }
        button.set_sensitive(false);
        let (me, app, b, package) = (self.clone(), a.clone(), button.clone(), a.package.clone());
        in_thread(move || sys::removal(&package), move |r| {
            me.busy.set(false);
            b.set_sensitive(true);
            let gone = match r {
                Ok(g) => g,
                Err(e) => return me.base.host.toast(&e),
            };
            let with: Vec<&str> = gone.iter().map(|x| x.as_str()).filter(|x| *x != app.package).collect();
            let mut text = "Your own files stay. You will be asked for your password or finger.".to_string();
            if !with.is_empty() {
                let more = if with.len() > 12 { format!(" and {} more", with.len() - 12) } else { String::new() };
                text = format!("These go with it: {}{more}.\n\n{text}", with[..with.len().min(12)].join(", "));
            }
            let (p, package, name) = (me.clone(), app.package.clone(), app.name.clone());
            confirm(&me.base.host.win, &format!("Uninstall {name}?"), &text, "Uninstall", move || {
                p.busy.set(true);
                b.set_sensitive(false);
                p.base.host.toast(&format!("Uninstalling {name}…"));
                let q = p.clone();
                p.act_then(move || sys::uninstall(&package, &gone), Some(format!("{name} was uninstalled")), move |_| {
                    q.busy.set(false);
                    b.set_sensitive(true);
                });
            });
        });
    }
}
