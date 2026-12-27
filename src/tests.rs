//! The layout, Wi-Fi, sound and file logic, checked without touching the computer.
use crate::sys::*;
use crate::{menu, ui};

const TWO: &str = "Screen 0: minimum 320 x 200, current 4176 x 1504, maximum 16384 x 16384
eDP connected primary 2256x1504+0+0 (normal left inverted right x axis y axis) 285mm x 190mm
   2256x1504     60.00*+  48.00
   1920x1080     60.00
HDMI-A-0 disconnected (normal left inverted right x axis y axis)
DisplayPort-1 connected 1920x1080+2256+0 left (normal left inverted right x axis y axis) 527mm x 296mm
   2560x1440     59.95 +  143.97
   1920x1080     60.00*   50.00    59.94
";

fn two(side: &str, change: impl Fn(&mut Want, &mut Want)) -> Res<Vec<(bool, i32, i32, String)>> {
    let o = parse_xrandr(TWO);
    let mut w = current(&o);
    (w[1].rotation, w[1].mode, w[1].rate) = ("normal".into(), "2560x1440".into(), "143.97".into());
    let (a, b) = w.split_at_mut(1);
    change(&mut a[0], &mut b[0]);
    Ok(plan(&o, w, side)?.into_iter().map(|w| (w.on, w.x, w.y, w.mode)).collect())
}

#[test]
fn reads_xrandr() {
    let o = parse_xrandr(TWO);
    assert_eq!(o.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["eDP", "DisplayPort-1"]);
    assert_eq!((o[0].mode.as_deref(), o[0].rate.as_deref(), o[0].best.as_deref(), o[0].primary, o[0].rotation.as_str()),
               (Some("2256x1504"), Some("60.00"), Some("2256x1504"), true, "normal"));
    assert_eq!((o[1].x, o[1].rotation.as_str(), o[1].best.as_deref()), (2256, "left", Some("2560x1440")));
    assert_eq!(side_of(&o), "right");
}

#[test]
fn places_screens() {
    let (l, d) = ("2256x1504", "2560x1440");
    let at = |s: &str, a: (i32, i32), b: (i32, i32)| {
        assert_eq!(two(s, |_, _| {}).unwrap(), [(true, a.0, a.1, l.to_string()), (true, b.0, b.1, d.to_string())], "{s}");
    };
    at("right", (0, 0), (2256, 0));
    at("left", (2560, 0), (0, 0));
    at("above", (0, 1440), (0, 0));
    at("below", (0, 0), (0, 1504));
    assert_eq!(two("same", |_, _| {}).unwrap(), [(true, 0, 0, "1920x1080".to_string()), (true, 0, 0, "1920x1080".to_string())]);
    let r = two("right", |a, _| a.on = false).unwrap();
    assert_eq!((r[0].0, &r[1]), (false, &(true, 0, 0, d.to_string())));
    let r = two("right", |a, b| (a.primary, b.primary) = (false, true)).unwrap();
    assert_eq!(r, [(true, 2560, 0, l.to_string()), (true, 0, 0, d.to_string())]);
    assert!(two("right", |a, b| (a.on, b.on) = (false, false)).is_err());
}

#[test]
fn layout_command_matches() {
    let o = parse_xrandr(TWO);
    let mut w = current(&o);
    w[1].on = false;
    assert_eq!(layout_command(&plan(&o, w, "right").unwrap()).join(" "),
               "xrandr --output eDP --mode 2256x1504 --rate 60.00 --pos 0x0 --rotate normal --primary --output DisplayPort-1 --off");
}

#[test]
fn networks() {
    let rows = nmcli_rows("*:My\\:Net:80:WPA2:5200 MHz:/ap/1\n:My\\:Net:90:WPA2:2412 MHz:/ap/2\n::50:WPA2:2412 MHz:/ap/3\n:Cafe:30::2412 MHz:/ap/4\n");
    let m = merge_networks(rows);
    assert_eq!(m.iter().map(|x| (x.ssid.as_str(), x.used, x.band)).collect::<Vec<_>>(), [("My:Net", true, "5 GHz"), ("Cafe", false, "2.4 GHz")]);
    assert_eq!(["WPA2", "WPA2 WPA3", "WPA3", "", "WPA2 802.1X", "WEP"].map(security_kind),
               [Kind::Psk, Kind::Psk, Kind::Sae, Kind::Open, Kind::Work, Kind::Old]);
    assert!(password_ok(Kind::Psk, "12345678") && !password_ok(Kind::Psk, "1234567") && password_ok(Kind::Sae, "x") && !password_ok(Kind::Sae, ""));
}

