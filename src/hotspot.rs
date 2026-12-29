//! Hotspot page.
use crate::core::*;
use crate::sys::{self, HsOptions, Prefs, Res};
use crate::ui;
use adw::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const OFF: [(i64, &str); 5] = [(0, "Never"), (5, "After 5 minutes"), (15, "After 15 minutes"), (30, "After 30 minutes"), (60, "After 1 hour")];
const BANDS: [&str; 3] = ["auto", "bg", "a"];

#[derive(Clone, Copy, PartialEq)]
enum Setting { Login, AutoOff, Network }

pub struct HotspotPage {
    base: Base,
    power: Toggle,
    spin: adw::Spinner,
    details: adw::PreferencesGroup,
    name: adw::EntryRow,
    psk: adw::PasswordEntryRow,
    qr_group: adw::PreferencesGroup,
    qr: gtk::Picture,
    clients: adw::PreferencesGroup,
    rows: Rows,
    drawn: RefCell<Option<Vec<(String, String)>>>,
    settings: adw::PreferencesGroup,
    band: Combo,
    security: Combo,
    autooff: Combo,
    hidden: Toggle,
    isolate: Toggle,
    login: Toggle,
    working: Cell<bool>,
    loaded: Cell<bool>,
    done: RefCell<Vec<Rc<dyn Fn()>>>,
}

impl Page for HotspotPage {
    type State = (bool, bool, Vec<(String, String)>);
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<Self::State> + Send> {
        Box::new(|| {
            if !sys::has_wifi() {
                return Ok((false, false, vec![]));
            }
            let on = sys::hotspot_active()?;
            Ok((true, on, if on { sys::hotspot_clients() } else { vec![] }))
        })
    }
    fn show(self: &Rc<Self>, (has_wifi, on, clients): Self::State) {
        if self.working.get() {
            return;
        }
        if !has_wifi {
            self.power.set(false);
            self.power.row.set_subtitle("No Wi-Fi card found");
            self.power.row.set_sensitive(false);
            self.details.set_sensitive(false);
            self.settings.set_sensitive(false);
            self.qr_group.set_visible(false);
            self.clients.set_visible(false);
            return;
        }
        self.power.row.set_subtitle("Share this computer's internet over Wi-Fi");
        self.power.row.set_sensitive(true);
        self.details.set_sensitive(true);
        self.settings.set_sensitive(true);
        if !self.loaded.replace(true) {
            self.load();
        }
        self.power.set(on);
        if on {
            let (sent, got) = sys::hotspot_usage();
            self.clients.set_description(Some(&format!("Downloaded {} · uploaded {}", glib::format_size(sent), glib::format_size(got))));
        }
        self.qr_group.set_visible(on);
        self.clients.set_visible(on);
        if self.drawn.borrow().as_ref() != Some(&clients) {
            let mut rows: Vec<gtk::Widget> = clients.iter().map(|(mac, ip)| row(if ip.is_empty() { "Joining…" } else { ip }, mac).upcast()).collect();
            if rows.is_empty() {
                rows.push(note_row("Nobody has joined yet").upcast());
            }
            self.rows.set(&self.clients, rows);
            self.drawn.replace(Some(clients));
        }
    }
}

