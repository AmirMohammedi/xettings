//! Mouse and touchpad. The devices say how they are set; changes go through XFCE, which also remembers them.
use crate::core::*;
use crate::sys::{xf_get, xf_ints, xf_set, Res};
use adw::prelude::*;
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int, c_long, c_uchar, c_ulong, c_void, CStr, CString};
use std::rc::Rc;
use std::time::Duration;

const DOUBLE: [(i64, &str); 4] = [(250, "Fast"), (400, "Medium"), (600, "Slow"), (900, "Very slow")];

// ---------------------------------------------------------------- system ---
#[repr(C)]
struct XiDevice {
    id: c_int,
    name: *const c_char,
    kind: c_int,
    attachment: c_int,
    enabled: c_int,
    classes: c_int,
    list: *mut c_void,
}

#[link(name = "X11")]
extern "C" {
    fn XOpenDisplay(name: *const c_char) -> *mut c_void;
    fn XCloseDisplay(d: *mut c_void) -> c_int;
    fn XInternAtom(d: *mut c_void, name: *const c_char, only_if_exists: c_int) -> c_ulong;
    fn XFree(p: *mut c_void) -> c_int;
}

#[link(name = "Xi")]
extern "C" {
    fn XIQueryDevice(d: *mut c_void, id: c_int, count: *mut c_int) -> *mut XiDevice;
    fn XIFreeDeviceInfo(p: *mut XiDevice);
    fn XIGetProperty(d: *mut c_void, id: c_int, property: c_ulong, offset: c_long, length: c_long, delete: c_int, kind: c_ulong, got_kind: *mut c_ulong,
                     format: *mut c_int, count: *mut c_ulong, left: *mut c_ulong, data: *mut *mut c_uchar) -> c_int;
}

/// How a mouse or a touchpad is set now.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Device {
    pub name: String,
    pub product: Vec<i32>,
    pub on: bool,
    /// None for a mouse
    pub tap: Option<bool>,
    /// -1 to 1
    pub speed: f64,
    pub flat: bool,
    pub natural: bool,
    pub left: bool,
    pub typing: bool,
    pub drag: bool,
    pub edge: bool,
    pub fingers: bool,
    /// Off while a mouse is plugged in. None when it can't do that.
    pub alone: Option<bool>,
}

pub fn devices() -> Vec<Device> {
    // SAFETY: the display is checked and closed at the end; the list and every value are only read within
    // the sizes X reports and freed once; an unset property gives a count of 0.
    unsafe {
        let d = XOpenDisplay(std::ptr::null());
        if d.is_null() {
            return vec![];
        }
        let mut n = 0;
        let list = XIQueryDevice(d, 0, &mut n);
        let mut all = vec![];
        for i in 0..if list.is_null() || n <= 0 { 0 } else { n as usize } {
            let x = &*list.add(i);
            let get = |name: &str| -> Option<Vec<i32>> {
                let atom = XInternAtom(d, CString::new(name).ok()?.as_ptr(), 1);
                if atom == 0 { return None }
                let (mut kind, mut format, mut count, mut left, mut data) = (0, 0, 0, 0, std::ptr::null_mut());
                if XIGetProperty(d, x.id, atom, 0, 16, 0, 0, &mut kind, &mut format, &mut count, &mut left, &mut data) != 0 || data.is_null() { return None }
                let v = match format {
                    8 => Some((0..count as usize).map(|i| *data.add(i) as i32).collect()),
                    32 => Some((0..count as usize).map(|i| (data as *const i32).add(i).read_unaligned()).collect()),
                    _ => None,
                };
                XFree(data as *mut c_void);
                v.filter(|v: &Vec<i32>| !v.is_empty())
            };
            // 3 is a pointer in use, 5 one that is switched off. Only things that move the pointer have a speed.
            if x.kind != 3 && x.kind != 5 { continue }
            let Some(speed) = get("libinput Accel Speed") else { continue };
            let at = |name: &str, i: usize| get(name).and_then(|v| v.get(i).copied()) == Some(1);
            let name = if x.name.is_null() { String::new() } else { CStr::from_ptr(x.name).to_string_lossy().into_owned() };
            all.push(Device { name, product: get("Device Product ID").unwrap_or_default(),
                on: at("Device Enabled", 0), tap: get("libinput Tapping Enabled").map(|v| v[0] == 1), speed: f32::from_bits(speed[0] as u32) as f64,
                flat: at("libinput Accel Profile Enabled", 1), natural: at("libinput Natural Scrolling Enabled", 0), left: at("libinput Left Handed Enabled", 0),
                typing: at("libinput Disable While Typing Enabled", 0), drag: at("libinput Tapping Drag Enabled", 0), edge: at("libinput Scroll Method Enabled", 1),
                fingers: at("libinput Click Method Enabled", 1),
                alone: at("libinput Send Events Modes Available", 1).then(|| at("libinput Send Events Mode Enabled", 1)) });
        }
        if !list.is_null() { XIFreeDeviceInfo(list) }
        XCloseDisplay(d);
        real(all)
    }
}

