//! System: updates, details, and links to XFCE's own settings.
use crate::core::*;
use crate::news;
use crate::sys::{self, Disk, Res};
use crate::ui::{self, Stat};
use adw::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What stays the same until a restart.
#[derive(Clone)]
struct Fixed {
    model: String,
    os: String,
    details: [String; 4],
}

pub struct State {
    fixed: Fixed,
    mem: (f64, f64),
    disk: Disk,
    updates: Option<usize>,
    ticks: Vec<f64>,
    up: f64,
}

pub struct SystemPage {
    base: Base,
    model: gtk::Label,
    os: gtk::Label,
    cpu: Stat,
    mem: Stat,
    disk: Stat,
    updates: adw::ActionRow,
    firmware: adw::ActionRow,
    check: gtk::Button,
    get: gtk::Button,
    details: [adw::ActionRow; 4],
    found: Cell<bool>,
    ticks: RefCell<Vec<f64>>,
    fixed: RefCell<Option<Fixed>>,
}

impl Page for SystemPage {
    type State = State;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<State> + Send> {
        let known = self.fixed.borrow().clone();
        Box::new(move || Ok(State {
            fixed: known.unwrap_or_else(|| Fixed {
                model: sys::model(), os: sys::os_name(),
                details: [sys::processor(), sys::graphics(), sys::read("/proc/sys/kernel/osrelease"), sys::read("/sys/class/dmi/id/bios_version")] }),
            mem: sys::memory(), disk: sys::disk(), updates: sys::updates_ready(), ticks: sys::cpu_ticks(), up: sys::uptime_hours() }))
    }

    fn show(self: &Rc<Self>, s: State) {
        self.model.set_label(if s.fixed.model.is_empty() { "This computer" } else { &s.fixed.model });
        self.os.set_label(&format!("{} · on for {}", s.fixed.os, sys::nice_hours(s.up)));
        for (r, v) in self.details.iter().zip(&s.fixed.details) {
            r.set_subtitle(if v.is_empty() { "Unknown" } else { v });
        }
        self.fixed.replace(Some(s.fixed));
        self.get.set_visible(can_get());
        let threads = format!("{} threads", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1));
        let old = self.ticks.replace(s.ticks.clone());
        let d: Vec<f64> = s.ticks.iter().zip(&old).map(|(a, b)| a - b).collect();
        let sum: f64 = d.iter().sum();
        if d.len() > 4 && sum > 0.0 {
            let busy = 100.0 * (1.0 - (d[3] + d[4]) / sum);
            self.cpu.update(&format!("{busy:.0}%"), &threads, busy, false);
        } else {
            self.cpu.update("…", &threads, 0.0, false);
        }
        crate::home::show_storage(&self.mem, &self.disk, s.mem, &s.disk);
        self.updates.set_subtitle(&match s.updates {
            Some(0) => "No updates in the last check. Press Update to check again.".into(),
            Some(1) => "1 update ready".into(),
            Some(n) => format!("{n} updates ready"),
            None => sys::update_command().map_or("Press Update to choose the command for your system".into(), |c| format!("Runs {c}")),
        });
    }
}

fn task_manager() -> Option<&'static str> {
    ["resources", "xfce4-taskmanager"].into_iter().find(|p| sys::has(p))
}

fn can_get() -> bool {
    !sys::has("resources") && (sys::has("apt-get") || sys::is_arch())
}

