//! Bluetooth: devices, pairing questions, and files through BlueZ's obexd.
use crate::core::*;
use crate::{sys, ui};
use adw::prelude::*;
use gio::{BusType, DBusCallFlags, DBusConnection, DBusMethodInvocation, DBusProxy};
use glib::variant::{ObjectPath, Variant};
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

const BLUEZ: &str = "org.bluez";
const OBEX: &str = "org.bluez.obex";
const PROPS: &str = "org.freedesktop.DBus.Properties";
const PUSH: &str = "00001105-0000-1000-8000-00805f9b34fb";
const AGENT: &str = "/local/xettings/agent";
const AGENT_XML: &str = "<node><interface name='org.bluez.Agent1'>
<method name='Release'/><method name='Cancel'/>
<method name='RequestPinCode'><arg type='o' direction='in'/><arg type='s' direction='out'/></method>
<method name='DisplayPinCode'><arg type='o' direction='in'/><arg type='s' direction='in'/></method>
<method name='RequestPasskey'><arg type='o' direction='in'/><arg type='u' direction='out'/></method>
<method name='DisplayPasskey'><arg type='o' direction='in'/><arg type='u' direction='in'/><arg type='q' direction='in'/></method>
<method name='RequestConfirmation'><arg type='o' direction='in'/><arg type='u' direction='in'/></method>
<method name='RequestAuthorization'><arg type='o' direction='in'/></method>
<method name='AuthorizeService'><arg type='o' direction='in'/><arg type='s' direction='in'/></method>
</interface></node>";
const FILE_AGENT: &str = "/local/xettings/obex";
const FILE_AGENT_XML: &str = "<node><interface name='org.bluez.obex.Agent1'>
<method name='Release'/><method name='Cancel'/>
<method name='AuthorizePush'><arg type='o' direction='in'/><arg type='s' direction='out'/></method>
</interface></node>";

type Dict = HashMap<String, Variant>;
type Answer = Result<Variant, glib::Error>;

fn clean_error(e: &glib::Error) -> String {
    let m = e.message();
    for (k, text) in [("AuthenticationFailed", "Pairing failed. Put the device in pairing mode and try again."),
                      ("AuthenticationCanceled", "Pairing was cancelled."), ("AuthenticationRejected", "The device refused to pair."),
                      ("AuthenticationTimeout", "The device didn't answer in time."), ("NotReady", "Bluetooth is off."),
                      ("ConnectionAttemptFailed", "Couldn't reach the device. Is it on and close by?"),
                      ("page-timeout", "Couldn't reach the device. Is it on and close by?"),
                      ("Host is down", "Couldn't reach the device. Is it on and close by?")] {
        if m.contains(k) {
            return text.into();
        }
    }
    sys::dbus_text(e)
}

fn call(bus: &DBusConnection, dest: &str, path: &str, iface: &str, method: &str, args: Option<Variant>, ms: i32, done: impl FnOnce(Answer) + 'static) {
    bus.call(Some(dest), path, iface, method, args.as_ref(), None, DBusCallFlags::NONE, ms, gio::Cancellable::NONE, done);
}

fn serve(bus: &DBusConnection, path: &str, xml: &str, f: impl Fn(String, Variant, DBusMethodInvocation) + 'static) -> Result<(), glib::Error> {
    let info = gio::DBusNodeInfo::for_xml(xml)?;
    let iface = info.interfaces().first().cloned().expect("one interface in the XML");
    bus.register_object(path, &iface).method_call(move |_, _, _, _, method, args, inv| f(method.to_string(), args, inv)).build().map(|_| ())
}

/// What a row shows. The list is drawn again only when this changes.
#[derive(Clone, PartialEq, Debug)]
struct Dev {
    path: String,
    address: String,
    alias: String,
    icon: String,
    paired: bool,
    connected: bool,
    trusted: bool,
    battery: Option<u8>,
    files: bool,
    busy: bool,
}

pub struct BluetoothPage {
    host: Rc<Host>,
    pub page: adw::PreferencesPage,
    bus: DBusConnection,
    om: gio::DBusObjectManagerClient,
    power: Toggle,
    visible: Toggle,
    mine: adw::PreferencesGroup,
    near: adw::PreferencesGroup,
    mine_rows: Rows,
    near_rows: Rows,
    drawn: RefCell<Option<Vec<Dev>>>,
    spinner: adw::Spinner,
    busy: RefCell<HashSet<String>>,
    waiting: Cell<bool>,
    scanning: Cell<bool>,
    prompt: RefCell<Option<adw::AlertDialog>>,
    files: RefCell<Option<Rc<Transfers>>>,
    watch: RefCell<Vec<Rc<dyn Fn()>>>,
}

fn proxy(o: &gio::DBusObject, name: &str) -> Option<DBusProxy> {
    gio::prelude::DBusObjectExt::interface(o, name).and_downcast()
}

fn prop<T: glib::variant::FromVariant>(p: &DBusProxy, name: &str) -> Option<T> {
    p.cached_property(name)?.get()
}

fn flag(p: &DBusProxy, name: &str) -> bool {
    prop(p, name).unwrap_or(false)
}