/// Many touchpads also show up as a mouse that isn't there.
pub fn real(all: Vec<Device>) -> Vec<Device> {
    let pads: Vec<Vec<i32>> = all.iter().filter(|d| d.tap.is_some()).map(|d| d.product.clone()).collect();
    all.into_iter().filter(|d| d.tap.is_some() || d.product.is_empty() || !pads.contains(&d.product)).collect()
}

/// The name XFCE keeps a device under.
pub fn xfce_name(name: &str) -> String {
    name.chars().filter_map(|c| match c {
        ' ' => Some('_'),
        c if c.is_ascii_alphanumeric() || c == '-' || c == '_' => Some(c),
        _ => None,
    }).collect()
}

/// One change to one device.
#[derive(Clone, Copy)]
pub enum Change {
    On(bool),
    Speed(f64),
    Flat(bool),
    Natural(bool),
    Left(bool),
    Tap(bool),
    Drag(bool),
    Typing(bool),
    Edge(bool),
    Fingers(bool),
    Alone(bool),
}

fn change(names: &[String], c: Change) -> Res<()> {
    let ch = "pointers";
    for n in names {
        let n = format!("/{}", xfce_name(n));
        let int = |p: &str, on: bool| xf_set(ch, &format!("{n}/Properties/{p}"), "int", if on { "1" } else { "0" });
        let either = |p: &str, second: bool, len: usize| xf_ints(ch, &format!("{n}/Properties/{p}"), &[!second as i64, second as i64, 0][..len]);
        match c {
            Change::On(on) => int("Device_Enabled", on),
            // XFCE counts from 0 to 10.
            Change::Speed(v) => xf_set(ch, &format!("{n}/Acceleration"), "double", &format!("{:.2}", (v + 1.0) * 5.0)),
            Change::Flat(on) => either("libinput_Accel_Profile_Enabled", on, 3),
            Change::Natural(on) => xf_set(ch, &format!("{n}/ReverseScrolling"), "bool", &on.to_string()),
            Change::Left(on) => xf_set(ch, &format!("{n}/RightHanded"), "bool", &(!on).to_string()),
            Change::Tap(on) => int("libinput_Tapping_Enabled", on),
            Change::Drag(on) => int("libinput_Tapping_Drag_Enabled", on),
            Change::Typing(on) => int("libinput_Disable_While_Typing_Enabled", on),
            Change::Edge(on) => either("libinput_Scroll_Method_Enabled", on, 3),
            Change::Fingers(on) => either("libinput_Click_Method_Enabled", on, 2),
            Change::Alone(on) => xf_ints(ch, &format!("{n}/Properties/libinput_Send_Events_Mode_Enabled"), &[0, on as i64]),
        }?;
    }
    std::thread::sleep(Duration::from_millis(250)); // XFCE needs a moment before the device can be read again
    Ok(())
}

// ------------------------------------------------------------------ page ---
pub struct State {
    all: Vec<Device>,
    double: i64,
}

/// What a mouse and a touchpad have in common.
struct Part {
    group: adw::PreferencesGroup,
    speed: Slider,
    flat: Toggle,
    natural: Toggle,
    left: Toggle,
    names: RefCell<Vec<String>>,
}

impl Part {
    fn new(base: &Base, title: &str, natural: &str) -> Self {
        let group = base.group(title, "");
        let speed = Slider::new(&group, "Pointer speed", "input-mouse-symbolic", 0.0);
        Part { flat: Toggle::new(&group, "Pointer precision", "Moves farther when you move fast. Many players turn it off."), natural: Toggle::new(&group, "Reverse scrolling", natural),
               left: Toggle::new(&group, "Left-handed", "Swap the left and right buttons"), group, speed, names: RefCell::default() }
    }
    fn show(&self, all: &[&Device]) {
        self.names.replace(all.iter().map(|d| d.name.clone()).collect());
        let Some(d) = all.first() else { return };
        self.speed.put((d.speed + 1.0) * 50.0);
        self.flat.set(!d.flat);
        self.natural.set(d.natural);
        self.left.set(d.left);
    }
}

pub struct MousePage {
    base: Base,
    top: adw::PreferencesGroup,
    mouse: Part,
    pad: Part,
    none: adw::PreferencesGroup,
    on: Toggle,
    alone: Toggle,
    tap: Toggle,
    drag: Toggle,
    typing: Toggle,
    edge: Combo,
    fingers: Combo,
    double: Combo,
    mice: Cell<usize>,
}

