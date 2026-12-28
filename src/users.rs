//! Users and groups.
use crate::core::*;
use crate::sys::{self, as_admin, as_admin_with, call, exec, read, try_sh, Res};
use crate::ui;
use adw::prelude::*;
use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Groups worth knowing, with what they allow.
const KNOWN: [(&str, &str); 14] = [("wireshark", "Capture network traffic"), ("dialout", "Serial ports, such as Arduino boards"), ("docker", "Docker. As powerful as an administrator."),
    ("libvirt", "Virtual machines"), ("kvm", "Fast virtual machines"), ("vboxusers", "USB devices in VirtualBox"), ("lpadmin", "Add and change printers"), ("scanner", "Scanners"),
    ("bluetooth", "Bluetooth"), ("netdev", "Networks"), ("video", "Cameras and graphics"), ("audio", "Sound devices"), ("plugdev", "USB drives"), ("adm", "Read the system's logs")];
/// What a new person needs for everyday use.
const EVERYDAY: &str = "audio video plugdev netdev bluetooth cdrom scanner users";

// ---------------------------------------------------------------- system ---
#[derive(Clone, Debug, PartialEq, Default)]
pub struct User {
    pub name: String,
    pub full: String,
    pub admin: bool,
    pub picture: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Group {
    pub name: String,
    pub id: u32,
    pub members: Vec<String>,
}

/// People have numbers from 1000 on; the rest belongs to the system.
fn person(id: u32) -> bool {
    (1000..60000).contains(&id)
}

pub fn parse_groups(text: &str) -> Vec<Group> {
    text.lines().filter_map(|l| {
        let p: Vec<&str> = l.split(':').collect();
        Some(Group { name: p.first()?.to_string(), id: p.get(2)?.parse().ok()?, members: p.get(3).unwrap_or(&"").split(',').filter(|m| !m.is_empty()).map(|m| m.to_string()).collect() })
    }).collect()
}

pub fn admin_group(groups: &[Group]) -> &'static str {
    if groups.iter().any(|g| g.name == "sudo") { "sudo" } else { "wheel" }
}

pub fn parse_users(text: &str, groups: &[Group]) -> Vec<User> {
    let admins = groups.iter().find(|g| g.name == admin_group(groups)).map(|g| g.members.clone()).unwrap_or_default();
    text.lines().filter_map(|l| {
        let p: Vec<&str> = l.split(':').collect();
        if p.len() < 7 || !person(p[2].parse().ok()?) || p[6].ends_with("nologin") || p[6].ends_with("/false") { return None }
        let full = p[4].split(',').next().unwrap_or("").trim();
        let own = Path::new("/var/lib/AccountsService/icons").join(p[0]);
        Some(User { name: p[0].into(), full: if full.is_empty() { p[0] } else { full }.into(), admin: admins.iter().any(|a| a == p[0]),
                    picture: [own, Path::new(p[5]).join(".face")].into_iter().find(|f| std::fs::File::open(f).is_ok()) })
    }).collect()
}

/// What is wrong with a new name for a person or a group?
pub fn wrong_name(name: &str, taken: &[String]) -> Option<String> {
    let mut c = name.chars();
    let ok = c.next().is_some_and(|f| f.is_ascii_lowercase()) && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '-' || x == '_');
    if !ok || name.len() > 31 {
        return Some("The name needs small letters a to z, and can have numbers, - and _ after the first letter".into());
    }
    taken.iter().any(|t| t == name).then(|| format!("“{name}” is already taken"))
}

pub fn wrong_full(name: &str) -> Option<String> {
    name.contains([':', ',', '\n']).then(|| "A name can't have : or ,".into())
}

fn wrong_password(a: &str, b: &str) -> Option<String> {
    if a.is_empty() {
        Some("Type a password".into())
    } else if a.contains(['\n', '\r']) {
        Some("A password can't have line breaks".into())
    } else if a != b {
        Some("The two passwords are different".into())
    } else {
        None
    }
}

