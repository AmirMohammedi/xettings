//! Storage: what fills the disk, safe cleaning, large files and drives.
use crate::core::*;
use crate::sys::{self, Disk, Drive, Junk, Res, Scan};
use crate::ui;
use adw::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub struct State {
    disk: Disk,
    drives: Vec<Drive>,
    /// Only read while the page can be seen: it goes through all files.
    scan: Option<(Instant, Scan)>,
}

pub struct StoragePage {
    base: Base,
    free: gtk::Label,
    about: gtk::Label,
    bar: gtk::LevelBar,
    places: (adw::PreferencesGroup, Rows),
    junk: (adw::PreferencesGroup, Rows),
    large: (adw::PreferencesGroup, Rows),
    drives: (adw::PreferencesGroup, Rows),
    seen: RefCell<Option<(Instant, Scan)>>,
    known: RefCell<Option<Vec<Drive>>>,
}

impl Page for StoragePage {
    type State = State;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<State> + Send> {
        let visible = self.base.host.stack.as_ref().is_some_and(|s| s.visible_child().as_ref() == Some(self.base.page.upcast_ref()));
        let old = self.seen.borrow().clone().filter(|s| s.0.elapsed() < Duration::from_secs(120));
        Box::new(move || Ok(State { disk: sys::disk(), drives: sys::drives(),
                                    scan: if visible { old.or_else(|| Some((Instant::now(), sys::scan()))) } else { None } }))
    }

    fn show(self: &Rc<Self>, s: State) {
        let full = 100.0 * s.disk.used / s.disk.total;
        self.free.set_label(&format!("{} free", sys::bytes(s.disk.free)));
        self.about.set_label(&format!("{} used of {}", sys::bytes(s.disk.used), sys::bytes(s.disk.total)));
        self.bar.set_value(full);
        self.bar.set_css_classes(&[if full > 90.0 { "tight" } else { "plain" }]);
        if self.known.borrow().as_ref() != Some(&s.drives) {
            self.show_drives(&s.drives);
            self.known.replace(Some(s.drives));
        }
        let Some(scan) = s.scan else { return };
        if self.seen.borrow().as_ref().is_some_and(|o| o.0 == scan.0) {
            return;
        }
        self.show_places(&scan.1, &s.disk);
        self.show_junk(&scan.1);
        self.show_large(&scan.1);
        self.seen.replace(Some(scan));
    }
}

