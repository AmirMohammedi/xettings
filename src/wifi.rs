//! The networks list, used by the Wi-Fi page and by the menu in the top bar.
use crate::core::*;
use crate::sys::{self, Kind, Net, Res, Wifi};
use crate::ui;
use adw::prelude::*;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Only on the full page.
struct Full {
    power: Toggle,
    live: adw::PreferencesGroup,
    chart: ui::LineChart,
    legend: [gtk::Label; 2],
    samples: RefCell<Vec<(f64, f64, f64)>>,
    last: Cell<Option<(Instant, f64, f64)>>,
    now: adw::PreferencesGroup,
    speed: adw::ActionRow,
    ip: adw::ActionRow,
    dns: adw::ActionRow,
    auto: Toggle,
    metered: Toggle,
    hidden: adw::ActionRow,
}

/// Only in the menu.
struct Menu {
    power: gtk::Switch,
    quiet: Rc<Cell<bool>>,
    again: gtk::Button,
    info: gtk::Label,
    off: adw::PreferencesGroup,
    off_text: gtk::Label,
    vpn: adw::PreferencesGroup,
    vpn_rows: Rows,
    vpn_drawn: RefCell<Vec<(String, String, bool)>>,
}

pub struct WifiPage {
    base: Base,
    nets: adw::PreferencesGroup,
    rows: Rows,
    drawn: RefCell<Option<String>>,
    joining: RefCell<Option<String>>,
    asking: RefCell<Option<String>>,
    entry: RefCell<Option<adw::PasswordEntryRow>>,
    last: RefCell<Option<Rc<Wifi>>>,
    searched: Cell<Option<Instant>>,
    full: Option<Full>,
    menu: Option<Menu>,
}

impl Page for WifiPage {
    type State = Wifi;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<Wifi> + Send> {
        let details = self.full.is_some();
        Box::new(move || sys::wifi_state(details))
    }
    fn show(self: &Rc<Self>, s: Wifi) {
        let old = self.searched.get().is_none_or(|t| t.elapsed() > Duration::from_secs(15));
        if s.on && s.dev.is_some() && old && self.base.host.showing(&self.base.page) {
            self.searched.set(Some(Instant::now()));
            in_thread(sys::wifi_rescan, |_| {});
        }
        self.last.replace(Some(Rc::new(s)));
        self.draw();
    }
}

impl WifiPage {
    /// The page of the Settings app.
    pub fn page(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let power = Toggle::new(&base.group("", ""), "Wi-Fi", "").top("network-wireless-symbolic", "wifi");
        let live = base.group("Internet speed right now", "");
        let chart = ui::LineChart::new(130.0);
        let keys = ui::hbox(ui::px(20.0));
        let legend = [("Download", ui::BLUE), ("Upload", ui::ORANGE)].map(|(n, c)| {
            let (b, value) = ui::legend(n, c);
            keys.append(&b);
            value
        });
        hero(&live, &[keys.upcast_ref(), chart.area.upcast_ref()], true, 12.0);
        let now = base.group("Connection", "");
        let (speed, ip, dns) = (info_row(&now, "Link speed"), info_row(&now, "Address"), info_row(&now, "DNS servers"));
        let auto = Toggle::new(&now, "Connect automatically", "When this network is in range");
        let metered = Toggle::new(&now, "Metered connection", "Apps can use less data on this network");
        let nets = base.group("Networks", "");
        let again = ui::flat_button("view-refresh-symbolic", "Search again");
        nets.set_header_suffix(Some(&again));
        for g in [&live, &now, &nets] {
            g.set_visible(false);
        }
        let more = base.group("More", "");
        let hidden = row("Hidden network", "Join by typing its name");
        hidden.set_activatable(true);
        hidden.add_prefix(&ui::image("list-add-symbolic"));
        more.add(&hidden);
        base.link(&more, "Advanced network settings", "VPN, wired, fixed address, proxy", "preferences-system-network-symbolic", "nm-connection-editor");
        let full = Full { power, live, chart, legend, samples: RefCell::default(), last: Cell::new(None), now, speed, ip, dns, auto, metered, hidden: hidden.clone() };
        let me = Self::make(base, nets, Some(full), None);
        let f = me.full.as_ref().unwrap();
        let p = me.clone();
        f.power.connect(move |on| p.set_power(on));
        let p = me.clone();
        f.auto.connect(move |on| p.modify("connection.autoconnect", if on { "yes" } else { "no" }));
        let p = me.clone();
        f.metered.connect(move |on| p.modify("connection.metered", if on { "yes" } else { "unknown" }));
        let p = me.clone();
        again.connect_clicked(move |b| p.search(b));
        let p = me.clone();
        hidden.connect_activated(move |_| p.ask_hidden());
        let p = me.clone();
        glib::timeout_add_seconds_local(1, move || { p.sample(); glib::ControlFlow::Continue });
        me.every(5);
        me
    }