/// If the password is refused, the half-made account goes away again.
const ADD: &str = r#"name=$1 full=$2 shell=$3; shift 3
useradd -m -s "$shell" -c "$full" "$name" </dev/null || exit 1
if ! chpasswd; then userdel -r "$name" 2>/dev/null; exit 1; fi
for g in "$@"; do if getent group "$g" >/dev/null; then usermod -aG "$g" "$name" </dev/null; fi; done
exit 0"#;

/// All changes to a person's groups with one question for the password. "+group" joins, "-group" leaves.
const GROUPS: &str = r#"set -e
name=$1; shift
for g in "$@"; do case $g in
  +*) gpasswd -a "$name" "${g#+}" >/dev/null ;;
  -*) gpasswd -d "$name" "${g#-}" >/dev/null ;;
esac; done"#;

fn add_user(name: &str, full: &str, password: &str, admin: Option<&str>) -> Res<()> {
    let shell = std::env::var("SHELL").ok().filter(|s| read("/etc/shells").lines().any(|l| l == s)).unwrap_or_else(|| "/bin/bash".into());
    let mut cmd = vec!["sh", "-c", ADD, "sh", name, full, &shell];
    cmd.extend(EVERYDAY.split(' '));
    cmd.extend(admin);
    as_admin_with(&cmd, Some(format!("{name}:{password}\n")))
}

fn change_groups(name: &str, changes: &[String]) -> Res<()> {
    let mut cmd = vec!["sh", "-c", GROUPS, "sh", name];
    cmd.extend(changes.iter().map(|c| c.as_str()));
    as_admin(&cmd)
}

/// One's own password goes through "passwd", which also changes the one of the saved passwords (keyring).
fn own_password(old: &str, new: &str) -> Res<()> {
    let o = exec(&["passwd"], Some(format!("{old}\n{new}\n{new}\n")), 60)?;
    if o.ok {
        return Ok(());
    }
    Err(passwd_error(&o.err))
}

pub fn passwd_error(text: &str) -> String {
    let t = text.to_lowercase();
    let find = |list: &[&str]| list.iter().any(|x| t.contains(x));
    if find(&["too short", "longer password"]) { "The new password is too short" }
    else if find(&["unchanged", "already used"]) { "That is the password you have now" }
    else if find(&["too simple", "too similar", "bad password", "palindrome", "case changes", "wrapped"]) { "The new password is too easy to guess" }
    else if find(&["manipulation", "authentication failure"]) { "The current password is wrong" }
    else { "The password was not changed" }.into()
}

/// A square picture for the login screen and the menu. The old one is kept once as ".face.bak".
fn set_picture(from: &Path) -> Res<()> {
    let text = |e: glib::Error| e.message().to_string();
    let p = Pixbuf::from_file(from).map_err(text)?;
    let p = p.apply_embedded_orientation().unwrap_or(p);
    let n = p.width().min(p.height());
    let square = p.new_subpixbuf((p.width() - n) / 2, (p.height() - n) / 2, n, n);
    let small = square.scale_simple(256, 256, InterpType::Bilinear).ok_or("The picture can't be read")?;
    let (face, new) = (glib::home_dir().join(".face"), glib::home_dir().join(".face.new"));
    let copy = glib::home_dir().join(".face.bak");
    if face.exists() && !copy.exists() { std::fs::copy(&face, &copy).map_err(|e| e.to_string())?; }
    small.savev(&new, "png", &[]).map_err(text)?;
    std::fs::rename(&new, &face).map_err(|e| e.to_string())?;
    // The login screen asks this service. Without it the file is enough.
    let (dest, me) = ("org.freedesktop.Accounts", glib::user_name().to_string_lossy().into_owned());
    if let Ok(v) = call(gio::BusType::System, dest, "/org/freedesktop/Accounts", dest, "FindUserByName", Some(&(me,).to_variant())) {
        let path = v.child_value(0).str().unwrap_or_default().to_string();
        call(gio::BusType::System, dest, &path, "org.freedesktop.Accounts.User", "SetIconFile", Some(&(face.to_string_lossy().into_owned(),).to_variant()))
            .map_err(|e| sys::dbus_text(&e))?;
    }
    Ok(())
}