impl BluetoothPage {
    pub fn new(host: &Rc<Host>) -> Result<Rc<Self>, glib::Error> {
        let bus = gio::bus_get_sync(BusType::System, gio::Cancellable::NONE)?;
        let om = gio::DBusObjectManagerClient::new_sync(&bus, gio::DBusObjectManagerClientFlags::NONE, Some(BLUEZ), "/", gio::Cancellable::NONE)?;
        let page = adw::PreferencesPage::new();
        let g = group("", "");
        page.add(&g);
        let power = Toggle::new(&g, "Bluetooth", "Headphones, mice, keyboards, phones").top("bluetooth-active-symbolic", "bluetooth");
        let visible = Toggle::new(&g, "Visible to other devices", "Turn on to pair from your phone");
        let mine = group("My devices", "");
        page.add(&mine);
        let transfers = group("File transfers", "");
        transfers.set_visible(false);
        page.add(&transfers);
        let files = group("Files", "");
        let folder = row("Received files", "Documents/Bluetooth");
        folder.add_prefix(&ui::image("folder-symbolic"));
        let open = ui::text_button("Open folder");
        folder.add_suffix(&open);
        folder.set_activatable(true);
        let history = row("History", "Files you sent and received");
        history.add_prefix(&ui::image("document-open-recent-symbolic"));
        history.add_suffix(&ui::image("go-next-symbolic"));
        history.set_activatable(true);
        files.add(&folder);
        files.add(&history);
        page.add(&files);
        let near = group("Nearby devices", "Put your device in pairing mode to see it here");
        let spinner = adw::Spinner::new();
        near.set_header_suffix(Some(&spinner));
        page.add(&near);
        let me = Rc::new(BluetoothPage { host: host.clone(), page, bus, om, power, visible, mine, near, mine_rows: Rows::default(), near_rows: Rows::default(),
                                         drawn: RefCell::default(), spinner, busy: RefCell::default(), waiting: Cell::new(false), scanning: Cell::new(false),
                                         prompt: RefCell::default(), files: RefCell::default(), watch: RefCell::default() });
        let p = me.clone();
        me.power.connect(move |on| p.set_power(on));
        let p = me.clone();
        me.visible.connect(move |on| p.set_adapter("Discoverable", on));
        let p = me.clone();
        open.connect_clicked(move |_| p.open_folder());
        let p = me.clone();
        folder.connect_activated(move |_| p.open_folder());
        let p = me.clone();
        history.connect_activated(move |_| p.show_history());
        for signal in ["object-added", "object-removed", "interface-added", "interface-removed", "interface-proxy-properties-changed", "notify::name-owner"] {
            let p = me.clone();
            me.om.connect_local(signal, true, move |_| {
                p.queue();
                None
            });
        }
        match Transfers::new(&me, transfers) {
            Ok(t) => { me.files.replace(Some(t)); }
            Err(e) => eprintln!("file transfer unavailable: {}", e.message()),
        }
        me.register_agent()?;
        me.refresh();
        Ok(me)
    }

    // --- BlueZ access
    fn adapter(&self) -> Option<DBusProxy> {
        self.om.objects().iter().find_map(|o| proxy(o, "org.bluez.Adapter1"))
    }

    fn devices(&self) -> Vec<Dev> {
        self.om.objects().iter().filter_map(|o| {
            let d = proxy(o, "org.bluez.Device1")?;
            let path = o.object_path().to_string();
            let (paired, busy) = (flag(&d, "Paired"), self.busy.borrow().contains(&path));
            let seen = d.cached_property("Name").is_some() && d.cached_property("RSSI").is_some();
            let connected = flag(&d, "Connected");
            (paired || seen || busy).then(|| Dev {
                address: prop(&d, "Address").unwrap_or_default(), alias: prop(&d, "Alias").unwrap_or_else(|| "Unknown".into()),
                icon: prop(&d, "Icon").unwrap_or_else(|| "bluetooth".into()), paired, connected, trusted: flag(&d, "Trusted"),
                battery: proxy(o, "org.bluez.Battery1").filter(|_| connected).and_then(|b| prop(&b, "Percentage")),
                files: prop::<Vec<String>>(&d, "UUIDs").is_some_and(|u| u.iter().any(|x| x == PUSH)), busy, path })
        }).collect()
    }

    fn device(&self, path: &str) -> Option<DBusProxy> {
        gio::prelude::DBusObjectManagerExt::interface(&self.om, path, "org.bluez.Device1").and_downcast()
    }

    fn alias(&self, path: &str) -> String {
        self.device(path).and_then(|d| prop(&d, "Alias")).unwrap_or_else(|| "The device".into())
    }

    fn alias_for(&self, address: &str) -> Option<String> {
        self.om.objects().iter().filter_map(|o| proxy(o, "org.bluez.Device1"))
            .find(|d| prop::<String>(d, "Address").is_some_and(|a| a.eq_ignore_ascii_case(address))).and_then(|d| prop(&d, "Alias"))
    }

    fn set_prop(self: &Rc<Self>, path: &str, iface: &str, name: &str, on: bool) {
        let me = self.clone();
        call(&self.bus, BLUEZ, path, PROPS, "Set", Some((iface, name, on.to_variant()).to_variant()), 10000, move |r| {
            if let Err(e) = r { me.host.toast(&clean_error(&e)) }
            me.drawn.replace(None);
            me.queue();
        });
    }