    /// The small form, for the menu.
    pub fn menu(host: &Rc<Host>, power: gtk::Switch, again: gtk::Button, info: gtk::Label) -> Rc<Self> {
        let base = Base::new(host);
        let nets = base.group("", "");
        let vpn = base.group("VPN", "");
        vpn.set_visible(false);
        let off = base.group("", "");
        off.set_visible(false);
        let off_text = gtk::Label::builder().css_classes(["dim-label"]).margin_top(40).margin_bottom(40).build();
        off.add(&off_text);
        let quiet: Rc<Cell<bool>> = Rc::default();
        let m = Menu { power, quiet: quiet.clone(), again, info, off, off_text, vpn, vpn_rows: Rows::default(), vpn_drawn: RefCell::default() };
        let me = Self::make(base, nets, None, Some(m));
        let p = me.clone();
        me.menu.as_ref().unwrap().power.connect_active_notify(move |w| if !quiet.get() { p.set_power(w.is_active()) });
        let p = me.clone();
        me.menu.as_ref().unwrap().again.connect_clicked(move |b| p.search(b));
        me.every(4);
        me
    }

    /// The button turns into a spinner until the search is over.
    fn search(self: &Rc<Self>, b: &gtk::Button) {
        if !b.can_target() {
            return; // still searching
        }
        b.set_can_target(false); // not greyed out, or the spinner would hardly show
        b.set_child(Some(&adw::Spinner::new()));
        self.searched.set(Some(Instant::now()));
        let (me, b) = (self.clone(), b.clone());
        in_thread(sys::wifi_search, move |_| {
            b.set_icon_name("view-refresh-symbolic");
            b.set_can_target(true);
            me.refresh();
        });
    }

    fn make(base: Base, nets: adw::PreferencesGroup, full: Option<Full>, menu: Option<Menu>) -> Rc<Self> {
        Rc::new(WifiPage { base, nets, rows: Rows::default(), drawn: RefCell::default(), joining: RefCell::default(), asking: RefCell::default(),
                           entry: RefCell::default(), last: RefCell::default(), searched: Cell::new(None), full, menu })
    }

    /// Like act, and the icon in the top bar follows at once.
    fn change(self: &Rc<Self>, work: impl FnOnce() -> Res<()> + Send + 'static, ok: Option<String>, then: impl FnOnce(bool) + 'static) {
        self.act_then(work, ok, move |good| {
            then(good);
            in_thread(|| crate::bar::refresh("wifi-status"), |_| {});
        });
    }

    fn set_power(self: &Rc<Self>, on: bool) {
        self.asking.replace(None);
        self.change(move || sys::sh(&["nmcli", "radio", "wifi", if on { "on" } else { "off" }]).map(|_| ()), None, |_| {});
    }

    fn uuid(&self) -> Option<String> {
        self.last.borrow().as_ref()?.now.as_ref().map(|n| n.uuid.clone())
    }

    fn modify(self: &Rc<Self>, key: &'static str, value: &'static str) {
        if let Some(u) = self.uuid() {
            self.act(move || sys::sh(&["nmcli", "con", "modify", &u, key, value]).map(|_| ()), Some("Saved".into()));
        }
    }

    /// Forget a half-typed password when the menu closes.
    pub fn reset(self: &Rc<Self>) {
        if self.asking.take().is_some() {
            self.entry.replace(None);
            self.draw();
        }
    }