// ------------------------------------------------------------------ page ---
#[derive(PartialEq, Default)]
pub struct State {
    users: Vec<User>,
    groups: Vec<Group>,
    me: String,
}

pub struct UsersPage {
    base: Base,
    avatar: adw::Avatar,
    name: gtk::Label,
    about: gtk::Label,
    others: adw::PreferencesGroup,
    other_rows: Rows,
    groups: adw::PreferencesGroup,
    group_rows: Rows,
    now: RefCell<State>,
}

impl Page for UsersPage {
    type State = State;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<State> + Send> {
        Box::new(|| {
            let groups = parse_groups(&try_sh(&["getent", "group"]));
            Ok(State { users: parse_users(&try_sh(&["getent", "passwd"]), &groups), groups, me: glib::user_name().to_string_lossy().into_owned() })
        })
    }
    fn show(self: &Rc<Self>, s: State) {
        if *self.now.borrow() == s {
            return;
        }
        if let Some(u) = s.users.iter().find(|u| u.name == s.me) {
            self.name.set_label(&u.full);
            self.about.set_label(&format!("{} · {}", u.name, kind(u.admin)));
            self.avatar.set_text(Some(&u.full));
            load(&self.avatar, u.picture.clone());
        }
        self.now.replace(s);
        self.draw();
    }
}

fn kind(admin: bool) -> &'static str {
    if admin { "Administrator" } else { "Standard" }
}

fn load(a: &adw::Avatar, picture: Option<PathBuf>) {
    let a = a.clone();
    // Read the file each time: a new picture can have the old name.
    in_thread(move || picture.and_then(|p| std::fs::read(p).ok()), move |b| {
        a.set_custom_image(b.and_then(|b| gdk::Texture::from_bytes(&glib::Bytes::from_owned(b)).ok()).as_ref());
    });
}

