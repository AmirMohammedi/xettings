//! Settings for XFCE, and the menus of its top bar.
//!
//! xettings [home|wifi|bluetooth|hotspot|appearance|display|sound|power|keyboard|mouse|region|users|startup|apps|storage|system]
//! xettings --menu wifi|bluetooth|hotspot|sound|battery|clipboard   a menu of the top bar, or Win+V
//! xettings --leave [lock|sleep|hibernate|switch|logout|restart|shutdown]   the power menu, or straight away
//! xettings --wifi-menu --ready     starts the program without showing anything
//! xettings --volume up|down|mute|mic, --media play|next|previous|stop   for the keyboard
//! xettings --look light|dark|auto [COLOR]   changes the look without opening anything
//! xettings --hotspot-on            used by "Start at login"
//! xettings --autooff MINUTES       used by "Turn off when unused"
//! xettings --nightlight            used by "Night light"
mod app;
mod appearance;
mod apps;
mod bar;
mod bluetooth;
mod clipboard;
mod core;
mod display;
mod fade;
mod home;
mod hotspot;
mod keyboard;
mod leave;
mod menu;
mod mouse;
mod news;
mod power;
mod region;
mod sound;
mod startup;
mod storage;
mod sys;
mod system;
mod theme;
mod ui;
mod update;
mod users;
mod wifi;
mod window;
#[cfg(test)]
mod tests;

use gtk::glib;

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("--version") => println!(concat!("Xettings ", env!("CARGO_PKG_VERSION"))),
        Some("--volume") => bar::volume_key(args.get(1).map(|a| a.as_str()).unwrap_or("")),
        Some("--media") => bar::media_key(args.get(1).map(|a| a.as_str()).unwrap_or("")),
        Some("--look") => {
            let mut look = theme::saved();
            let known = |m: &&String| ["light", "dark", "auto"].contains(&m.as_str());
            let Some(mode) = args.get(1).filter(known) else {
                eprintln!("xettings --look light|dark|auto [blue|teal|green|yellow|orange|red|pink|purple|slate]");
                return glib::ExitCode::FAILURE;
            };
            look.mode = mode.clone();
            if let Some(a) = args.get(2) { look.accent = a.clone() }
            if let Err(e) = theme::apply(&look) {
                eprintln!("{e}");
                return glib::ExitCode::FAILURE;
            }
        }
        Some("--nightlight") => sys::night_loop(),
        Some("--autooff") => sys::autooff_watch(args.get(1).and_then(|m| m.parse().ok()).unwrap_or(15)),
        Some("--hotspot-on") => if let Err(e) = sys::hotspot_at_login() {
            eprintln!("{e}");
            return glib::ExitCode::FAILURE;
        },
        _ => {
            std::env::set_var("GDK_BACKEND", "x11"); // needed to place the menu
            return app::run();
        }
    }
    glib::ExitCode::SUCCESS
}