#[test]
fn hotspot() {
    assert_eq!(pick_channel(None, "a"), Ok(("a", 36)));
    assert_eq!(pick_channel(None, "auto"), Ok(("bg", 6)));
    assert_eq!(pick_channel(Some(2437), "a"), Ok(("bg", 6)));
    assert_eq!(pick_channel(Some(5180), "bg"), Ok(("a", 36)));
    assert!(pick_channel(Some(5500), "a").is_err() && pick_channel(Some(6115), "a").is_err());
    assert!(check_details("Home", "abcd1234").is_none());
    for (n, p) in [("", "abcd1234"), (" x", "abcd1234"), ("a\nb", "abcd1234"), ("Home", "short"), ("Home", "with space 1"), ("Home", "abcd\n1234")] {
        assert!(check_details(n, p).is_some(), "{n:?} {p:?}");
    }
    assert_eq!(wifi_qr_text("a;b", "p:\\", true), "WIFI:T:WPA;S:a\\;b;P:p\\:\\\\;H:true;;");
}

#[test]
fn night() {
    let c = Night { on: true, always: false, from: 19, to: 7, warmth: 50 };
    assert_eq!([18, 19, 23, 3, 6, 7, 12].map(|h| night_now(&c, h)), [false, true, true, true, true, false, false]);
    let day = Night { from: 8, to: 10, ..c };
    assert_eq!([7, 8, 10].map(|h| night_now(&day, h)), [false, true, false]);
}

#[test]
fn numbers() {
    assert_eq!([0.0, 1.2e5, 3e6, 9.9e6].map(nice_top), [1e5, 2e5, 5e6, 1e7]);
    assert_eq!([0.0, 1500.0, 2.5e6, 5e7].map(speed), ["0 B/s", "1.5 kB/s", "2.5 MB/s", "50 MB/s"]);
    assert_eq!([0.5, 1.5].map(nice_hours), ["30 min", "1 h 30 min"]);
    assert_eq!(history_runs(vec![(3, 0.0, 0), (1, 50.0, 2), (2, 49.0, 2), (4, 80.0, 1)]), [vec![(1, 50.0, 2), (2, 49.0, 2)], vec![(4, 80.0, 1)]]);
}

#[test]
fn places() {
    let main = (0.0, 0.0, 200.0, 100.0);
    assert_eq!([(210.0, 5.0), (-250.0, 0.0), (10.0, -120.0), (10.0, 130.0)].map(|(x, y)| ui::side_from(main, (x, y, 200.0, 100.0))),
               ["right", "left", "above", "below"]);
    assert_eq!([1000, 2240, 5].map(|x| menu::place(x, (0, 0, 2256), 540, 40)), [(730, 46), (1710, 46), (6, 46)]);
    assert_eq!(crate::window::middle((2256, 0, 1920, 1080), (1000, 800)), (2716, 140));
    assert_eq!(menu::place(2300, (2256, 0, 1920), 540, 40), (2262, 46));
}

#[test]
fn sound() {
    let v = serde_json::json!([
        {"id": 40, "info": {"params": {"Route": [{"device": 3, "description": "Speakers"}]}}},
        {"id": 50, "info": {"props": {"media.class": "Audio/Sink", "node.name": "out", "node.description": "Card", "device.id": 40, "card.profile.device": 3},
                            "params": {"Props": [{"channelVolumes": [0.125, 0.064], "mute": true}]}}},
        {"id": 60, "info": {"props": {"media.class": "Stream/Output/Audio", "application.name": "speech-dispatcher-dummy"}}},
        {"id": 70, "metadata": [{"key": "default.audio.sink", "value": {"name": "out"}}]}]);
    let s = parse_audio(&v);
    assert_eq!((s.sinks.len(), s.apps.len(), s.sink.as_str()), (1, 0, "out"));
    assert_eq!((s.sinks[0].port.as_str(), s.sinks[0].volume.round(), s.sinks[0].mute), ("Speakers", 50.0, true));
}