    fn set_adapter(self: &Rc<Self>, name: &str, on: bool) {
        if let Some(a) = self.adapter() {
            self.set_prop(&a.object_path(), "org.bluez.Adapter1", name, on);
        }
    }

    pub fn set_power(self: &Rc<Self>, on: bool) {
        self.set_adapter("Powered", on);
    }

    /// For the Home page: on or off (nothing without an adapter), and a few words.
    pub fn summary(&self) -> (Option<bool>, String) {
        let Some(a) = self.adapter() else { return (None, "Not available".into()) };
        if !flag(&a, "Powered") {
            return (Some(false), "Off".into());
        }
        let names: Vec<String> = self.devices().into_iter().filter(|d| d.connected).map(|d| d.alias).collect();
        (Some(true), match names.len() { 0 => "On".into(), 1 => names[0].clone(), n => format!("{n} devices") })
    }

    pub fn scan(self: &Rc<Self>, on: bool) {
        let Some(a) = self.adapter() else { return };
        if on == self.scanning.get() || (on && !flag(&a, "Powered")) {
            return;
        }
        self.scanning.set(on);
        let me = self.clone();
        call(&self.bus, BLUEZ, &a.object_path(), "org.bluez.Adapter1", if on { "StartDiscovery" } else { "StopDiscovery" }, None, 10000,
             move |r| if r.is_err() { me.scanning.set(false) });
    }

    // --- list
    pub fn queue(self: &Rc<Self>) {
        if !self.waiting.replace(true) {
            let me = self.clone();
            glib::timeout_add_local_once(Duration::from_millis(250), move || {
                me.waiting.set(false);
                me.refresh();
            });
        }
    }

    /// Called whenever something may have changed.
    pub fn on_change(&self, f: impl Fn() + 'static) {
        self.watch.borrow_mut().push(Rc::new(f));
    }

    fn refresh(self: &Rc<Self>) {
        self.draw();
        let all = self.watch.borrow().clone();
        all.iter().for_each(|f| f());
    }

    fn draw(self: &Rc<Self>) {
        let a = self.adapter();
        let on = a.as_ref().is_some_and(|a| flag(a, "Powered"));
        self.power.row.set_sensitive(a.is_some());
        self.power.set(on);
        self.visible.row.set_sensitive(on);
        self.visible.set(on && a.as_ref().is_some_and(|a| flag(a, "Discoverable")));
        if !on {
            self.scanning.set(false);
        } else if self.host.showing(&self.page) {
            self.scan(true);
        }
        self.spinner.set_visible(on && self.scanning.get());
        self.near.set_visible(on);
        self.mine.set_visible(on);
        if !on {
            return;
        }
        let mut all = self.devices();
        all.sort_by_key(|d| (!d.paired, !d.connected, d.alias.to_lowercase(), d.path.clone()));
        if self.drawn.borrow().as_ref() == Some(&all) {
            return;
        }
        for (g, rows, paired, none) in [(&self.mine, &self.mine_rows, true, "No paired devices yet"), (&self.near, &self.near_rows, false, "Searching…")] {
            let mut list: Vec<gtk::Widget> = all.iter().filter(|d| d.paired == paired).map(|d| self.dev_row(d)).collect();
            if list.is_empty() {
                list.push(note_row(none).upcast());
            }
            rows.set(g, list);
        }
        self.drawn.replace(Some(all));
    }

    fn dev_row(self: &Rc<Self>, d: &Dev) -> gtk::Widget {
        let mut sub = String::new();
        if d.paired {
            sub = if d.connected { "Connected" } else { "Not connected" }.into();
            if let Some(b) = d.battery {
                sub += &format!(" · battery {b}%");
            }
        }
        let r = row(&d.alias, &sub);
        r.add_prefix(&ui::badge(&format!("{}-symbolic", d.icon), if d.connected { "bluetooth" } else { "off" }, true));
        if d.busy {
            r.add_suffix(&adw::Spinner::new());
            return r.upcast();
        }
        if d.paired && d.files {
            let send = ui::flat_button("document-send-symbolic", "Send files");
            let (me, d) = (self.clone(), d.clone());
            send.connect_clicked(move |_| me.choose_files(&d));
            r.add_suffix(&send);
        }
        let method = if !d.paired { "Pair" } else if d.connected { "Disconnect" } else { "Connect" };
        let b = ui::text_button(method);
        if method != "Disconnect" {
            b.add_css_class("suggested-action");
        }
        let (me, dev) = (self.clone(), d.clone());
        b.connect_clicked(move |_| me.device_call(&dev, method));
        r.add_suffix(&b);
        if d.paired {
            let f = ui::flat_button("user-trash-symbolic", "Forget this device");
            let (me, d) = (self.clone(), d.clone());
            f.connect_clicked(move |_| {
                let (me, path) = (me.clone(), d.path.clone());
                let host = me.host.clone();
                confirm(&host.win, "Forget this device?", &format!("{} will need to be paired again.", d.alias), "Forget", move || {
                    let (Some(a), Ok(p)) = (me.adapter(), ObjectPath::try_from(path)) else { return };
                    let bus = me.bus.clone();
                    call(&bus, BLUEZ, &a.object_path(), "org.bluez.Adapter1", "RemoveDevice", Some((p,).to_variant()), 10000, move |r| {
                        if let Err(e) = r { me.host.toast(&clean_error(&e)) }
                        me.queue();
                    });
                });
            });
            r.add_suffix(&f);
        }
        r.upcast()
    }

