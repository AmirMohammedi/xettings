//! A soft change of the whole desktop: a picture of the screen as it was lies on top while the theme
//! changes below it, then fades away. The X server does the work, so it costs next to nothing.
use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CStr};
use std::time::{Duration, Instant};

type Display = *mut c_void;

/// XSetWindowAttributes of Xlib.
#[repr(C)]
#[derive(Default)]
struct Attributes {
    background_pixmap: c_ulong,
    background_pixel: c_ulong,
    border_pixmap: c_ulong,
    border_pixel: c_ulong,
    bit_gravity: c_int,
    win_gravity: c_int,
    backing_store: c_int,
    backing_planes: c_ulong,
    backing_pixel: c_ulong,
    save_under: c_int,
    event_mask: c_long,
    do_not_propagate_mask: c_long,
    override_redirect: c_int,
    colormap: c_ulong,
    cursor: c_ulong,
}

#[link(name = "X11")]
extern "C" {
    fn XOpenDisplay(name: *const i8) -> *mut c_void;
    fn XCloseDisplay(d: Display) -> c_int;
    fn XDefaultRootWindow(d: *mut c_void) -> c_ulong;
    fn XDefaultScreen(d: Display) -> c_int;
    fn XDefaultDepth(d: Display, screen: c_int) -> c_int;
    fn XDisplayWidth(d: Display, screen: c_int) -> c_int;
    fn XDisplayHeight(d: Display, screen: c_int) -> c_int;
    fn XInternAtom(d: Display, name: *const c_char, only_if_exists: c_int) -> c_ulong;
    fn XGetSelectionOwner(d: Display, selection: c_ulong) -> c_ulong;
    fn XCreatePixmap(d: Display, w: c_ulong, width: c_uint, height: c_uint, depth: c_uint) -> c_ulong;
    fn XFreePixmap(d: Display, p: c_ulong) -> c_int;
    fn XCreateGC(d: Display, w: c_ulong, mask: c_ulong, values: *mut c_void) -> *mut c_void;
    fn XFreeGC(d: Display, gc: *mut c_void) -> c_int;
    fn XSetSubwindowMode(d: Display, gc: *mut c_void, mode: c_int) -> c_int;
    fn XCopyArea(d: Display, from: c_ulong, to: c_ulong, gc: *mut c_void, x: c_int, y: c_int, w: c_uint, h: c_uint, tx: c_int, ty: c_int) -> c_int;
    fn XCreateWindow(d: Display, parent: c_ulong, x: c_int, y: c_int, w: c_uint, h: c_uint, border: c_uint, depth: c_int, class: c_uint,
                     visual: *mut c_void, mask: c_ulong, attributes: *mut Attributes) -> c_ulong;
    fn XChangeProperty(d: Display, w: c_ulong, name: c_ulong, kind: c_ulong, format: c_int, mode: c_int, data: *const c_ulong, n: c_int) -> c_int;
    fn XClearWindow(d: Display, w: c_ulong) -> c_int;
    fn XMapRaised(d: Display, w: c_ulong) -> c_int;
    fn XSync(d: Display, discard: c_int) -> c_int;
}

#[link(name = "Xext")]
extern "C" {
    fn XShapeCombineRectangles(d: Display, w: c_ulong, kind: c_int, x: c_int, y: c_int, rects: *const c_void, n: c_int, op: c_int, order: c_int);
}

/// The screen as it was. Dropping it takes it away, also when something goes wrong.
pub struct Fade {
    d: Display,
    window: c_ulong,
    opacity: c_ulong,
}

impl Fade {
    /// Nothing without a screen, or when the window manager can't blend windows.
    pub fn cover() -> Option<Self> {
        let atom = |d, name: &CStr| unsafe { XInternAtom(d, name.as_ptr(), 0) };
        // SAFETY: the display is checked, all ids come from it, and the attributes live until the call returns.
        unsafe {
            let d = XOpenDisplay(std::ptr::null());
            if d.is_null() {
                return None;
            }
            if XGetSelectionOwner(d, atom(d, c"_NET_WM_CM_S0")) == 0 {
                XCloseDisplay(d);
                return None;
            }
            let (root, screen) = (XDefaultRootWindow(d), XDefaultScreen(d));
            let (raw_w, raw_h) = (XDisplayWidth(d, screen), XDisplayHeight(d, screen));
            if raw_w <= 0 || raw_h <= 1 {
                XCloseDisplay(d);
                return None;
            }
            let (w, h) = (raw_w as c_uint, raw_h as c_uint);
            let picture = XCreatePixmap(d, root, w, h, XDefaultDepth(d, screen) as c_uint);
            let gc = XCreateGC(d, root, 0, std::ptr::null_mut());
            if gc.is_null() {
                XFreePixmap(d, picture);
                XCloseDisplay(d);
                return None;
            }
            XSetSubwindowMode(d, gc, 1); // with all windows
            XCopyArea(d, root, picture, gc, 0, 0, w, h, 0, 0);
            XFreeGC(d, gc);
            let mut a = Attributes { background_pixmap: picture, override_redirect: 1, ..Default::default() };
            // One row less: the window manager doesn't blend a window that covers exactly the whole screen.
            let window = XCreateWindow(d, root, 0, 0, w, h - 1, 0, 0, 1, std::ptr::null_mut(), 1 | 1 << 9, &mut a);
            XFreePixmap(d, picture);
            XShapeCombineRectangles(d, window, 2, 0, 0, std::ptr::null(), 0, 0, 0); // clicks go through
            let me = Fade { d, window, opacity: atom(d, c"_NET_WM_WINDOW_OPACITY") };
            me.set(1.0);
            XMapRaised(d, window);
            XSync(d, 0);
            Some(me)
        }
    }

    fn set(&self, v: f64) {
        let v = (v.clamp(0.0, 1.0) * u32::MAX as f64) as c_ulong;
        // SAFETY: the display is open; 6 is CARDINAL and 32-bit values are passed as longs.
        unsafe {
            XChangeProperty(self.d, self.window, self.opacity, 6, 32, 0, &v, 1);
            XClearWindow(self.d, self.window); // drawn again, or only parts of the screen would change
            XSync(self.d, 0);
        }
    }

    /// Give the programs a moment to redraw, then fade.
    pub fn reveal(self) {
        std::thread::sleep(Duration::from_millis(360));
        let (start, long) = (Instant::now(), 0.45);
        loop {
            let t = start.elapsed().as_secs_f64() / long;
            if t >= 1.0 {
                return;
            }
            self.set(left(t));
            std::thread::sleep(Duration::from_millis(12));
        }
    }
}

/// How much of the old picture is left: slow at both ends.
pub fn left(t: f64) -> f64 {
    1.0 - t * t * (3.0 - 2.0 * t)
}

impl Drop for Fade {
    fn drop(&mut self) {
        // SAFETY: opened in cover() and closed only here. It frees the window and the picture as well.
        unsafe { XCloseDisplay(self.d) };
    }
}