#[test]
fn file_names() {
    assert_eq!(["../../etc/passwd", "a\\b\\c.txt", "...", "x\ny.jpg", ".hidden"].map(safe_name), ["passwd", "c.txt", "received-file", "xy.jpg", "hidden"]);
    let d = std::env::temp_dir().join(format!("xettings-test-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    for f in ["a.txt", "a (1).txt"] {
        std::fs::write(d.join(f), "").unwrap();
    }
    assert_eq!(free_path(&d, "a.txt"), d.join("a (2).txt"));
    assert_eq!(free_path(&d, "b"), d.join("b"));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn commands_fail_and_stop() {
    assert_eq!(sh(&["sh", "-c", "echo no >&2; exit 3"]), Err("no".into()));
    assert!(sh(&["not-a-program"]).is_err());
    assert_eq!(exec(&["cat"], Some("hi".into()), 5).unwrap().out, "hi");
    let t = std::time::Instant::now();
    assert!(exec(&["sleep", "20"], None, 1).is_err() && t.elapsed().as_secs() < 5);
}

#[test]
fn bar_icons() {
    use crate::bar::*;
    assert_eq!(parse_volume("Volume: 0.40\n"), Some((40.0, false)));
    assert_eq!(parse_volume("Volume: 1.05 [MUTED]"), Some((105.0, true)));
    assert_eq!(parse_volume(""), None);
    assert_eq!([0.0, 20.0, 50.0, 90.0].map(|v| volume_icon(v, false)),
               ["audio-volume-muted-symbolic", "audio-volume-low-symbolic", "audio-volume-medium-symbolic", "audio-volume-high-symbolic"]);
    let b = |percent, state: &str| battery_look(&Battery { percent, state: state.into(), hours: 0.0, health: None, cycles: String::new() });
    assert_eq!(b(41, "Discharging"), ("battery-level-40-symbolic".into(), "41%".into()));
    assert_eq!(b(97, "Charging").0, "battery-level-100-charged-symbolic");
    assert_eq!(b(56, "Charging").0, "battery-level-60-charging-symbolic");
    assert!(b(9, "Discharging").1.contains("#e5484d"));
    assert!(item("sound", "x", "", "Tom & \"Jerry\" <b>").contains("<tool>Tom &amp; &quot;Jerry&quot; &lt;b&gt;</tool>"));
}

#[test]
fn clipboard_and_saver() {
    use crate::{bar::*, clipboard::*};
    assert_eq!(preview("  a\n\n b\tc "), "a b c");
    assert_eq!(preview(&"é".repeat(500)).chars().count(), 160);
    assert_eq!(["Xfce4-terminal", "qterminal\n", "firefox-esr", "Mousepad"].map(paste_keys), ["ctrl+shift+v", "ctrl+shift+v", "ctrl+v", "ctrl+v"]);
    assert_eq!(menu::near((100, 100), (0, 0, 2256, 1504), (540, 660)), (112, 112));
    assert_eq!(menu::near((2250, 1500), (0, 0, 2256, 1504), (540, 660)), (1708, 836));
    let b = |percent, state: &str| Battery { percent, state: state.into(), hours: 0.0, health: None, cycles: String::new() };
    assert_eq!([saver_step(&b(21, "Discharging"), false), saver_step(&b(20, "Discharging"), false), saver_step(&b(12, "Discharging"), true),
                saver_step(&b(12, "Charging"), true), saver_step(&b(12, "Charging"), false)],
               [Step::Nothing, Step::Save, Step::Nothing, Step::Back, Step::Nothing]);
}

#[test]
fn apps_and_storage() {
    let o = parse_owners("nmap, zenmap: /usr/share/applications/kali-nmap.desktop\nlibx:amd64: /usr/share/applications/x.desktop\ndiversion by a from: /usr/share/applications/y.desktop\n");
    assert_eq!((o["kali-nmap.desktop"].as_str(), o["x.desktop"].as_str(), o.len()), ("nmap", "libx", 2));
    assert_eq!(parse_removal("Inst x\nRemv vlc [3.0]\nRemv vlc-bin:amd64 [3.0] []\nConf y"), ["vlc", "vlc-bin"]);
    assert_eq!(["linux-image-7.3", "sudo", "vlc", "xfce4-panel"].map(needed), [true, true, false, true]);
    assert_eq!(["mousepad %U", "a --x=%f 5%%", "sh -c \"nmap -h\""].map(plain_command), ["mousepad", "a --x= 5%", "sh -c \"nmap -h\""]);
    assert_eq!([0.0, 1500.0, 2.5e8, 4.04e9, 4.42e11].map(bytes), ["0 kB", "2 kB", "250 MB", "4.0 GB", "442 GB"]);
    assert!(crate::clipboard::private("TARGETS\nx-kde-passwordManagerHint\n") && !crate::clipboard::private("TARGETS\nUTF8_STRING"));
    let d = parse_drives(&serde_json::json!({"blockdevices": [
        {"path": "/dev/zram0", "type": "disk", "fstype": "swap", "mountpoint": "[SWAP]"},
        {"path": "/dev/nvme0n1", "type": "disk", "model": "WD", "children": [{"path": "/dev/nvme0n1p1", "fstype": "vfat", "mountpoint": "/boot/efi"},
            {"path": "/dev/nvme0n1p2", "fstype": "ext4", "mountpoint": "/"}, {"path": "/dev/nvme0n1p4", "fstype": "ntfs", "label": "Windows", "size": 5e9}]},
        {"path": "/dev/sda", "type": "disk", "rm": true, "model": "Stick", "children": [{"path": "/dev/sda1", "fstype": "vfat", "size": 8e9, "mountpoint": "/media/me/A"}]},
        {"path": "/dev/sdb", "type": "disk", "hotplug": true, "fstype": "exfat", "label": "Card"}]}));
    assert_eq!(d.iter().map(|x| (x.name.as_str(), x.removable, x.mounted.as_str())).collect::<Vec<_>>(),
               [("Windows", false, ""), ("Stick", true, "/media/me/A"), ("Card", true, "")]);
}

/// Reads this computer's own list; run by hand: cargo test reads_apps -- --ignored --nocapture
#[test]
#[ignore]
fn reads_apps() {
    let t = std::time::Instant::now();
    let a = apps();
    println!("{} apps, {} tools, in {:?}", a.len(), a.iter().filter(|x| x.tool).count(), t.elapsed());
    println!("no package: {:?}", a.iter().filter(|x| x.package.is_empty()).map(|x| &x.id).collect::<Vec<_>>());
    println!("{:?}", a.iter().filter(|x| ["spotify.desktop", "kali-nmap.desktop"].contains(&x.id.as_str())).map(|x| (&x.package, bytes(x.size))).collect::<Vec<_>>());
}

#[test]
fn app_versions() {
    assert!(newer("2.0.1", "2.0.0") && newer("v2.10", "2.9.9") && newer("3", "2.0.0"));
    assert!(!newer("2.0.0", "2.0.0") && !newer("1.9.9", "2.0.0") && !newer("", "2.0.0") && !newer("2.1.0-beta", "2.0.0"));
}

#[test]
fn looks() {
    use crate::theme::*;
    let look = |m: &str| Look { mode: m.into(), accent: "blue".into(), icons: "Papirus".into() };
    assert!(look("dark").dark(12) && !look("light").dark(0));
    assert_eq!([6, 7, 18, 19].map(|h| look("auto").dark(h)), [true, false, false, true]);
    assert_eq!(recolor("a #3281EA b #1A73E8 c rgba(50, 129, 234, 0.2)", "teal"), "a #2795a9 b #1a8294 c rgba(39, 149, 169, 0.2)");
    assert_eq!(set_lines("[A]\nx=1\ny = 2\nz=3", &[("x", "9".into()), ("y", "8".into())]), "[A]\nx=9\ny=8\nz=3\n");
    assert_eq!(["Orchis-Light-Purple", "Kali-Teal-Dark", "Orchis-Dark"].map(read_name), [(false, "purple"), (true, "teal"), (true, "blue")]);
    assert_eq!([0.0, 0.5, 1.0].map(crate::fade::left), [1.0, 0.5, 0.0]);
    assert_eq!(parse_font("JetBrains Mono 10"), ("JetBrains Mono".into(), 10));
}