impl Page for MousePage {
    type State = State;
    fn base(&self) -> &Base {
        &self.base
    }
    fn reader(&self) -> Box<dyn FnOnce() -> Res<State> + Send> {
        Box::new(|| Ok(State { all: devices(), double: xf_get("xsettings", "/Net/DoubleClickTime").and_then(|v| v.parse().ok()).unwrap_or(400) }))
    }
    fn show(self: &Rc<Self>, s: State) {
        let (pads, mice): (Vec<&Device>, Vec<&Device>) = s.all.iter().partition(|d| d.tap.is_some());
        self.mice.set(mice.iter().filter(|m| m.on).count());
        self.mouse.show(&mice);
        self.pad.show(&pads);
        self.mouse.group.set_visible(!mice.is_empty());
        self.mouse.group.set_description(Some(&mice.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ")));
        self.none.set_visible(mice.is_empty());
        self.top.set_visible(!pads.is_empty());
        self.pad.group.set_visible(!pads.is_empty());
        if let Some(p) = pads.first() {
            self.on.set(p.on);
            self.alone.row.set_visible(p.alone.is_some());
            self.alone.set(p.alone == Some(true));
            self.tap.set(p.tap == Some(true));
            self.drag.set(p.drag);
            self.drag.row.set_sensitive(p.on && p.tap == Some(true));
            self.typing.set(p.typing);
            self.edge.set(Some(p.edge as usize));
            self.fingers.set(Some(p.fingers as usize));
            for w in [self.alone.row.upcast_ref::<gtk::Widget>(), self.tap.row.upcast_ref(), self.typing.row.upcast_ref(), self.edge.row.upcast_ref(), self.fingers.row.upcast_ref(),
                      self.pad.speed.row.upcast_ref(), self.pad.flat.row.upcast_ref(), self.pad.natural.row.upcast_ref(), self.pad.left.row.upcast_ref()] {
                w.set_sensitive(p.on);
            }
        }
        self.double.set((0..DOUBLE.len()).min_by_key(|i| (DOUBLE[*i].0 - s.double).abs()));
    }
}

impl MousePage {
    pub fn new(host: &Rc<Host>) -> Rc<Self> {
        let base = Base::new(host);
        let top = base.group("", "");
        let on = Toggle::new(&top, "Touchpad", "").top("input-touchpad-symbolic", "mouse");
        let alone = Toggle::new(&top, "Turn it off while a mouse is connected", "");
        let pad = Part::new(&base, "Touchpad", "The page follows your fingers, like on a phone");
        let g = &pad.group;
        let tap = Toggle::new(g, "Tap to click", "Two fingers for a right click, three for a middle click");
        let drag = Toggle::new(g, "Tap and drag", "Tap, then touch again and move");
        let typing = Toggle::new(g, "Ignore it while typing", "So your palm doesn't move the pointer");
        let edge = Combo::new(g, "Scroll with", "", &["Two fingers", "The right edge"]);
        let fingers = Combo::new(g, "Right click by pressing", "", &["The right corner", "Two fingers"]);
        let mouse = Part::new(&base, "Mouse", "The page moves with the wheel, like on a phone");
        let none = base.group("Mouse", "");
        none.add(&note_row("Connect a mouse to change its speed, wheel and buttons"));
        let g = base.group("Pointer", "");
        let double = Combo::new(&g, "Double-click speed", "How fast the second click must follow", &DOUBLE.map(|d| d.1));
        let size = open_row(&g, "Pointer size", "On the Appearance page");
        let h = host.clone();
        size.connect_activated(move |_| h.go("appearance"));
        base.find("Natural scrolling", &pad.natural.row);
        let me = Rc::new(MousePage { base, top, mouse, pad, none, on, alone, tap, drag, typing, edge, fingers, double, mice: Cell::new(0) });
        me.connect();
        me.every(3); // a mouse can come and go
        me
    }

    fn set(self: &Rc<Self>, pad: bool, c: Change) {
        let names = if pad { &self.pad } else { &self.mouse }.names.borrow().clone();
        self.act(move || change(&names, c), None);
    }

    fn connect(self: &Rc<Self>) {
        for (pad, part) in [(true, &self.pad), (false, &self.mouse)] {
            let p = self.clone();
            part.speed.connect(move |v| p.set(pad, Change::Speed(v / 50.0 - 1.0)));
            for (t, f) in [(&part.flat, (|on| Change::Flat(!on)) as fn(bool) -> Change), (&part.natural, Change::Natural), (&part.left, Change::Left)] {
                let p = self.clone();
                t.connect(move |on| p.set(pad, f(on)));
            }
        }
        for (t, f) in [(&self.tap, Change::Tap as fn(bool) -> Change), (&self.drag, Change::Drag), (&self.typing, Change::Typing), (&self.alone, Change::Alone)] {
            let p = self.clone();
            t.connect(move |on| p.set(true, f(on)));
        }
        for (c, f) in [(&self.edge, Change::Edge as fn(bool) -> Change), (&self.fingers, Change::Fingers)] {
            let p = self.clone();
            c.connect(move |i| p.set(true, f(i == 1)));
        }
        let p = self.clone();
        self.on.connect(move |on| {
            if on || p.mice.get() > 0 {
                return p.set(true, Change::On(on));
            }
            // Nobody should lose the only pointer by accident.
            p.on.set(true);
            let q = p.clone();
            confirm(&p.base.host.win, "Turn off the touchpad?", "No mouse is connected, so you would only have the keyboard. To turn it on again, open this page and use Tab and Space.",
                    "Turn off", move || q.set(true, Change::On(false)));
        });
        let p = self.clone();
        self.double.connect(move |i| if let Some(d) = DOUBLE.get(i) { p.act(move || xf_set("xsettings", "/Net/DoubleClickTime", "int", &d.0.to_string()), None) });
    }
}