    fn device_call(self: &Rc<Self>, d: &Dev, method: &'static str) {
        if method == "Connect" && !d.trusted {
            self.set_prop(&d.path, "org.bluez.Device1", "Trusted", true);
        }
        self.busy.borrow_mut().insert(d.path.clone());
        self.refresh();
        let (me, d) = (self.clone(), d.clone());
        call(&self.bus, BLUEZ, &d.path.clone(), "org.bluez.Device1", method, None, 60000, move |r| {
            me.busy.borrow_mut().remove(&d.path);
            match r {
                Ok(_) if method == "Pair" => {
                    me.host.toast(&format!("Paired with {}", d.alias));
                    me.close_prompt();
                    return me.device_call(&Dev { trusted: false, paired: true, ..d }, "Connect");
                }
                Err(e) => me.host.toast(&clean_error(&e)),
                _ => {}
            }
            me.close_prompt();
            me.queue();
        });
    }

    fn choose_files(self: &Rc<Self>, d: &Dev) {
        let (me, d) = (self.clone(), d.clone());
        let dialog = gtk::FileDialog::builder().title(format!("Send to {}", d.alias)).accept_label("Send").build();
        dialog.open_multiple(Some(&self.host.win), gio::Cancellable::NONE, move |r| {
            let Ok(list) = r else { return }; // closed without choosing
            let files: Vec<String> = list.iter::<gio::File>().flatten().filter_map(|f| f.path()).filter(|p| p.is_file())
                .map(|p| p.to_string_lossy().into_owned()).collect();
            let t = me.files.borrow().clone();
            if let Some(t) = t.filter(|_| !files.is_empty()) {
                t.send(&d.address, &d.alias, files);
            }
        });
    }

    // --- received files
    fn open_path(self: &Rc<Self>, path: &std::path::Path) {
        let me = self.clone();
        gtk::FileLauncher::new(Some(&gio::File::for_path(path))).launch(Some(&self.host.win), gio::Cancellable::NONE,
            move |r| if let Err(e) = r { me.host.toast(&format!("Couldn't open it: {}", e.message())) });
    }

    /// Ask the file manager itself: the default app for folders may be something else.
    fn open_folder(self: &Rc<Self>) {
        let folder = sys::received();
        let _ = std::fs::create_dir_all(&folder);
        let Ok(bus) = gio::bus_get_sync(BusType::Session, gio::Cancellable::NONE) else { return self.open_path(&folder) };
        let (me, uri) = (self.clone(), gio::File::for_path(&folder).uri().to_string());
        call(&bus, "org.freedesktop.FileManager1", "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1", "ShowFolders",
             Some((vec![uri], "").to_variant()), 10000, move |r| if r.is_err() { me.open_path(&folder) });
    }

    fn show_history(self: &Rc<Self>) {
        let items = sys::history_load();
        let d = adw::Dialog::builder().title("File history").content_width(560).content_height(640).build();
        let (view, head) = (adw::ToolbarView::new(), adw::HeaderBar::new());
        view.add_top_bar(&head);
        d.set_child(Some(&view));
        if items.is_empty() {
            view.set_content(Some(&adw::StatusPage::builder().icon_name("document-open-recent-symbolic").title("No files yet")
                .description("Files you send and receive will be listed here").build()));
            return d.present(Some(&self.host.win));
        }
        let clear = gtk::Button::builder().label("Clear").tooltip_text("Clears the list. Your files are kept.").build();
        let (me, w) = (self.clone(), d.downgrade());
        clear.connect_clicked(move |_| {
            let r = sys::history_save(vec![]);
            if let Some(d) = w.upgrade() { d.close(); }
            me.host.toast(&r.err().unwrap_or_else(|| "History cleared. Your files are still there.".into()));
        });
        head.pack_start(&clear);
        let (page, g) = (adw::PreferencesPage::new(), group("", ""));
        for it in &items {
            let s = |k: &str| it[k].as_str().unwrap_or("").to_string();
            let (got, ok, path) = (s("kind") == "received", it["ok"].as_bool().unwrap_or(false), std::path::PathBuf::from(s("path")));
            let there = path.is_file();
            let mut about = format!("{} {} · {}", if got { "From" } else { "To" }, s("device"), sys::nice_time(it["time"].as_f64().unwrap_or(0.0) as i64));
            about += if !ok { " · failed" } else if !there { " · moved or deleted" } else { "" };
            let r = row(&s("name"), &about);
            r.set_title_lines(1);
            r.set_subtitle_lines(2);
            r.add_prefix(&ui::image(if !ok { "dialog-warning-symbolic" } else if got { "go-down-symbolic" } else { "go-up-symbolic" }));
            if ok && there {
                r.set_activatable(true);
                r.set_tooltip_text(Some("Open this file"));
                r.add_suffix(&ui::image("go-next-symbolic"));
                let me = self.clone();
                r.connect_activated(move |_| me.open_path(&path));
            }
            g.add(&r);
        }
        page.add(&g);
        view.set_content(Some(&page));
        d.present(Some(&self.host.win));
    }