impl SystemPage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let (model, os) = (ui::label("", &["big-title"]), ui::label("", &["dim-label"]));
        model.set_ellipsize(gtk::pango::EllipsizeMode::None);
        model.set_wrap(true);
        let icon = ui::badge("computer-symbolic", "system", false);
        icon.set_pixel_size(ui::px(32.0));
        hero(&base.group("", ""), &[icon.upcast_ref(), words(&[&model, &os]).upcast_ref()], false, 18.0);
        let flow = ui::grid(2, 3);
        let [cpu, mem, disk] = [("Processor", "applications-system-symbolic"), ("Memory", "computer-symbolic"), ("Storage", "drive-harddisk-symbolic")]
            .map(|(n, i)| {
                let s = Stat::new(n, i).plain();
                ui::put(&flow, &s.root);
                s
            });
        base.group("", "").add(&flow);
        // The newer one first; XFCE's own is on most systems.
        let get = ui::text_button("Get Resources");
        get.set_tooltip_text(Some("A newer task manager, with graphs and apps by name"));
        if task_manager().is_some() || can_get() {
            let tasks = row("Task manager", "See what uses your computer, and close stuck apps");
            tasks.add_prefix(&ui::badge("power-profile-performance-symbolic", "system", true));
            tasks.add_suffix(&get);
            let open = ui::text_button("Open");
            open.set_visible(task_manager().is_some());
            tasks.add_suffix(&open);
            let h = host.clone();
            open.connect_clicked(move |_| if let Some(p) = task_manager() { h.launch(&[p]) });
            base.group("", "").add(&tasks);
        }

        let g = base.group("Updates", "");
        let updates = row("System updates", "Your system and apps");
        updates.add_prefix(&ui::badge("software-update-available-symbolic", "wifi", true));
        let own = ui::flat_button("document-edit-symbolic", "Use your own update command");
        updates.add_suffix(&own);
        let update = ui::text_button("Update");
        updates.add_suffix(&update);
        g.add(&updates);
        let firmware = row("Firmware updates", "BIOS and device firmware");
        firmware.add_prefix(&ui::badge("computer-symbolic", "hotspot", true));
        let check = ui::text_button("Check");
        firmware.add_suffix(&check);
        firmware.set_visible(sys::has("fwupdmgr"));
        g.add(&firmware);

        let g = base.group("More settings", "");
        let flow = ui::grid(2, 2);
        for (title, tip, icon, program) in [
            ("Printers", "Add and manage printers", "printer-symbolic", "system-config-printer"),
            ("Appearance", "Theme, icons and fonts", "preferences-desktop-appearance-symbolic", "xfce4-appearance-settings"),
            ("Wallpaper", "Desktop background and icons", "preferences-desktop-wallpaper-symbolic", "xfdesktop-settings"),
            ("Notifications", "Where and how they show", "preferences-system-notifications-symbolic", "xfce4-notifyd-config"),
            ("Default apps", "Which app opens which file", "preferences-desktop-default-applications-symbolic", "xfce4-mime-settings"),
            ("All other settings", "XFCE's settings window", "preferences-system-symbolic", "xfce4-settings-manager"),
        ] {
            if sys::has(program) {
                let card = ui::link_card(title, icon, tip);
                let h = host.clone();
                card.connect_clicked(move |_| h.launch(&[program]));
                ui::put(&flow, &card);
                base.find(title, &card);
            }
        }
        g.add(&flow);
        let g = base.group("Details", "");
        let details = ["Processor", "Graphics", "Kernel", "BIOS version"].map(|t| info_row(&g, t));
        let g = base.group("About", "");
        let about = row(concat!("Xettings ", env!("CARGO_PKG_VERSION")), "Made by Amir Elcharif Mohammedi · MIT license");
        about.add_prefix(&ui::badge("help-about-symbolic", "system", true));
        let site = ui::text_button("GitHub");
        about.add_suffix(&site);
        g.add(&about);
        base.find("About Xettings", &about);
        let h = host.clone();
        site.connect_clicked(move |_| h.launch(&["xdg-open", env!("CARGO_PKG_REPOSITORY")]));
        let version = row("App updates", "Asks GitHub for a newer version");
        version.add_prefix(&ui::badge("software-update-available-symbolic", "wifi", true));
        let look = ui::text_button("Check");
        version.add_suffix(&look);
        g.add(&version);
        base.find("App updates", &version);
        let daily = Toggle::new(&g, "Look for new versions", "Once a day, when you open Settings");
        daily.set(sys::prefs().news);
        daily.connect(|on| {
            in_thread(move || sys::save_prefs(&sys::Prefs { news: on, ..sys::prefs() }), |_| news::look());
        });
        let (h, ready, busy) = (host.clone(), Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
        look.connect_clicked(move |b| {
            if ready.get() { return news::show(&h.win) }
            // Not switched off meanwhile: GTK would then ignore the next click until the mouse moves.
            if busy.replace(true) { return }
            version.set_subtitle("Checking…");
            let (b, version, ready, busy) = (b.clone(), version.clone(), ready.clone(), busy.clone());
            in_thread(news::ask, move |r| {
                busy.set(false);
                let new = r.as_ref().ok().and_then(|n| n.newest().map(String::from));
                ready.set(new.is_some());
                b.set_label(if new.is_some() { "What's new" } else { "Check" });
                version.set_subtitle(&match (&r, new) {
                    (_, Some(v)) => format!("Version {v} is available"),
                    (Err(e), _) => e.clone(),
                    _ => "You have the newest version".into(),
                });
                if let Ok(n) = r { news::set(n) }
            });
        });
        let me = Rc::new(SystemPage { base, model, os, cpu, mem, disk, updates, firmware, check, get, details, found: Cell::new(false),
                                      ticks: RefCell::default(), fixed: RefCell::default() });
        let p = me.clone();
        update.connect_clicked(move |_| match sys::update_command() {
            Some(c) => p.terminal(&c),
            None => p.choose(),
        });
        let p = me.clone();
        own.connect_clicked(move |_| p.choose());
        let p = me.clone();
        me.get.connect_clicked(move |_| p.terminal(if sys::is_arch() { "sudo pacman -S --needed resources" } else { "sudo apt install resources" }));
        let p = me.clone();
        me.check.connect_clicked(move |_| p.on_check());
        me.every(3);
        me
    }

    /// For systems we don't know, and for people who update in their own way.
    fn choose(self: &Rc<Self>) {
        let usual = sys::usual_update();
        let note = match usual {
            Some(u) => format!("The Update button runs this in a terminal. Leave it empty for the usual one: {}", gtk::glib::markup_escape_text(u)),
            None => "The Update button runs this in a terminal.".into(),
        };
        let me = self.clone();
        form(&self.base.host.win, "Update command", &note, &[Ask::Text("Command", &sys::prefs().update)], "Save",
             move |v| (usual.is_none() && v[0].trim().is_empty()).then(|| "Type a command first".into()),
             move |v| {
                 let (command, p) = (v[0].trim().to_string(), me.clone());
                 in_thread(move || sys::save_prefs(&sys::Prefs { update: command, ..sys::prefs() }), move |r| {
                     p.base.host.toast(r.as_ref().map_or_else(|e| e.as_str(), |_| "Saved"));
                     p.refresh();
                 });
             });
    }

    fn terminal(&self, command: &str) {
        if let Err(e) = sys::terminal(command) { self.base.host.toast(&e) }
    }

    fn on_check(self: &Rc<Self>) {
        if self.found.get() {
            return self.terminal("fwupdmgr update"); // the person reads what changes and confirms there
        }
        self.check.set_sensitive(false);
        self.firmware.set_subtitle("Checking…");
        let me = self.clone();
        in_thread(sys::firmware_check, move |r| {
            me.check.set_sensitive(true);
            let (names, unplugged, error) = match r {
                Ok((n, u)) => (n, u, None),
                Err(e) => (vec![], false, Some(e)),
            };
            me.found.set(!names.is_empty());
            me.check.set_label(if names.is_empty() { "Check" } else { "Install" });
            let mut text = match error {
                Some(e) => e,
                None if names.is_empty() => "Everything is up to date".into(),
                None => format!("Available: {}", names.join(", ")),
            };
            if unplugged {
                // fwupd hides these updates on battery.
                text += if names.is_empty() { ". Plug in the charger and check again to include the BIOS." } else { ". Plug in the charger before installing." };
            }
            me.firmware.set_subtitle(&text);
        });
    }
}
