//! A newer version of the app: the notice under the sidebar, and the window that says what is new.
use crate::core::in_thread;
use crate::sys::{self, Res};
use crate::{ui, update};
use adw::prelude::*;
use gtk::{glib, pango};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

const MINE: &str = env!("CARGO_PKG_VERSION");
const DAY: i64 = 24 * 3600;

/// Every version newer than this one, the newest first, with its notes as written on GitHub.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct News(pub Vec<(String, String)>);

impl News {
    /// From GitHub's list of releases. Drafts and trial versions don't count.
    pub fn read(list: &Value, mine: &str) -> News {
        let mut v: Vec<(String, String)> = list.as_array().into_iter().flatten()
            .filter(|r| r["draft"] != true && r["prerelease"] != true)
            .map(|r| (r["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string(), r["body"].as_str().unwrap_or("").to_string()))
            .filter(|r| sys::newer(&r.0, mine)).collect();
        v.sort_by(|a, b| {
            if sys::newer(&a.0, &b.0) {
                std::cmp::Ordering::Less
            } else if sys::newer(&b.0, &a.0) {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
        News(v)
    }
    pub fn newest(&self) -> Option<&str> {
        self.0.first().map(|n| n.0.as_str())
    }
}

/// The notes as lines of Pango markup, without the part on how to install.
pub fn lines(notes: &str) -> Vec<String> {
    notes.lines().map(str::trim).take_while(|l| !l.trim_start_matches(['#', '*', ' ']).starts_with("Install")).filter(|l| !l.is_empty()).map(|l| {
        let (dot, l) = match l.strip_prefix("- ").or(l.strip_prefix("* ")) { Some(r) => ("•  ", r), None => ("", l.trim_start_matches(['#', ' '])) };
        let safe = glib::markup_escape_text(l).to_string();
        let nice = pairs(&pairs(&safe, "**", "b"), "`", "tt");
        format!("{dot}{}", if pango::parse_markup(&nice, '\0').is_ok() { nice } else { safe })
    }).collect()
}

/// "a **b** c" to "a <b>b</b> c". One without a partner stays as it is.
fn pairs(text: &str, mark: &str, tag: &str) -> String {
    let parts: Vec<&str> = text.split(mark).collect();
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        out += &if i % 2 == 0 { p.to_string() } else if last { format!("{mark}{p}") } else { format!("<{tag}>{p}</{tag}>") };
    }
    out
}

fn kept() -> PathBuf {
    glib::user_cache_dir().join("xettings-news.json")
}

/// Ask GitHub now, and remember the answer.
pub fn ask() -> Res<News> {
    let list = sys::app_releases()?;
    let short: Vec<Value> = list.as_array().into_iter().flatten()
        .map(|r| json!({"tag_name": r["tag_name"], "body": r["body"], "draft": r["draft"], "prerelease": r["prerelease"]})).collect();
    let _ = sys::write_file(&kept(), &json!({"at": sys::now(), "list": short}).to_string());
    Ok(News::read(&list, MINE))
}

/// The last answer, or a new one when that is a day old. Without internet the old one is still good.
fn daily() -> News {
    if !sys::prefs().news { return News::default() }
    let old = sys::load_json(&kept());
    let age = sys::now() - old["at"].as_i64().unwrap_or(0);
    if !(0..DAY).contains(&age) {
        if let Ok(n) = ask() { return n }
    }
    News::read(&old["list"], MINE)
}

thread_local! {
    static CARD: RefCell<Option<(gtk::Revealer, gtk::Label)>> = const { RefCell::new(None) };
    static FOUND: RefCell<News> = const { RefCell::new(News(Vec::new())) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Show the notice, or hide it when there is nothing new.
pub fn set(n: News) {
    CARD.with_borrow(|c| if let Some((r, l)) = c {
        if let Some(v) = n.newest() { l.set_label(&format!("What's new in {v}")) }
        r.set_visible(n.newest().is_some());
        r.set_reveal_child(n.newest().is_some());
    });
    FOUND.set(n);
}

/// Each time Settings is opened.
pub fn look() {
    if BUSY.replace(true) { return }
    in_thread(daily, |n| {
        BUSY.set(false);
        set(n);
    });
}

pub fn card(win: &adw::ApplicationWindow) -> gtk::Revealer {
    let b = ui::hbox(12);
    b.append(&ui::badge("software-update-available-symbolic", "wifi", true));
    let words = ui::vbox(1);
    words.set_valign(gtk::Align::Center);
    let below = ui::label("", &["side-status"]);
    words.append(&ui::label("Update available", &["news-title"]));
    words.append(&below);
    words.set_hexpand(true);
    b.append(&words);
    b.append(&ui::image("go-next-symbolic"));
    let button = gtk::Button::builder().child(&b).css_classes(["news"]).margin_start(8).margin_end(8).margin_top(6).margin_bottom(8).build();
    button.update_property(&[gtk::accessible::Property::Label("Update available, see what's new")]);
    let w = win.clone();
    button.connect_clicked(move |_| show(&w));
    let r = gtk::Revealer::builder().child(&button).transition_type(gtk::RevealerTransitionType::SlideUp).visible(false).build();
    CARD.set(Some((r.clone(), below)));
    r
}

/// What the newer versions bring.
pub fn show(win: &impl IsA<gtk::Widget>) {
    let n = FOUND.with_borrow(|n| n.clone());
    // With the daily look switched off, only the button on the System page remembers.
    let n = if n.0.is_empty() { News::read(&sys::load_json(&kept())["list"], MINE) } else { n };
    let Some(newest) = n.newest() else { return };
    let d = adw::Dialog::builder().title("What's new").content_width(ui::px(500.0)).build();
    let all = ui::vbox(ui::px(16.0));
    all.add_css_class("news-page");
    let top = ui::hbox(16);
    let icon = ui::badge("software-update-available-symbolic", "wifi", false);
    icon.set_pixel_size(ui::px(28.0));
    let head = ui::vbox(2);
    head.set_valign(gtk::Align::Center);
    head.append(&ui::label(&format!("Xettings {newest}"), &["title-2"]));
    head.append(&ui::label(&format!("You have {MINE}"), &["dim-label"]));
    top.append(&icon);
    top.append(&head);
    all.append(&top);
    for (version, notes) in &n.0 {
        let part = ui::vbox(8);
        if n.0.len() > 1 { part.append(&ui::label(&format!("Version {version}"), &["heading"])) }
        let mut text = lines(notes);
        if text.is_empty() { text.push("Small improvements".into()) }
        for line in text {
            let l = gtk::Label::builder().label(&line).use_markup(true).wrap(true).wrap_mode(pango::WrapMode::WordChar).xalign(0.0).build();
            part.append(&l);
        }
        all.append(&part);
    }
    let bar = ui::hbox(8);
    bar.set_halign(gtk::Align::End);
    let here = update::possible();
    let (later, page, get) = (ui::text_button("Later"), ui::text_button("Open the download page"), ui::text_button(if here { "Install update" } else { "Download" }));
    get.add_css_class("suggested-action");
    page.set_visible(false); // the other way, when the update fails
    let (spin, state) = (adw::Spinner::new(), ui::label("Settings will close and open again. Everything you set up stays.", &["dim-label"]));
    spin.set_visible(false);
    state.set_wrap(true);
    state.set_hexpand(true);
    let busy = ui::hbox(10);
    busy.set_visible(here); // there from the start: the window doesn't grow later
    busy.append(&spin);
    busy.append(&state);
    let foot = ui::vbox(8);
    foot.add_css_class("news-bar");
    foot.append(&busy);
    for b in [&later, &page, &get] { bar.append(b) }
    foot.append(&bar);
    let x = d.clone();
    later.connect_clicked(move |_| { x.close(); });
    let open = |x: adw::Dialog| move || {
        let _ = sys::launch(&["xdg-open", concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest")]);
        x.close();
    };
    let o = open(d.clone());
    page.connect_clicked(move |_| o());
    if here {
        let (x, version) = (d.clone(), newest.to_string());
        // What happens now, and whether it still goes on. Until it is over the window can't be closed.
        let tell = Rc::new(move |text: &str, on: bool| {
            for b in [&later, &page] { b.set_sensitive(!on) }
            x.set_can_close(!on);
            spin.set_visible(on);
            page.set_visible(!on);
            state.set_label(text);
        });
        get.connect_clicked(move |b| {
            let (b, tell, v) = (b.clone(), tell.clone(), version.clone());
            b.set_sensitive(false);
            tell("Downloading…", true);
            let end = { let (b, tell) = (b.clone(), tell.clone()); move |r: Res<()>| if let Err(e) = r {
                tell(&e, false);
                b.set_label("Try again");
                b.set_sensitive(true);
            } };
            in_thread(move || update::fetch(&v), move |r| match r {
                Ok(new) => {
                    tell("Installing… Settings will open again by itself.", true);
                    in_thread(move || update::install(&new), end);
                }
                Err(e) => end(Err(e)),
            });
        });
    } else {
        let o = open(d.clone());
        get.connect_clicked(move |_| o());
    }
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&gtk::ScrolledWindow::builder().child(&all).hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true).max_content_height(ui::px(440.0)).build()));
    view.add_bottom_bar(&foot);
    d.set_child(Some(&view));
    ui::hand(&view);
    d.present(Some(win));
    get.grab_focus();
}