    // --- pairing questions (PIN, confirmation)
    fn register_agent(self: &Rc<Self>) -> Result<(), glib::Error> {
        let me = self.clone();
        serve(&self.bus, AGENT, AGENT_XML, move |m, a, i| me.on_agent(&m, &a, i))?;
        let path = ObjectPath::try_from(AGENT.to_string()).expect("a valid path");
        let (bus, p) = (self.bus.clone(), path.clone());
        call(&self.bus, BLUEZ, "/org/bluez", "org.bluez.AgentManager1", "RegisterAgent", Some((path, "KeyboardDisplay").to_variant()), 10000, move |r| match r {
            Ok(_) => call(&bus, BLUEZ, "/org/bluez", "org.bluez.AgentManager1", "RequestDefaultAgent", Some((p,).to_variant()), 10000, |_| {}),
            Err(e) => eprintln!("agent: {}", e.message()),
        });
        Ok(())
    }

    fn close_prompt(&self) {
        let old = self.prompt.take();
        if let Some(d) = old { d.force_close() }
    }

    /// `reply` turns the typed text into the answer; None means the text is not valid.
    fn ask(&self, heading: &str, body: &str, yes: &str, entry: Option<gtk::InputPurpose>, error: &'static str, inv: DBusMethodInvocation,
           reply: impl FnOnce(&str) -> Option<Option<Variant>> + 'static) {
        self.close_prompt();
        self.host.win.present();
        let d = adw::AlertDialog::new(Some(heading), Some(body));
        d.add_responses(&[("no", "Cancel"), ("yes", yes)]);
        d.set_response_appearance("yes", adw::ResponseAppearance::Suggested);
        d.set_default_response(Some("yes"));
        let field = entry.map(|p| gtk::Entry::builder().activates_default(true).input_purpose(p).build());
        d.set_extra_child(field.as_ref());
        let once = Cell::new(Some((inv, reply)));
        d.connect_response(None, move |_, r| {
            let Some((inv, reply)) = once.take() else { return };
            let text = field.as_ref().map(|f| f.text().trim().to_string()).unwrap_or_default();
            match (r == "yes").then(|| reply(&text)).flatten() {
                Some(v) => inv.return_value(v.as_ref()),
                None => inv.return_dbus_error(error, "Rejected"),
            }
        });
        self.prompt.replace(Some(d.clone()));
        d.present(Some(&self.host.win));
    }

    fn show_code(&self, device: &str, code: &str, inv: DBusMethodInvocation) {
        self.close_prompt();
        let d = adw::AlertDialog::new(Some(code), Some(&format!("Type this code on {}, then press Enter there.", self.alias(device))));
        d.add_response("ok", "OK");
        self.prompt.replace(Some(d.clone()));
        self.host.win.present();
        d.present(Some(&self.host.win));
        inv.return_value(None);
    }

    fn on_agent(&self, method: &str, args: &Variant, inv: DBusMethodInvocation) {
        const NO: &str = "org.bluez.Error.Rejected";
        let arg = |i: usize| (args.n_children() > i).then(|| args.child_value(i));
        let device = arg(0).and_then(|v| v.str().map(String::from)).unwrap_or_default();
        let number = arg(1).and_then(|v| v.get::<u32>()).unwrap_or(0);
        let name = self.alias(&device);
        let fine = |_: &str| Some(None);
        match method {
            "RequestConfirmation" => self.ask(&format!("Is the code {number:06}?"), &format!("Check that {name} shows the same number."), "Pair", None, NO, inv, fine),
            "RequestAuthorization" => self.ask("Allow pairing?", &format!("{name} wants to pair with this computer."), "Pair", None, NO, inv, fine),
            "AuthorizeService" => {
                let known = self.device(&device).is_some_and(|d| flag(&d, "Paired"));
                if known {
                    return inv.return_value(None);
                }
                self.ask("Allow connection?", &format!("{name} wants to connect to this computer."), "Allow", None, NO, inv, fine)
            }
            "RequestPinCode" => self.ask("Enter the PIN", &format!("Type the PIN for {name} (often 0000 or 1234)."), "Pair", Some(gtk::InputPurpose::FreeForm), NO, inv,
                                         |t| (!t.is_empty()).then(|| Some((t,).to_variant()))),
            "RequestPasskey" => self.ask("Enter the code", &format!("Type the number shown on {name}."), "Pair", Some(gtk::InputPurpose::Digits), NO, inv,
                                         |t| t.parse::<u32>().ok().filter(|n| *n <= 999999).map(|n| Some((n,).to_variant()))),
            "DisplayPinCode" => self.show_code(&device, &arg(1).and_then(|v| v.str().map(String::from)).unwrap_or_default(), inv),
            "DisplayPasskey" => self.show_code(&device, &format!("{number:06}"), inv),
            _ => {
                self.close_prompt();
                inv.return_value(None);
            }
        }
    }
}

// ------------------------------------------------------------------- files ---
#[derive(Clone)]
struct FileRow {
    row: adw::ActionRow,
    bar: gtk::ProgressBar,
    stop: gtk::Button,
}

struct Live {
    row: FileRow,
    size: u64,
    done: Box<dyn FnOnce(bool)>,
}