impl HotspotPage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let power = Toggle::new(&base.group("", ""), "Hotspot", "Share this computer's internet over Wi-Fi").top("network-wireless-hotspot-symbolic", "hotspot");
        let spin = adw::Spinner::new();
        spin.set_visible(false);
        power.row.add_suffix(&spin);
        let details = base.group("Network details", "");
        let name = adw::EntryRow::builder().title("Name").show_apply_button(true).build();
        let psk = adw::PasswordEntryRow::builder().title("Password").show_apply_button(true).build();
        details.add(&name);
        details.add(&psk);
        let copy = ui::flat_button("edit-copy-symbolic", "Copy password");
        psk.add_suffix(&copy);
        let qr_group = base.group("Scan to join", "Point your phone's camera at this code");
        let qr = gtk::Picture::builder().height_request(230).can_shrink(true).content_fit(gtk::ContentFit::Contain)
            .alternative_text("QR code to join the hotspot").build();
        qr_group.add(&qr);
        let clients = base.group("Connected devices", "");
        qr_group.set_visible(false);
        clients.set_visible(false);
        let s = base.group("Settings", "");
        let band = Combo::new(&s, "Band", "While you're on Wi-Fi, the hotspot uses the same band", &["Automatic", "2.4 GHz (longer range)", "5 GHz (faster)"]);
        let security = Combo::new(&s, "Security", "WPA3 is stronger, but older devices can't join", &["WPA2 (all devices)", "WPA3 only"]);
        let autooff = Combo::new(&s, "Turn off when unused", "Saves battery when nobody is connected", &OFF.map(|x| x.1));
        let hidden = Toggle::new(&s, "Hide network name", "Others must type the name to join");
        let isolate = Toggle::new(&s, "Keep devices apart", "Connected devices can't reach each other");
        let login = Toggle::new(&s, "Start at login", "Turn the hotspot on when you log in");
        let me = Rc::new(HotspotPage { base, power, spin, details, name, psk, qr_group, qr, clients, rows: Rows::default(), drawn: RefCell::default(), settings: s,
                                       band, security, autooff, hidden, isolate, login, working: Cell::new(false), loaded: Cell::new(false), done: RefCell::default() });
        let p = me.clone();
        me.power.connect(move |on| p.switch(on));
        for (c, what) in [(&me.band, Setting::Network), (&me.security, Setting::Network), (&me.autooff, Setting::AutoOff)] {
            let p = me.clone();
            c.connect(move |_| p.save(what));
        }
        for (t, what) in [(&me.hidden, Setting::Network), (&me.isolate, Setting::Network), (&me.login, Setting::Login)] {
            let p = me.clone();
            t.connect(move |_| p.save(what));
        }
        let p = me.clone();
        me.name.connect_apply(move |_| p.save_details());
        let p = me.clone();
        me.psk.connect_apply(move |_| p.save_details());
        let p = me.clone();
        copy.connect_clicked(move |b| {
            b.clipboard().set_text(&p.psk.text());
            p.base.host.toast("Password copied");
        });
        me.every(4);
        me
    }

    /// Called after each switch, for the Home page and the menu.
    pub fn on_done(&self, f: impl Fn() + 'static) {
        self.done.borrow_mut().push(Rc::new(f));
    }

    pub fn working(&self) -> bool {
        self.working.get()
    }

    fn load(self: &Rc<Self>) {
        let me = self.clone();
        in_thread(sys::hotspot_load, move |r| {
            let h = match r {
                Ok(h) => h,
                Err(e) => return me.base.host.toast(&e),
            };
            me.name.set_text(&h.ssid);
            me.psk.set_text(&h.psk);
            // Setting the text by hand would otherwise offer to apply it.
            for apply in [me.name.upcast_ref::<adw::EntryRow>(), me.psk.upcast_ref()] {
                apply.set_show_apply_button(false);
                apply.set_show_apply_button(true);
            }
            me.hidden.set(h.options.hidden);
            me.isolate.set(h.options.isolate);
            me.security.set(Some(h.options.wpa3 as usize));
            me.band.set(Some(BANDS.iter().position(|b| *b == h.prefs.band).unwrap_or(0)));
            me.autooff.set(Some(OFF.iter().position(|o| o.0 == h.prefs.autooff).unwrap_or(0)));
            me.login.set(h.login);
            me.qr.set_paintable(qr_texture(&sys::wifi_qr_text(&h.ssid, &h.psk, h.options.hidden)).as_ref());
        });
    }

    /// Do something slow with the page locked.
    fn work(self: &Rc<Self>, work: impl FnOnce() -> Res<()> + Send + 'static, ok: &'static str, then: impl FnOnce(&Rc<Self>) + 'static) {
        self.set_working(true);
        let me = self.clone();
        self.act_then(work, Some(ok.into()), move |_| {
            me.set_working(false);
            then(&me);
        });
    }

    fn set_working(&self, w: bool) {
        self.working.set(w);
        self.spin.set_visible(w);
        self.power.row.set_sensitive(!w);
        self.details.set_sensitive(!w);
        self.settings.set_sensitive(!w);
    }

    pub fn switch(self: &Rc<Self>, on: bool) {
        if self.working.get() {
            return;
        }
        self.power.set(on);
        self.work(move || if on { sys::hotspot_on() } else { sys::hotspot_off() }, if on { "Hotspot is on" } else { "Hotspot is off" }, |me| {
            let all = me.done.borrow().clone();
            all.iter().for_each(|f| f());
        });
    }

    fn save(self: &Rc<Self>, what: Setting) {
        if self.working.get() {
            return;
        }
        let options = HsOptions { hidden: self.hidden.get(), isolate: self.isolate.get(), wpa3: self.security.get() == 1 };
        let prefs = Prefs { band: BANDS[self.band.get().min(2)].into(), autooff: OFF[self.autooff.get().min(4)].0, ..sys::prefs() };
        let login = self.login.get();
        self.work(move || {
            sys::save_prefs(&prefs)?;
            match what {
                Setting::Login => sys::set_autostart(login),
                Setting::AutoOff => if sys::hotspot_active()? { sys::autooff_start() } else { Ok(()) },
                Setting::Network => sys::hotspot_set_options(options).and_then(|_| sys::hotspot_restart()),
            }
        }, "Saved", |me| me.load());
    }

    fn save_details(self: &Rc<Self>) {
        let (ssid, psk) = (self.name.text().to_string(), self.psk.text().to_string());
        if let Some(problem) = sys::check_details(&ssid, &psk) {
            return self.base.host.toast(problem);
        }
        self.work(move || sys::hotspot_set(&ssid, &psk).and_then(|_| sys::hotspot_restart()), "Saved", |me| me.load());
    }
}