    fn draw(self: &Rc<Self>) {
        let Some(s) = self.last.borrow().clone() else { return };
        let ready = s.on && s.dev.is_some();
        let used = s.nets.iter().find(|n| n.used);
        let status = match used {
            _ if s.dev.is_none() => "No Wi-Fi card found".into(),
            _ if !s.on => "Off".into(),
            Some(n) => format!("Connected to {}", n.ssid),
            None => "Not connected".to_string(),
        };
        if let Some(f) = &self.full {
            f.power.row.set_sensitive(s.dev.is_some());
            f.power.set(s.dev.is_some() && s.on);
            f.power.row.set_subtitle(&status);
            f.hidden.set_sensitive(s.dev.is_some());
            f.live.set_visible(s.now.is_some());
            f.now.set_visible(s.now.is_some());
            if let Some(n) = &s.now {
                for (r, v) in [(&f.speed, &n.speed), (&f.ip, &n.ip), (&f.dns, &n.dns)] {
                    r.set_subtitle(if v.is_empty() { "None" } else { v });
                }
                f.auto.set(n.auto);
                f.metered.set(n.metered);
            }
        }
        if let Some(m) = &self.menu {
            m.quiet.set(true);
            m.power.set_active(s.dev.is_some() && s.on);
            m.power.set_sensitive(s.dev.is_some());
            m.quiet.set(false);
            m.again.set_visible(ready);
            m.info.set_label(&status);
            m.off_text.set_label(if s.dev.is_none() { "No Wi-Fi card found" } else { "Wi-Fi is off" });
            m.off.set_visible(!ready);
            self.draw_vpn(m, &s);
        }
        self.nets.set_visible(ready);
        self.draw_nets(&s);
    }

    fn draw_nets(self: &Rc<Self>, s: &Wifi) {
        let (joining, asking) = (self.joining.borrow().clone(), self.asking.borrow().clone());
        let mut nets: Vec<(&Net, &[String])> = s.nets.iter().map(|n| (n, s.saved.get(&n.ssid).map(|v| v.as_slice()).unwrap_or(&[]))).collect();
        // Steady order: small changes of the signal don't move a network under the pointer.
        nets.sort_by_key(|(n, saved)| (!n.used, saved.is_empty(), -(n.signal / 25).min(3), n.ssid.clone()));
        let key = format!("{:?}{joining:?}{asking:?}", nets.iter().map(|(n, v)| (&n.ssid, n.used, (n.signal / 25).min(3), n.band, &n.sec, v.len())).collect::<Vec<_>>());
        if self.drawn.borrow().as_ref() == Some(&key) {
            return;
        }
        // Don't take away the field while a password is being typed.
        let typing = self.entry.borrow().as_ref().is_some_and(|e| !e.text().is_empty());
        if typing && asking.is_some() && joining.is_none() {
            return;
        }
        self.entry.replace(None);
        let mut rows: Vec<gtk::Widget> = vec![];
        for (n, saved) in nets {
            self.net_rows(n, saved, joining.as_ref() == Some(&n.ssid), asking.as_ref() == Some(&n.ssid), &mut rows);
        }
        if rows.is_empty() {
            rows.push(note_row("Searching…").upcast());
        }
        self.rows.set(&self.nets, rows);
        self.drawn.replace(Some(key));
        let entry = self.entry.borrow().clone();
        if let Some(e) = entry {
            glib::idle_add_local_once(move || { e.grab_focus(); });
        }
    }

    fn net_rows(self: &Rc<Self>, n: &Net, saved: &[String], joining: bool, asking: bool, out: &mut Vec<gtk::Widget>) {
        let kind = sys::security_kind(&n.sec);
        let mut bits = vec![];
        if joining {
            bits.push("Connecting…".to_string());
        } else if n.used {
            bits.push("Connected".into());
        } else if !saved.is_empty() {
            bits.push("Saved".into());
        }
        bits.push(n.band.into());
        if kind == Kind::Open {
            bits.push("Not encrypted".into());
        } else if self.full.is_some() {
            bits.push(n.sec.replace(' ', "/"));
        }
        let r = row(&n.ssid, &bits.join(" · "));
        r.set_title_lines(1);
        let level = ["weak", "ok", "good", "excellent"][(n.signal / 25).clamp(0, 3) as usize];
        r.add_prefix(&ui::badge(&format!("network-wireless-signal-{level}-symbolic"), if n.used { "wifi" } else { "off" }, true));
        out.push(r.clone().upcast());
        if joining {
            r.add_suffix(&adw::Spinner::new());
            return;
        }
        if n.used {
            let b = ui::text_button("Disconnect");
            let me = self.clone();
            b.connect_clicked(move |_| if let Some(u) = me.uuid() {
                me.change(move || sys::sh(&["nmcli", "con", "down", &u]).map(|_| ()), None, |_| {});
            });
            r.add_suffix(&b);
        } else {
            if kind != Kind::Open && saved.is_empty() {
                let lock = ui::image("system-lock-screen-symbolic");
                lock.set_opacity(0.45);
                lock.set_tooltip_text(Some("Needs a password"));
                r.add_suffix(&lock);
            }
            r.set_activatable(true);
            let (me, n, saved) = (self.clone(), n.clone(), saved.to_vec());
            r.connect_activated(move |_| me.pick(&n, &saved, kind));
        }
        if self.full.is_some() && !saved.is_empty() {
            let f = ui::flat_button("user-trash-symbolic", "Forget this network");
            let (me, ssid, saved) = (self.clone(), n.ssid.clone(), saved.to_vec());
            f.connect_clicked(move |_| {
                let (me, saved) = (me.clone(), saved.clone());
                let host = me.base.host.clone();
                confirm(&host.win, "Forget this network?", &format!("You'll need the password to join {ssid} again."), "Forget", move || {
                    me.change(move || {
                        let mut cmd = vec!["nmcli", "con", "delete"];
                        cmd.extend(saved.iter().map(|s| s.as_str()));
                        sys::sh(&cmd).map(|_| ())
                    }, Some("Network forgotten".into()), |_| {});
                });
            });
            r.add_suffix(&f);
        }
        if asking {
            out.push(self.password_row(n, kind).upcast());
        }
    }