impl UsersPage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let (name, about) = (ui::label("", &["big-title"]), ui::label("", &["dim-label"]));
        let avatar = adw::Avatar::builder().size(ui::px(72.0)).show_initials(true).build();
        hero(&base.group("", ""), &[avatar.upcast_ref(), words(&[&name, &about]).upcast_ref()], false, 18.0);
        let g = base.group("Your account", "");
        let picture = open_row(&g, "Picture", "For the login screen and the app menu");
        let full = open_row(&g, "Name", "How you are called on the login screen. Asks for your password.");
        let password = open_row(&g, "Password", "For login, the lock screen and installing apps");
        let groups_row = open_row(&g, "Permissions", "Groups you belong to, such as for USB boards or virtual machines");
        base.find("Change password", &password);
        let others = base.group("Other people", "Everyone has their own files and settings");
        let button = |t: &str| gtk::Button::builder().child(&adw::ButtonContent::builder().icon_name("list-add-symbolic").label(t).build()).css_classes(["flat"]).build();
        let (add, add_group) = (button("Add person"), button("Add group"));
        others.set_header_suffix(Some(&add));
        base.find("Add user account", &others);
        let groups = base.group("Groups", "To share files with some people only");
        groups.set_header_suffix(Some(&add_group));
        let me = Rc::new(UsersPage { base, avatar, name, about, others, other_rows: Rows::default(), groups, group_rows: Rows::default(), now: RefCell::default() });
        let p = me.clone();
        picture.connect_activated(move |_| p.ask_picture());
        let p = me.clone();
        full.connect_activated(move |_| { let u = p.user(None); if let Some(u) = u { p.ask_name(u) } });
        let p = me.clone();
        password.connect_activated(move |_| p.ask_own_password());
        let p = me.clone();
        groups_row.connect_activated(move |_| { let u = p.user(None); if let Some(u) = u { p.ask_groups(u) } });
        let p = me.clone();
        add.connect_clicked(move |_| p.ask_new());
        let p = me.clone();
        add_group.connect_clicked(move |_| p.ask_group());
        me
    }

    fn user(&self, name: Option<&str>) -> Option<User> {
        let s = self.now.borrow();
        s.users.iter().find(|u| u.name == name.unwrap_or(&s.me)).cloned()
    }

    fn draw(self: &Rc<Self>) {
        let s = self.now.borrow();
        let mut rows: Vec<gtk::Widget> = s.users.iter().filter(|u| u.name != s.me).map(|u| {
            let e = adw::ExpanderRow::builder().use_markup(false).title(&u.full).subtitle(format!("{} · {}", u.name, kind(u.admin))).build();
            let a = adw::Avatar::builder().size(ui::px(36.0)).show_initials(true).text(&u.full).build();
            load(&a, u.picture.clone());
            e.add_prefix(&a);
            self.person_rows(&e, u);
            e.upcast()
        }).collect();
        if rows.is_empty() { rows.push(note_row("Only you use this computer").upcast()) }
        self.other_rows.set(&self.others, rows);
        // A person's own group has the person's name, and is not interesting.
        let mut rows: Vec<gtk::Widget> = s.groups.iter().filter(|g| person(g.id) && !s.users.iter().any(|u| u.name == g.name)).map(|g| {
            let r = row(&g.name, &if g.members.is_empty() { "Nobody yet".into() } else { g.members.join(", ") });
            r.add_prefix(&ui::image("system-users-symbolic"));
            let edit = ui::flat_button("document-edit-symbolic", "Who belongs to it");
            let (p, x) = (self.clone(), g.clone());
            edit.connect_clicked(move |_| p.ask_members(&x));
            r.add_suffix(&edit);
            let del = ui::flat_button("user-trash-symbolic", "Remove");
            let (p, n) = (self.clone(), g.name.clone());
            del.connect_clicked(move |_| {
                let (q, n) = (p.clone(), n.clone());
                confirm(&p.base.host.win, &format!("Remove the group {n}?"), "The people and their files stay.", "Remove", move || q.act(move || as_admin(&["groupdel", &n]), None));
            });
            r.add_suffix(&del);
            r.upcast()
        }).collect();
        if rows.is_empty() { rows.push(note_row("No groups of your own").upcast()) }
        self.group_rows.set(&self.groups, rows);
    }

    fn person_rows(self: &Rc<Self>, e: &adw::ExpanderRow, u: &User) {
        let admin = adw::SwitchRow::builder().use_markup(false).title("Administrator").subtitle("Can install apps and change the system").active(u.admin).build();
        let (p, x) = (self.clone(), u.clone());
        admin.connect_active_notify(move |r| {
            let on = r.is_active();
            if p.user(Some(&x.name)).is_none_or(|u| u.admin == on) { return }
            let (n, group) = (x.name.clone(), admin_group(&p.now.borrow().groups));
            let (q, r) = (p.clone(), r.clone());
            p.act_then(move || change_groups(&n, &[format!("{}{group}", if on { '+' } else { '-' })]), None, move |ok| if !ok {
                // Back to what it was. The page itself has nothing new to draw.
                r.set_active(!on);
                q.refresh();
            });
        });
        e.add_row(&admin);
        for (i, (t, s)) in [("Name", ""), ("Password", "Give them a new one"), ("Permissions", "Groups they belong to"), ("Remove", "")].into_iter().enumerate() {
            let r = row(t, s);
            r.set_activatable(true);
            r.add_suffix(&ui::image(if i == 3 { "user-trash-symbolic" } else { "go-next-symbolic" }));
            let (p, u) = (self.clone(), u.clone());
            r.connect_activated(move |_| match i {
                0 => p.ask_name(u.clone()),
                1 => p.ask_password(u.clone()),
                2 => p.ask_groups(u.clone()),
                _ => p.ask_remove(u.clone()),
            });
            e.add_row(&r);
        }
    }

    // --- questions
    fn ask_picture(self: &Rc<Self>) {
        let only = gtk::FileFilter::new();
        only.set_name(Some("Pictures"));
        only.add_pixbuf_formats();
        let d = gtk::FileDialog::builder().title("Choose a picture").default_filter(&only).build();
        let me = self.clone();
        d.open(Some(&self.base.host.win), gio::Cancellable::NONE, move |r| {
            let Some(f) = r.ok().and_then(|f| f.path()) else { return };
            let p = me.clone();
            me.act_then(move || set_picture(&f), Some("You have a new picture".into()), move |_| { p.now.take(); });
        });
    }

    fn ask_name(self: &Rc<Self>, u: User) {
        let me = self.clone();
        form(&self.base.host.win, "Name", &format!("The login name stays “{}”.", u.name), &[Ask::Text("Name", &u.full)], "Save", |f| wrong_full(&f[0]), move |f| {
            let (n, full) = (u.name.clone(), f[0].trim().to_string());
            me.act(move || as_admin(&["usermod", "-c", &full, &n]), None);
        });
    }

    fn ask_own_password(self: &Rc<Self>) {
        let me = self.clone();
        form(&self.base.host.win, "Change your password", "", &[Ask::Secret("Current password"), Ask::Secret("New password"), Ask::Secret("New password again")], "Change",
             |f| if f[0].is_empty() { Some("Type your current password".into()) } else { wrong_password(&f[1], &f[2]) },
             move |f| me.act(move || own_password(&f[0], &f[1]), Some("You have a new password".into())));
    }

    fn ask_password(self: &Rc<Self>, u: User) {
        let me = self.clone();
        form(&self.base.host.win, &format!("New password for {}", u.full), "Their saved passwords stay locked with the old one, so they will be asked for it once.",
             &[Ask::Secret("New password"), Ask::Secret("New password again")], "Change", |f| wrong_password(&f[0], &f[1]), move |f| {
            let line = format!("{}:{}\n", u.name, f[0]);
            me.act(move || as_admin_with(&["chpasswd"], Some(line)), Some("The password was changed".into()));
        });
    }

    fn ask_new(self: &Rc<Self>) {
        let (me, s) = (self.clone(), self.now.borrow());
        let mut taken: Vec<String> = s.groups.iter().map(|g| g.name.clone()).collect();
        taken.extend(try_sh(&["getent", "passwd"]).lines().filter_map(|l| l.split(':').next()).map(|n| n.to_string()));
        form(&self.base.host.win, "Add person", "", &[Ask::Text("Name", ""), Ask::Text("Login name, such as sara", ""), Ask::Secret("Password"), Ask::Secret("Password again"),
             Ask::Switch("Administrator", "Can install apps and change the system")], "Add",
             move |f| wrong_full(&f[0]).or_else(|| wrong_name(&f[1], &taken)).or_else(|| wrong_password(&f[2], &f[3])), move |f| {
            let admin = (!f[4].is_empty()).then(|| admin_group(&me.now.borrow().groups));
            let full = if f[0].trim().is_empty() { f[1].clone() } else { f[0].trim().to_string() };
            let text = format!("{full} can log in now");
            me.act(move || add_user(&f[1], &full, &f[2], admin), Some(text));
        });
    }

    fn ask_remove(self: &Rc<Self>, u: User) {
        let d = adw::AlertDialog::new(Some(&format!("Remove {}?", u.full)), Some(&format!("They can't log in any more. Their files are in /home/{}. Deleted files can't be brought back.", u.name)));
        d.add_responses(&[("no", "Cancel"), ("keep", "Remove, keep files"), ("all", "Remove and delete files")]);
        d.set_response_appearance("all", adw::ResponseAppearance::Destructive);
        d.set_prefer_wide_layout(true);
        let me = self.clone();
        d.connect_response(None, move |_, r| {
            let (n, all) = (u.name.clone(), r == "all");
            if all || r == "keep" {
                me.act(move || {
                    let r = if all { as_admin(&["userdel", "-r", &n]) } else { as_admin(&["userdel", &n]) };
                    r.map_err(|e| if e.contains("currently used") { "They are still logged in. Log them out first.".into() } else { e })
                }, Some(format!("{} was removed", u.full)));
            }
        });
        d.present(Some(&self.base.host.win));
    }

    fn ask_group(self: &Rc<Self>) {
        let me = self.clone();
        let taken: Vec<String> = self.now.borrow().groups.iter().map(|g| g.name.clone()).collect();
        form(&self.base.host.win, "Add group", "", &[Ask::Text("Name, such as family", "")], "Add", move |f| wrong_name(&f[0], &taken), move |f| {
            me.act(move || as_admin(&["groupadd", &f[0]]), None);
        });
    }

    /// The groups of one person.
    fn ask_groups(self: &Rc<Self>, u: User) {
        let s = self.now.borrow();
        let admin = admin_group(&s.groups);
        // The administrator switch has the most powerful one, and a person's own group can't be left.
        let mut all: Vec<&Group> = s.groups.iter().filter(|g| g.name != admin && g.name != "root" && !s.users.iter().any(|x| x.name == g.name)).collect();
        let place = |g: &Group| if person(g.id) { 0 } else { KNOWN.iter().position(|k| k.0 == g.name).map(|i| i + 1).unwrap_or(99) };
        all.sort_by_key(|g| (place(g), g.name.clone()));
        let items = all.iter().map(|g| (g.name.clone(), KNOWN.iter().find(|k| k.0 == g.name).map(|k| k.1).unwrap_or("").to_string(), g.members.contains(&u.name))).collect();
        let me = self.clone();
        checks(&self.base.host.win, &format!("Permissions of {}", u.full), "Asks for your password. Works after the next login.", items, move |changes| {
            let (n, list) = (u.name.clone(), changes.into_iter().map(|(g, on)| format!("{}{g}", if on { '+' } else { '-' })).collect::<Vec<_>>());
            me.act(move || change_groups(&n, &list), Some("Saved. It works after the next login.".into()));
        });
    }

    /// The people of one group.
    fn ask_members(self: &Rc<Self>, g: &Group) {
        let s = self.now.borrow();
        let items = s.users.iter().map(|u| (u.name.clone(), u.full.clone(), g.members.contains(&u.name))).collect();
        let (me, name, old) = (self.clone(), g.name.clone(), g.members.clone());
        checks(&self.base.host.win, &format!("People in {}", g.name), "Asks for your password. Works after their next login.", items, move |changes| {
            let mut list = old.clone();
            list.retain(|m| !changes.iter().any(|c| c.0 == *m));
            list.extend(changes.into_iter().filter(|c| c.1).map(|c| c.0));
            let (n, list) = (name.clone(), list.join(","));
            me.act(move || as_admin(&["gpasswd", "-M", &list, &n]), Some("Saved. It works after their next login.".into()));
        });
    }
}