impl StoragePage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let (free, about) = (ui::label("", &["big-title"]), ui::label("", &["dim-label"]));
        let bar = gtk::LevelBar::builder().min_value(0.0).max_value(100.0).css_classes(["plain"]).margin_top(8).build();
        for n in ["low", "high", "full"] {
            bar.remove_offset_value(Some(n));
        }
        let text = words(&[&free, &about]);
        text.append(&bar);
        hero(&base.group("", ""), &[ui::badge("drive-harddisk-symbolic", "storage", false).upcast_ref(), text.upcast_ref()], false, 18.0);
        let group = |title: &str, about: &str| {
            let g = base.group(title, about);
            let r = Rows::default();
            r.set(&g, vec![note_row("Looking…").upcast()]);
            (g, r)
        };
        let places = group("What takes the space", "");
        let junk = group("Clean up", "Safe to remove: the system makes these again when needed");
        let large = group("Large files", "Bigger than 100 MB, in your folders");
        let drives = group("Drives", "");
        let g = base.group("More", "");
        base.link(&g, "Disks", "Format, check and test drives", "drive-harddisk-symbolic", "gnome-disks");
        let me = Rc::new(StoragePage { base, free, about, bar, places, junk, large, drives, seen: RefCell::default(), known: RefCell::default() });
        me.every(5);
        me
    }

    /// After a change the files are counted again.
    fn change(self: &Rc<Self>, work: impl FnOnce() -> Res<()> + Send + 'static, ok: &str) {
        self.seen.replace(None);
        self.act(work, Some(ok.into()));
    }

    fn show_places(&self, s: &Scan, disk: &Disk) {
        let mine: f64 = s.places.iter().map(|p| p.size).sum();
        let mut rows = vec![];
        let mut add = |title: &str, about: &str, icon: &str, size: f64, path: Option<String>| {
            let r = row(title, about);
            r.add_prefix(&ui::image(icon));
            let bar = gtk::LevelBar::builder().min_value(0.0).max_value(100.0).value((100.0 * size / disk.used.max(1.0)).clamp(0.0, 100.0))
                .css_classes(["plain"]).width_request(ui::px(110.0)).valign(gtk::Align::Center).build();
            for n in ["low", "high", "full"] {
                bar.remove_offset_value(Some(n));
            }
            r.add_suffix(&bar);
            let l = ui::label(&sys::bytes(size), &["dim-label"]);
            (l.set_width_chars(8), l.set_xalign(1.0));
            r.add_suffix(&l);
            if let Some(p) = path {
                r.set_activatable(true);
                r.set_tooltip_text(Some("Open the folder"));
                let h = self.base.host.clone();
                r.connect_activated(move |_| h.launch(&["gio", "open", &p]));
            }
            rows.push(r.upcast());
        };
        add("System and apps", &format!("{} and everything installed", sys::os_name()), "computer-symbolic", (disk.used - mine).max(0.0), None);
        for p in s.places.iter().filter(|p| p.size >= 1e6) {
            add(&p.name, if p.path.is_empty() { "Settings and data your apps keep" } else { "" }, &p.icon, p.size, (!p.path.is_empty()).then(|| p.path.clone()));
        }
        self.places.1.set(&self.places.0, rows);
    }

    fn show_junk(self: &Rc<Self>, s: &Scan) {
        let mut rows: Vec<gtk::Widget> = vec![];
        for (kind, size) in s.junk.iter().filter(|j| j.1 >= 1e6) {
            let (title, about, ask, done) = match kind {
                Junk::Packages => ("Downloaded installers", "Setup files of apps that are already installed", "Your apps stay installed. You will be asked for your password or finger.", "Installers removed"),
                Junk::Trash => ("Trash", "Files you deleted", "These files are deleted forever. This can't be undone.", "Trash emptied"),
                Junk::Cache => ("App caches", "Temporary copies, not used since yesterday", "Apps make them again. The first start of a browser may be a little slower.", "Caches cleaned"),
                Junk::Logs => ("Old system logs", "The newest 100 MB stay", "You will be asked for your password or finger.", "Old logs removed"),
            };
            let r = row(title, about);
            r.add_suffix(&ui::label(&sys::bytes(*size), &["dim-label", "row-size"]));
            let b = ui::text_button(if *kind == Junk::Trash { "Empty" } else { "Clean" });
            let (me, kind, size) = (self.clone(), *kind, *size);
            b.connect_clicked(move |b| {
                let (p, b) = (me.clone(), b.clone());
                confirm(&me.base.host.win, &format!("Remove {} of {}?", sys::bytes(size), title.to_lowercase()), ask, "Remove", move || {
                    b.set_sensitive(false);
                    p.change(move || sys::clean(kind), done);
                });
            });
            r.add_suffix(&b);
            rows.push(r.upcast());
        }
        if rows.is_empty() {
            rows.push(note_row("Nothing to clean").upcast());
        }
        self.junk.1.set(&self.junk.0, rows);
    }

    fn show_large(self: &Rc<Self>, s: &Scan) {
        let mut rows: Vec<gtk::Widget> = vec![];
        for (size, path) in &s.large {
            let name = path.rsplit('/').next().unwrap_or(path).to_string();
            let folder = path[..path.len() - name.len()].trim_end_matches('/').to_string();
            let r = row(&name, &sys::tilde(&folder));
            (r.set_title_lines(1), r.set_subtitle_lines(1));
            r.add_suffix(&ui::label(&sys::bytes(*size), &["dim-label", "row-size"]));
            let open = ui::flat_button("folder-open-symbolic", "Open its folder");
            let h = self.base.host.clone();
            open.connect_clicked(move |_| h.launch(&["gio", "open", &folder]));
            r.add_suffix(&open);
            let del = ui::flat_button("user-trash-symbolic", "Move to the trash");
            let (me, path) = (self.clone(), path.clone());
            del.connect_clicked(move |_| {
                let (p, path) = (me.clone(), path.clone());
                confirm(&me.base.host.win, &format!("Move {name} to the trash?"), "You can still get it back from there. The space is free once you empty the trash.", "Move", move ||
                    p.change(move || sys::trash(&path), "Moved to the trash"));
            });
            r.add_suffix(&del);
            rows.push(r.upcast());
        }
        if rows.is_empty() {
            rows.push(note_row("No large files").upcast());
        }
        self.large.1.set(&self.large.0, rows);
    }

    fn show_drives(self: &Rc<Self>, all: &[Drive]) {
        let mut rows: Vec<gtk::Widget> = vec![];
        for d in all {
            let r = row(&d.name, &format!("{} · {}{}", sys::bytes(d.size), d.kind, if d.mounted.is_empty() { " · not open" } else { "" }));
            r.add_prefix(&ui::image(if d.removable { "drive-removable-media-symbolic" } else { "drive-harddisk-symbolic" }));
            let open = ui::text_button("Open");
            let (me, x) = (self.clone(), d.clone());
            open.connect_clicked(move |_| {
                let (x, h) = (x.clone(), me.base.host.clone());
                in_thread(move || sys::mount(&x), move |r| match r {
                    Ok(p) => h.launch(&["gio", "open", &p]),
                    Err(e) => h.toast(&e),
                });
            });
            r.add_suffix(&open);
            if d.removable {
                let eject = ui::flat_button("media-eject-symbolic", "Remove safely");
                let (me, x) = (self.clone(), d.clone());
                eject.connect_clicked(move |_| {
                    let x = x.clone();
                    me.act(move || sys::eject(&x), Some("Safe to unplug".into()));
                });
                r.add_suffix(&eject);
            }
            rows.push(r.upcast());
        }
        if rows.is_empty() {
            rows.push(note_row("USB sticks and other drives show up here").upcast());
        }
        self.drives.1.set(&self.drives.0, rows);
    }
}