/// The menu in the top bar. The page does the work, this only shows it.
pub struct BluetoothMenu {
    host: Rc<Host>,
    pub page: adw::PreferencesPage,
    head: Head,
    bt: Rc<BluetoothPage>,
    mine: adw::PreferencesGroup,
    rows: Rows,
    drawn: RefCell<Option<Vec<Dev>>>,
}

impl BluetoothMenu {
    pub fn new(host: &Rc<Host>, head: Head, bt: &Rc<BluetoothPage>) -> Rc<Self> {
        let page = adw::PreferencesPage::new();
        let (mine, more) = (group("", ""), group("", ""));
        page.add(&mine);
        page.add(&more);
        let pair = row("Pair a new device", "");
        pair.add_prefix(&ui::image("list-add-symbolic"));
        let folder = row("Received files", "");
        folder.add_prefix(&ui::image("folder-symbolic"));
        for r in [&pair, &folder] {
            r.set_activatable(true);
            more.add(r);
        }
        let me = Rc::new(BluetoothMenu { host: host.clone(), page, head, bt: bt.clone(), mine, rows: Rows::default(), drawn: RefCell::default() });
        let h = host.clone();
        pair.connect_activated(move |_| h.go("bluetooth"));
        let b = bt.clone();
        folder.connect_activated(move |_| b.open_folder());
        let b = bt.clone();
        me.head.connect(move |on| b.set_power(on));
        let m = me.clone();
        bt.on_change(move || m.draw());
        me.draw();
        me
    }

    pub fn draw(self: &Rc<Self>) {
        let (on, text) = self.bt.summary();
        self.head.set(on == Some(true), on.is_some(), &if on == Some(true) && text != "On" { format!("Connected to {text}") } else { text });
        self.mine.set_visible(on == Some(true));
        let mut all: Vec<Dev> = self.bt.devices().into_iter().filter(|d| d.paired).collect();
        all.sort_by_key(|d| (!d.connected, d.alias.to_lowercase(), d.path.clone()));
        if self.drawn.borrow().as_ref() == Some(&all) {
            return;
        }
        let mut rows: Vec<gtk::Widget> = all.iter().map(|d| self.dev_row(d)).collect();
        if rows.is_empty() {
            rows.push(note_row("No paired devices yet").upcast());
        }
        self.rows.set(&self.mine, rows);
        self.drawn.replace(Some(all));
    }

    fn dev_row(self: &Rc<Self>, d: &Dev) -> gtk::Widget {
        let state = match (d.busy, d.connected, d.battery) {
            (true, true, _) => "Disconnecting…".into(),
            (true, false, _) => "Connecting…".into(),
            (_, true, Some(b)) => format!("Connected · battery {b}%"),
            (_, true, None) => "Connected".into(),
            _ => "Not connected".to_string(),
        };
        let r = row(&d.alias, &state);
        r.set_title_lines(1);
        r.add_prefix(&ui::badge(&format!("{}-symbolic", d.icon), if d.connected { "bluetooth" } else { "off" }, true));
        if d.busy {
            r.add_suffix(&adw::Spinner::new());
            return r.upcast();
        }
        if d.files {
            let send = ui::flat_button("document-send-symbolic", "Send files");
            let (me, d) = (self.clone(), d.clone());
            send.connect_clicked(move |_| {
                me.host.go("bluetooth"); // the file window needs a window that stays open
                me.bt.choose_files(&d);
            });
            r.add_suffix(&send);
        }
        let (bt, dev) = (self.bt.clone(), d.clone());
        if d.connected {
            let b = ui::text_button("Disconnect");
            b.connect_clicked(move |_| bt.device_call(&dev, "Disconnect"));
            r.add_suffix(&b);
        } else {
            r.set_activatable(true);
            r.connect_activated(move |_| bt.device_call(&dev, "Connect"));
        }
        r.upcast()
    }
}

/// Sends and receives files through BlueZ's obexd.
pub struct Transfers {
    page: Rc<BluetoothPage>,
    group: adw::PreferencesGroup,
    bus: DBusConnection,
    count: Cell<u32>,
    live: RefCell<HashMap<String, Live>>,
    /// News about a transfer that arrived before we knew its name.
    early: RefCell<HashMap<String, Vec<Dict>>>,
}