    fn password_row(self: &Rc<Self>, n: &Net, kind: Kind) -> adw::PasswordEntryRow {
        let e = adw::PasswordEntryRow::builder().title("Password").build();
        let go = ui::text_button("Connect");
        go.add_css_class("suggested-action");
        go.set_sensitive(false);
        e.add_suffix(&go);
        let g = go.clone();
        e.connect_changed(move |e| g.set_sensitive(sys::password_ok(kind, &e.text())));
        let (me, n, weak) = (self.clone(), n.clone(), e.downgrade());
        let join = Rc::new(move || {
            let Some(p) = weak.upgrade().map(|e| e.text().to_string()).filter(|p| sys::password_ok(kind, p)) else { return };
            me.asking.replace(None);
            me.entry.replace(None);
            let (ssid, path) = (n.ssid.clone(), n.path.clone());
            me.start_join(&n.ssid, move || sys::wifi_add(&ssid, Some(&p), kind, &path, false));
        });
        let j = join.clone();
        e.connect_entry_activated(move |_| j());
        go.connect_clicked(move |_| join());
        self.entry.replace(Some(e.clone()));
        e
    }

    fn pick(self: &Rc<Self>, n: &Net, saved: &[String], kind: Kind) {
        if self.joining.borrow().is_some() {
            return;
        }
        let ssid = n.ssid.clone();
        let was = self.asking.take();
        self.entry.replace(None);
        if !saved.is_empty() {
            let saved = saved.to_vec();
            return self.start_join(&n.ssid, move || sys::wifi_up(&ssid, &saved));
        }
        match kind {
            Kind::Open => {
                let path = n.path.clone();
                return self.start_join(&n.ssid, move || sys::wifi_add(&ssid, None, kind, &path, false));
            }
            Kind::Work => {
                self.base.host.toast("This network needs a username. Add it in the window that opens.");
                self.base.host.launch(&["nm-connection-editor", "--create", "--type=802-11-wireless"]);
            }
            Kind::Old => self.base.host.toast("This network uses old, unsafe WEP security, so it isn't supported here."),
            Kind::Psk | Kind::Sae => {
                self.asking.replace((was.as_ref() != Some(&ssid)).then_some(ssid));
            }
        }
        self.draw();
    }

    fn start_join(self: &Rc<Self>, ssid: &str, work: impl FnOnce() -> Res<()> + Send + 'static) {
        self.joining.replace(Some(ssid.into()));
        let me = self.clone();
        self.change(work, Some(format!("Connected to {ssid}")), move |_| {
            me.joining.replace(None);
            me.draw();
        });
        self.draw();
    }