/// The menu in the top bar. The page does the switching.
pub struct HotspotMenu {
    base: Base,
    head: Head,
    hs: Rc<HotspotPage>,
    join: adw::PreferencesGroup,
    qr: gtk::Picture,
    drawn: RefCell<String>,
    name: adw::ActionRow,
    psk: adw::ActionRow,
    text: Rc<RefCell<String>>,
    used: adw::ActionRow,
}

impl Page for HotspotMenu {
    type State = Option<(bool, usize, sys::Hotspot)>;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<Self::State> + Send> {
        Box::new(|| {
            if !sys::has_wifi() {
                return Ok(None);
            }
            let on = sys::hotspot_active()?;
            Ok(Some((on, if on { sys::hotspot_clients().len() } else { 0 }, sys::hotspot_load()?)))
        })
    }
    fn show(self: &Rc<Self>, state: Self::State) {
        if self.hs.working() {
            return;
        }
        let Some((on, clients, h)) = state else {
            self.head.set(false, false, "No Wi-Fi card found");
            self.join.set_visible(false);
            self.used.set_visible(false);
            return;
        };
        let people = match clients { 0 => "On · nobody has joined yet".into(), 1 => "On · 1 device".into(), n => format!("On · {n} devices") };
        self.head.set(on, true, if on { &people } else { "Off" });
        self.join.set_visible(on);
        self.used.set_visible(on);
        if on {
            let (sent, got) = sys::hotspot_usage();
            self.used.set_subtitle(&format!("{} down · {} up", glib::format_size(sent), glib::format_size(got)));
        }
        self.name.set_subtitle(&h.ssid);
        self.psk.set_subtitle(&"•".repeat(h.psk.chars().count()));
        let code = sys::wifi_qr_text(&h.ssid, &h.psk, h.options.hidden);
        if *self.drawn.borrow() != code {
            self.qr.set_paintable(qr_texture(&code).as_ref());
            self.drawn.replace(code);
        }
        self.text.replace(h.psk);
    }
}

impl HotspotMenu {
    pub fn new(host: &Rc<Host>, head: Head, hs: &Rc<HotspotPage>) -> Rc<Self> {
        let base = Base::new(host);
        let join = base.group("", "");
        let qr = gtk::Picture::builder().height_request(ui::px(130.0)).can_shrink(true).content_fit(gtk::ContentFit::Contain)
            .tooltip_text("Point your phone's camera at this code to join").alternative_text("QR code to join the hotspot").build();
        join.add(&qr);
        join.set_visible(false);
        let g = base.group("", "");
        let (name, psk, used) = (info_row(&g, "Name"), info_row(&g, "Password"), info_row(&g, "Data used"));
        psk.set_subtitle_selectable(false);
        let copy = ui::flat_button("edit-copy-symbolic", "Copy password");
        psk.add_suffix(&copy);
        let text: Rc<RefCell<String>> = Rc::default();
        let (t, h) = (text.clone(), host.clone());
        copy.connect_clicked(move |b| {
            b.clipboard().set_text(&t.borrow());
            h.toast("Password copied");
        });
        let me = Rc::new(HotspotMenu { base, head, hs: hs.clone(), join, qr, drawn: RefCell::default(), name, psk, text, used });
        let m = me.clone();
        me.head.connect(move |on| {
            m.head.set(on, false, if on { "Turning on…" } else { "Turning off…" });
            m.hs.switch(on);
        });
        let m = me.clone();
        hs.on_done(move || m.refresh());
        me.every(4);
        me
    }
}

fn qr_texture(text: &str) -> Option<gdk::Texture> {
    let code = qrcode::QrCode::new(text).ok()?;
    let (n, k, edge) = (code.width(), 8, 3);
    let (dots, size) = (code.to_colors(), (n + 2 * edge) * k);
    let mut data = vec![255u8; size * size * 3];
    for (i, _) in dots.iter().enumerate().filter(|(_, c)| **c == qrcode::Color::Dark) {
        let (x, y) = ((i % n + edge) * k, (i / n + edge) * k);
        for line in y..y + k {
            data[(line * size + x) * 3..(line * size + x + k) * 3].fill(0);
        }
    }
    Some(gdk::MemoryTexture::new(size as i32, size as i32, gdk::MemoryFormat::R8g8b8, &glib::Bytes::from_owned(data), size * 3).upcast())
}