impl Transfers {
    #[allow(deprecated)]
    fn new(page: &Rc<BluetoothPage>, group: adw::PreferencesGroup) -> Result<Rc<Self>, glib::Error> {
        let bus = gio::bus_get_sync(BusType::Session, gio::Cancellable::NONE)?;
        let me = Rc::new(Transfers { page: page.clone(), group, bus, count: Cell::new(0), live: RefCell::default(), early: RefCell::default() });
        let none = gio::DBusSignalFlags::NONE;
        let t = me.clone();
        me.bus.signal_subscribe(Some(OBEX), Some(PROPS), Some("PropertiesChanged"), None, Some("org.bluez.obex.Transfer1"), none, move |_, _, path, _, _, v| {
            if let Some((_, d, _)) = v.get::<(String, Dict, Vec<String>)>() { t.changed(path, d) }
        });
        // A refused or dropped transfer just disappears, without an "error" status.
        let t = me.clone();
        me.bus.signal_subscribe(Some(OBEX), Some("org.freedesktop.DBus.ObjectManager"), Some("InterfacesRemoved"), None, None, none, move |_, _, _, _, _, v| {
            if let Some(p) = v.child_value(0).str() { t.gone(p) }
        });
        let t = me.clone();
        me.bus.signal_subscribe(Some("org.freedesktop.DBus"), Some("org.freedesktop.DBus"), Some("NameOwnerChanged"), Some("/org/freedesktop/DBus"), Some(OBEX), none,
            move |_, _, _, _, _, v| {
                let Some((_, old, new)) = v.get::<(String, String, String)>() else { return };
                if !old.is_empty() {
                    // The file service stopped or restarted.
                    let all: Vec<String> = t.live.borrow().keys().cloned().collect();
                    all.iter().for_each(|p| t.gone(p));
                    if !new.is_empty() { t.register() }
                }
            });
        let t = me.clone();
        serve(&me.bus, FILE_AGENT, FILE_AGENT_XML, move |m, a, i| t.on_agent(&m, &a, i))?;
        me.register();
        Ok(me)
    }

    fn call(&self, path: &str, iface: &str, method: &str, args: Option<Variant>, done: impl FnOnce(Answer) + 'static) {
        call(&self.bus, OBEX, path, iface, method, args, 60000, done);
    }

    /// Only one program can receive files. If another one does now, try again until it is closed.
    fn register(self: &Rc<Self>) {
        let (me, path) = (self.clone(), ObjectPath::try_from(FILE_AGENT.to_string()).expect("a valid path"));
        self.call("/org/bluez/obex", "org.bluez.obex.AgentManager1", "RegisterAgent", Some((path,).to_variant()),
                  move |r| if r.is_err_and(|e| e.message().contains("AlreadyExists")) {
                      glib::timeout_add_seconds_local_once(10, move || me.register());
                  });
    }

    fn finish(&self, path: &str, good: bool) {
        let live = self.live.borrow_mut().remove(path);
        if let Some(l) = live { (l.done)(good) }
    }

    /// The transfer vanished: wait a moment for a late "complete", then give up on it.
    fn gone(self: &Rc<Self>, path: &str) {
        let (me, path) = (self.clone(), path.to_string());
        glib::timeout_add_local_once(Duration::from_millis(700), move || {
            me.finish(&path, false);
            me.early.borrow_mut().remove(&path);
        });
    }

    fn changed(&self, path: &str, d: Dict) {
        let status = {
            let live = self.live.borrow();
            let Some(l) = live.get(path) else {
                drop(live);
                let mut early = self.early.borrow_mut();
                if early.len() < 50 {
                    early.entry(path.into()).or_default().push(d);
                }
                return;
            };
            if let Some(n) = d.get("Transferred").and_then(|v| v.get::<u64>()).filter(|_| l.size > 0) {
                l.row.bar.set_fraction((n as f64 / l.size as f64).min(1.0));
            }
            d.get("Status").and_then(|v| v.get::<String>())
        };
        match status.as_deref() {
            Some("complete") => self.finish(path, true),
            Some("error") => self.finish(path, false),
            _ => {}
        }
    }

    // --- rows with a progress bar
    fn new_row(&self, title: &str, subtitle: &str) -> FileRow {
        let r = FileRow { row: row(title, subtitle), bar: gtk::ProgressBar::builder().valign(gtk::Align::Center).width_request(110).build(),
                          stop: ui::flat_button("process-stop-symbolic", "Cancel") };
        r.stop.set_sensitive(false);
        r.row.add_suffix(&r.bar);
        r.row.add_suffix(&r.stop);
        self.group.add(&r.row);
        self.count.set(self.count.get() + 1);
        self.group.set_visible(true);
        r
    }

    fn end_row(self: &Rc<Self>, r: &FileRow, text: &str) {
        r.row.set_subtitle(text);
        r.bar.set_visible(false);
        r.stop.set_visible(false);
        let (me, r) = (self.clone(), r.row.clone());
        glib::timeout_add_seconds_local_once(20, move || {
            me.group.remove(&r);
            me.count.set(me.count.get() - 1);
            me.group.set_visible(me.count.get() > 0);
        });
    }

    fn track(self: &Rc<Self>, path: &str, r: &FileRow, size: u64, done: impl FnOnce(bool) + 'static) {
        r.stop.set_sensitive(true);
        let (me, p) = (self.clone(), path.to_string());
        r.stop.connect_clicked(move |_| me.call(&p, "org.bluez.obex.Transfer1", "Cancel", None, |_| {}));
        self.live.borrow_mut().insert(path.into(), Live { row: r.clone(), size, done: Box::new(done) });
        let early = self.early.borrow_mut().remove(path);
        for d in early.into_iter().flatten() {
            self.changed(path, d);
        }
    }

