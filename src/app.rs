//! One program for the menus and the Settings window. It stays in the background after the first
//! start, so opening either only takes a message to it.
use crate::leave::{Leave, Way};
use crate::menu::MenuWindow;
use crate::core::in_thread;
use crate::{appearance, bar, theme, ui, update};
use crate::window::{SettingsWindow, PAGES};
use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

struct State {
    app: adw::Application,
    menu: OnceCell<Rc<MenuWindow>>,
    settings: OnceCell<Rc<SettingsWindow>>,
    leave: OnceCell<Rc<Leave>>,
}

impl State {
    fn settings(&self) -> &Rc<SettingsWindow> {
        self.settings.get_or_init(|| SettingsWindow::new(&self.app))
    }
    fn menu(self: &Rc<Self>) -> &Rc<MenuWindow> {
        self.menu.get_or_init(|| MenuWindow::new(&self.app, self.settings()))
    }
}

pub fn run() -> glib::ExitCode {
    let app = adw::Application::builder().application_id("io.github.amirmohammedi.Xettings").flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    let state = Rc::new(State { app: app.clone(), menu: OnceCell::new(), settings: OnceCell::new(), leave: OnceCell::new() });
    let hold = RefCell::new(None);
    app.connect_command_line(move |app, cl| {
        if hold.borrow().is_none() {
            hold.replace(Some(app.hold()));
            ui::load_css();
            ui::set_look(theme::theme_is_dark(), &theme::saved().accent);
            appearance::watch();
            glib::timeout_add_seconds_local(60, || {
                in_thread(theme::tick, |new| if let Some((dark, accent)) = new { ui::set_look(dark, &accent) });
                glib::ControlFlow::Continue
            });
            if let Some(d) = gtk::gdk::Display::default() {
                d.monitors().connect_items_changed(|_, _, _, _| {
                    let s = appearance::screens();
                    in_thread(move || theme::new_screens(&s), |_| {});
                });
            }
            let s = state.settings();
            bar::start(s.bt.clone(), &s.hs);
        }
        let args: Vec<String> = cl.arguments().iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        let has = |a: &str| args.iter().any(|x| x == a);
        if has("--ready") {
            state.menu().warm_up();
        } else if let Some(i) = args.iter().position(|a| a == "--leave") {
            let l = state.leave.get_or_init(|| Leave::new(&state.app));
            match args.get(i + 1).and_then(|a| Way::from_id(a)) { Some(w) => l.start(w), None => l.toggle() }
        } else if let Some(i) = args.iter().position(|a| a == "--menu") {
            state.menu().toggle(args.get(i + 1).map(|a| a.as_str()).unwrap_or("wifi"));
        } else if has("--wifi-menu") {
            state.menu().toggle("wifi");
        } else if has("--updated") {
            in_thread(update::tidy, |_| {});
            let s = state.settings();
            s.open(None);
            s.host.toast(concat!("Updated to Xettings ", env!("CARGO_PKG_VERSION")));
            state.menu().warm_up();
        } else {
            state.settings().open(args.first().map(|a| a.as_str()).filter(|a| PAGES.iter().any(|p| p.0 == *a)));
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}