    fn ask_hidden(self: &Rc<Self>) {
        let d = adw::AlertDialog::new(Some("Join a hidden network"), Some("Leave the password empty if there is none."));
        let g = adw::PreferencesGroup::new();
        let name = adw::EntryRow::builder().title("Network name").build();
        let psk = adw::PasswordEntryRow::builder().title("Password").activates_default(true).build();
        g.add(&name);
        g.add(&psk);
        d.set_extra_child(Some(&g));
        d.add_responses(&[("no", "Cancel"), ("yes", "Connect")]);
        d.set_response_appearance("yes", adw::ResponseAppearance::Suggested);
        d.set_default_response(Some("yes"));
        d.set_response_enabled("yes", false);
        let (n, p, w) = (name.clone(), psk.clone(), d.downgrade());
        let check = Rc::new(move || if let Some(d) = w.upgrade() {
            d.set_response_enabled("yes", !n.text().is_empty() && (p.text().is_empty() || sys::password_ok(Kind::Psk, &p.text())));
        });
        let c = check.clone();
        name.connect_changed(move |_| c());
        psk.connect_changed(move |_| check());
        let (me, n) = (self.clone(), name.clone());
        d.connect_response(Some("yes"), move |_, _| {
            let (ssid, p) = (n.text().to_string(), psk.text().to_string());
            let s = ssid.clone();
            me.start_join(&ssid, move || sys::wifi_add(&s, Some(p.as_str()).filter(|p| !p.is_empty()), Kind::Psk, "/", true));
        });
        d.present(Some(&self.base.host.win));
        name.grab_focus();
    }

    fn draw_vpn(self: &Rc<Self>, m: &Menu, s: &Wifi) {
        m.vpn.set_visible(!s.vpn.is_empty());
        if *m.vpn_drawn.borrow() == s.vpn {
            return;
        }
        m.vpn_drawn.replace(s.vpn.clone());
        m.vpn_rows.set(&m.vpn, s.vpn.iter().map(|(uuid, name, on)| {
            let r = adw::SwitchRow::builder().use_markup(false).active(*on).build();
            r.set_title(name);
            let (me, u) = (self.clone(), uuid.clone());
            r.connect_active_notify(move |r| {
                let (u, on) = (u.clone(), r.is_active());
                // Drawn again afterwards, so a failed switch goes back.
                me.menu.as_ref().unwrap().vpn_drawn.replace(vec![]);
                me.change(move || sys::sh(&["nmcli", "--wait", "30", "con", if on { "up" } else { "down" }, &u]).map(|_| ()), None, |_| {});
            });
            r.upcast()
        }).collect());
    }

    /// One point a second while the page is open, for the last minute.
    fn sample(&self) {
        let Some(f) = &self.full else { return };
        let dev = self.last.borrow().as_ref().filter(|s| s.now.is_some()).and_then(|s| s.dev.clone());
        let Some(dev) = dev.filter(|_| self.base.host.showing(&self.base.page)) else {
            f.samples.borrow_mut().clear();
            return f.last.set(None);
        };
        let get = |n: &str| sys::read(format!("/sys/class/net/{dev}/statistics/{n}")).parse::<f64>().unwrap_or(0.0);
        let (t, down, up) = (Instant::now(), get("rx_bytes"), get("tx_bytes"));
        let now = glib::monotonic_time() as f64 / 1e6;
        if let Some((t0, d0, u0)) = f.last.replace(Some((t, down, up))) {
            let dt = (t - t0).as_secs_f64().max(0.01);
            let mut s = f.samples.borrow_mut();
            s.push((now, (down - d0).max(0.0) / dt, (up - u0).max(0.0) / dt));
            s.retain(|x| x.0 > now - 61.0);
        }
        let s = f.samples.borrow();
        let Some(last) = s.last() else { return };
        f.legend[0].set_label(&sys::speed(last.1));
        f.legend[1].set_label(&sys::speed(last.2));
        let top = sys::nice_top(s.iter().map(|x| x.1.max(x.2)).fold(0.0, f64::max));
        f.chart.update(ui::ChartData {
            series: vec![ui::Series { name: "Download", color: ui::BLUE, runs: vec![s.iter().map(|x| (x.0, x.1)).collect()] },
                         ui::Series { name: "Upload", color: ui::ORANGE, runs: vec![s.iter().map(|x| (x.0, x.2)).collect()] }],
            x0: now - 60.0, x1: now, top,
            xticks: vec![(now - 60.0, "1 min ago".into()), (now - 30.0, "30 s".into()), (now, "Now".into())],
            yticks: vec![(0.0, "0".into()), (top / 2.0, sys::speed(top / 2.0)), (top, sys::speed(top))],
            tip: Box::new(|near| near.iter().map(|(n, p)| format!("{n}  {}", sys::speed(p.1))).collect::<Vec<_>>().join("\n")),
        });
    }
}