/// A list of switches that is saved in one go. Items are a name, a note and whether it is on; `done` gets only what changed.
fn checks(win: &adw::ApplicationWindow, title: &str, note: &str, items: Vec<(String, String, bool)>, done: impl Fn(Vec<(String, bool)>) + 'static) {
    let d = adw::Dialog::builder().title(title).content_width(ui::px(460.0)).content_height(ui::px(560.0)).build();
    let (page, g, save) = (adw::PreferencesPage::new(), group("", note), ui::text_button("Save"));
    page.add(&g);
    save.add_css_class("suggested-action");
    let rows: Vec<(String, bool, adw::SwitchRow)> = items.into_iter().map(|(n, s, on)| {
        let r = adw::SwitchRow::builder().use_markup(false).title(&n).subtitle(&s).active(on).build();
        g.add(&r);
        (n, on, r)
    }).collect();
    let (head, view) = (adw::HeaderBar::new(), adw::ToolbarView::new());
    head.pack_start(&save);
    view.add_top_bar(&head);
    view.set_content(Some(&page));
    d.set_child(Some(&view));
    let dialog = d.clone();
    save.connect_clicked(move |_| {
        dialog.close();
        let changed: Vec<(String, bool)> = rows.iter().filter(|r| r.1 != r.2.is_active()).map(|r| (r.0.clone(), r.2.is_active())).collect();
        if !changed.is_empty() { done(changed) }
    });
    d.present(Some(win));
}