    // --- sending
    fn send(self: &Rc<Self>, address: &str, alias: &str, files: Vec<String>) {
        let rows: Vec<(String, FileRow)> = files.into_iter().map(|f| {
            let r = self.new_row(&base_name(&f), &format!("Waiting for {alias} to accept…"));
            (f, r)
        }).collect();
        let (me, alias) = (self.clone(), alias.to_string());
        let target: Dict = HashMap::from([("Target".into(), "opp".to_variant())]);
        self.call("/org/bluez/obex", "org.bluez.obex.Client1", "CreateSession", Some((address, target).to_variant()), move |r| {
            match r.ok().and_then(|v| v.get::<(ObjectPath,)>()) {
                Some((s,)) => me.send_next(s, alias, rows.into(), 0),
                None => {
                    for (f, r) in &rows {
                        sys::history_add("sent", &base_name(f), f, &alias, false);
                        me.end_row(r, "Not sent");
                    }
                    me.page.host.toast(&format!("Couldn't start sending to {alias}. Is it on, unlocked and close by?"));
                }
            }
        });
    }

    fn send_next(self: &Rc<Self>, session: ObjectPath, alias: String, mut rows: std::collections::VecDeque<(String, FileRow)>, ok: u32) {
        let Some((file, r)) = rows.pop_front() else {
            self.call("/org/bluez/obex", "org.bluez.obex.Client1", "RemoveSession", Some((session,).to_variant()), |_| {});
            if ok > 0 {
                self.page.host.toast(&format!("Sent {ok} file{} to {alias}", if ok > 1 { "s" } else { "" }));
            }
            return;
        };
        let (me, s) = (self.clone(), session.clone());
        self.call(session.as_str(), "org.bluez.obex.ObjectPush1", "SendFile", Some((file.as_str(),).to_variant()), move |a| {
            let (m, r2, a2) = (me.clone(), r.clone(), alias.clone());
            let finished = move |good: bool| {
                sys::history_add("sent", &base_name(&file), &file, &a2, good);
                m.end_row(&r2, if good { "Sent" } else { "Not sent: declined, cancelled or connection lost" });
                m.send_next(s, a2, rows, ok + good as u32);
            };
            match a.ok().and_then(|v| v.get::<(ObjectPath, Dict)>()) {
                Some((path, d)) => {
                    r.row.set_subtitle(&format!("Sending to {alias}"));
                    me.track(path.as_str(), &r, d.get("Size").and_then(|v| v.get()).unwrap_or(0), finished);
                }
                None => finished(false),
            }
        });
    }

    // --- receiving
    fn on_agent(self: &Rc<Self>, method: &str, args: &Variant, inv: DBusMethodInvocation) {
        const NO: &str = "org.bluez.obex.Error.Rejected";
        if method != "AuthorizePush" {
            self.page.close_prompt();
            return inv.return_value(None);
        }
        let transfer = args.child_value(0).str().unwrap_or("").to_string();
        let (me, path) = (self.clone(), transfer.clone());
        self.call(&transfer, PROPS, "GetAll", Some(("org.bluez.obex.Transfer1",).to_variant()), move |r| {
            let Some((d,)) = r.ok().and_then(|v| v.get::<(Dict,)>()) else { return inv.return_dbus_error(NO, "Rejected") };
            let size: u64 = d.get("Size").and_then(|v| v.get()).unwrap_or(0);
            let name = sys::safe_name(&d.get("Name").and_then(|v| v.get::<String>()).unwrap_or_default());
            let session = d.get("Session").and_then(|v| v.str().map(String::from)).unwrap_or_else(|| "/".into());
            let m = me.clone();
            call(&me.bus, OBEX, &session, PROPS, "GetAll", Some(("org.bluez.obex.Session1",).to_variant()), 3000, move |r| {
                let from = r.ok().and_then(|v| v.get::<(Dict,)>()).and_then(|(d,)| d.get("Destination").and_then(|v| v.get::<String>()))
                    .and_then(|a| m.page.alias_for(&a)).unwrap_or_else(|| "another device".into());
                let info = if size > 0 { format!(" ({})", glib::format_size(size)) } else { String::new() };
                let body = format!("{name}{info}\nFrom {from}");
                let t = m.clone();
                m.page.ask("Receive this file?", &body, "Receive", None, NO, inv, move |_| Some(Some(t.receive(&path, name, from, size))));
            });
        });
    }

    /// Start following an accepted file; the answer is where obexd should write it.
    fn receive(self: &Rc<Self>, path: &str, name: String, from: String, size: u64) -> Variant {
        let temp = sys::obex_root().join(glib::uuid_string_random().replace('-', ""));
        let r = self.new_row(&name, "Receiving");
        let (me, src, r2) = (self.clone(), temp.clone(), r.clone());
        self.track(path, &r, size, move |good| {
            if !good {
                let _ = std::fs::remove_file(&src);
                me.page.host.toast("The file wasn't received");
                sys::history_add("received", &name, "", &from, false);
                return me.end_row(&r2, "Not received: cancelled or connection lost");
            }
            let wanted = name.clone();
            in_thread(move || sys::keep_received(&src, &wanted), move |saved| {
                let file = saved.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let shown = if file.is_empty() { name } else { base_name(&file) };
                sys::history_add("received", &shown, &file, &from, saved.is_ok());
                me.end_row(&r2, if saved.is_ok() { "Saved in Documents/Bluetooth" } else { "Received, but couldn't be saved" });
                me.page.host.toast(&saved.err().unwrap_or_else(|| format!("{shown} saved in Documents/Bluetooth")));
            });
        });
        (temp.to_string_lossy().as_ref(),).to_variant()
    }
}

fn base_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}
