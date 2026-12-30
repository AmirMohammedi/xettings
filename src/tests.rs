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
    assert!(["Orchis-Dark", "Orchis-Light-Purple", "Kali-Teal-Dark", "Kali-Dark-xHiDPI"].iter().all(|t| ours(t)));
    assert!(["Aerobird", "Default", "Adwaita-dark", "Orchis-Dark-Compact", "Orchis", "Kali-", ""].iter().all(|t| !ours(t)));
    assert_eq!([0.0, 0.5, 1.0].map(crate::fade::left), [1.0, 0.5, 0.0]);
    assert_eq!(parse_font("JetBrains Mono 10"), ("JetBrains Mono".into(), 10));
}

#[test]
fn reads_keyboard_layouts() {
    use crate::keyboard::*;
    let text = "! model\n  pc105           Generic\n! layout\n  fr              French\n  custom          A user-defined custom Layout\n! variant\n  azerty          fr: French (AZERTY)\n! option\n  grp:toggle  Right Alt\n";
    let l = |c: &str, v: &str| Layout { code: c.into(), variant: v.into() };
    assert_eq!(parse_catalog(text), [(l("fr", ""), "French".to_string()), (l("fr", "azerty"), "French (AZERTY)".to_string())]);
    assert_eq!(pair("us,fr,ara", ",azerty"), [l("us", ""), l("fr", "azerty"), l("ara", "")]);
    assert_eq!(pair("", ""), []);
}

#[test]
fn language_sign_goes_next_to_the_icons() {
    use crate::keyboard::with_sign;
    let p = |k: &str, v: &str| (k.to_string(), v.to_string());
    let all = [p("/panels/panel-1/plugin-ids", "[1,14,17]"), p("/panels/panel-2/plugin-ids", "[201]"), p("/plugins/plugin-14", "systray")];
    assert_eq!(with_sign(&all, 300), Some(("/panels/panel-1/plugin-ids".into(), vec![1, 14, 300, 17])));
    assert_eq!(with_sign(&all[..2], 300), Some(("/panels/panel-1/plugin-ids".into(), vec![1, 14, 17, 300])));
    assert_eq!(with_sign(&[], 1), None);
}

#[test]
fn reads_shortcuts() {
    use crate::keyboard::*;
    let p = |k: &str, v: &str| (k.to_string(), v.to_string());
    let all = [p("/commands/custom/<Super>e", "exo-open --launch FileManager"), p("/commands/custom/override", "true"), p("/commands/custom/<Super>e/startup-notify", "true"),
               p("/commands/default/<Alt>F1", "x"), p("/xfwm4/custom/<Alt>F4", "close_window_key"), p("/xfwm4/custom/Left", "left_key"),
               p("/xfwm4/default/<Alt>F4", "close_window_key"), p("/xfwm4/default/<Alt>Tab", "cycle_windows_key")];
    let s: Vec<_> = parse_shortcuts(&all).into_iter().map(|s| (s.owner, s.key, s.does)).collect();
    assert_eq!(s, [
        ("commands", "<Super>e".to_string(), "exo-open --launch FileManager".to_string()),
        ("xfwm4", "<Alt>F4".to_string(), "close_window_key".to_string()),
        ("xfwm4", "".to_string(), "cycle_windows_key".to_string()),
    ]);
    assert_eq!(window_action("move_window_prev_workspace_key"), "Move window previous workspace");
    assert_eq!(media_name("AudioRaiseVolume"), "Raise Volume");
    assert_eq!(command_name("/usr/share/kali-themes/xfce4-screenshooter --region --clipboard"), Some("Copy a picture of an area"));
    assert_eq!(command_name("/home/a/.local/share/xettings/xettings --leave"), Some("Power menu"));
    assert_eq!(command_name("resources"), Some("Task manager"));
    assert_eq!(command_name("/usr/bin/xfce4-taskmanager"), Some("Task manager"));
    assert_eq!(command_name("/opt/resources/run"), None);
}

#[test]
fn finds_real_mice() {
    use crate::mouse::*;
    assert_eq!(xfce_name("PIXA3854:00 093A:0274 Touchpad"), "PIXA385400_093A0274_Touchpad");
    let d = |n: &str, p: i32, tap| Device { name: n.into(), product: vec![1, p], tap, ..Default::default() };
    let left: Vec<String> = real(vec![d("Pad", 1, Some(true)), d("Pad Mouse", 1, None), d("USB Mouse", 2, None)]).into_iter().map(|d| d.name).collect();
    assert_eq!(left, ["Pad", "USB Mouse"]);
}

#[test]
fn changes_clock_formats() {
    use crate::region::*;
    let c = |day24, seconds| Clock { day24, seconds };
    let f = "%a %d %b  %H:%M";
    assert_eq!(read_clock(f), Some(c(true, false)));
    let twelve = write_clock(f, c(false, true)).unwrap();
    assert_eq!(twelve, "%a %d %b  %I:%M:%S %p");
    assert_eq!(read_clock(&twelve), Some(c(false, true)));
    assert_eq!(write_clock(&twelve, c(true, false)).unwrap(), f);
    assert_eq!(write_clock("%R", c(true, true)).unwrap(), "%H:%M:%S");
    assert_eq!(read_clock("%A"), None);
}

#[test]
fn reads_languages() {
    use crate::region::*;
    assert_eq!(parse_locale("LC_IDENTIFICATION\nlanguage   \"Arabic\"\nterritory  \"Algeria\"\n").as_deref(), Some("Arabic (Algeria)"));
    assert_eq!(parse_vars("# x=1\nLANG=\"en_US.UTF-8\"\nLC_TIME=fr_FR.UTF-8\n"), [("LANG".into(), "en_US.UTF-8".into()), ("LC_TIME".into(), "fr_FR.UTF-8".into())]);
}

#[test]
fn reads_users() {
    use crate::users::*;
    let g = parse_groups("sudo:x:27:amir\nfamily:x:1005:amir,sara\nempty:x:1006:\n");
    assert_eq!((g[1].members.len(), g[2].members.len(), admin_group(&g)), (2, 0, "sudo"));
    let u = parse_users("root:x:0:0:root:/root:/bin/bash\namir:x:1000:1000:Amir,,,:/home/amir:/bin/zsh\nsara:x:1001:1001::/home/sara:/bin/bash\nnobody:x:65534:1::/:/usr/sbin/nologin\n", &g);
    assert_eq!(u.iter().map(|u| (u.name.as_str(), u.full.as_str(), u.admin)).collect::<Vec<_>>(), [("amir", "Amir", true), ("sara", "sara", false)]);
    let taken = ["sara".to_string()];
    for bad in ["", "Sara", "1a", "a b", "-r", "a:b", "sara"] { assert!(wrong_name(bad, &taken).is_some(), "{bad}") }
    assert_eq!(wrong_name("sara-2", &taken), None);
    assert_eq!(passwd_error("passwd: Authentication token manipulation error"), "The current password is wrong");
}

#[test]
fn switches_startup_apps() {
    use crate::startup::*;
    let top = std::env::temp_dir().join(format!("xettings-startup-{}", std::process::id()));
    let (sys, mine) = (top.join("sys"), top.join("mine"));
    std::fs::create_dir_all(&sys).unwrap();
    let app = "[Desktop Entry]\nName=App\nName[fr]=Appli\nExec=app\n";
    std::fs::write(sys.join("app.desktop"), app).unwrap();
    std::fs::write(sys.join("gnome.desktop"), "[Desktop Entry]\nName=G\nExec=g\nOnlyShowIn=GNOME;\n").unwrap();
    std::fs::write(sys.join("off.desktop"), "[Desktop Entry]\nName=Off\nExec=off\n").unwrap();
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::write(mine.join("off.desktop"), "[Desktop Entry]\nHidden=true\n").unwrap();
    let all = || entries(&sys, &mine).into_iter().map(|a| (a.name, a.on, a.own)).collect::<Vec<_>>();
    assert_eq!(all(), [("App".to_string(), true, false), ("Off".to_string(), false, false)]);
    switch(&sys, &mine, "app.desktop", false).unwrap();
    assert_eq!(all()[0], ("App".to_string(), false, false));
    assert!(std::fs::read_to_string(mine.join("app.desktop")).unwrap().contains("Name[fr]=Appli"));
    switch(&sys, &mine, "app.desktop", true).unwrap();
    assert!(!mine.join("app.desktop").exists() && std::fs::read_to_string(sys.join("app.desktop")).unwrap() == app);
    // This one had nothing but "Hidden", so taking that away must bring the whole entry back.
    switch(&sys, &mine, "off.desktop", true).unwrap();
    assert_eq!(all()[1], ("Off".to_string(), true, false));
    std::fs::remove_dir_all(&top).unwrap();
}

#[test]
fn reads_start_time() {
    use crate::startup::start_time;
    assert_eq!(start_time("Startup finished in 5.0s (firmware) + 1.9s (userspace) = 18.548s \nx").as_deref(), Some("19 seconds"));
    assert_eq!(start_time("Startup finished in 1s (kernel) = 1min 2.5s").as_deref(), Some("1 min 2 s"));
    assert_eq!(start_time("Bootup is not yet finished"), None);
}

#[test]
fn knows_what_has_to_wait() {
    use crate::leave::*;
    assert!(can("yes") == Can::Yes && can("challenge") == Can::Yes && can("na") == Can::No && can("no") == Can::No);
    assert!(["inhibited", "inhibitor-blocked", "challenge-inhibitor-blocked"].iter().all(|a| can(a) == Can::Wait));
    let i = |what: &str, who: &str, why: &str, mode: &str| (what.to_string(), who.to_string(), why.to_string(), mode.to_string(), 0, 0);
    let all = [i("shutdown:sleep", "apt", "Installing updates", "block"), i("sleep", "UPower", "Pause", "delay"), i("handle-power-key", "pm", "", "block"), i("sleep", "VM", "", "block-weak")];
    assert_eq!(blockers(&all, "sleep"), ["apt: Installing updates", "VM"]);
    assert_eq!(blockers(&all, "shutdown"), ["apt: Installing updates"]);
    assert_eq!(people("root:x:0:0::/root:/bin/bash\na:x:1000:1000::/home/a:/bin/zsh\nb:x:1001:1001::/b:/usr/sbin/nologin\nnobody:x:65534:65534::/:/usr/sbin/nologin"), 1);
    assert_eq!((Way::from_id("restart"), Way::from_id("x")), (Some(Way::Restart), None));
}

#[test]
fn says_what_is_new() {
    use crate::news::*;
    let r = |tag: &str, body: &str, pre: bool| serde_json::json!({"tag_name": tag, "body": body, "draft": false, "prerelease": pre});
    let list = serde_json::json!([r("v2.1.0", "old", false), r("v2.10.0", "b", false), r("v2.3.0", "a", false), r("v3.0.0", "trial", true)]);
    assert_eq!(News::read(&list, "2.2.0").0, [("2.10.0".to_string(), "b".to_string()), ("2.3.0".into(), "a".into())]);
    assert_eq!(News::read(&list, "2.10.0").newest(), None);
    let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  a.tar.gz";
    assert!(crate::update::same(b"abc", sum) && !crate::update::same(b"abd", sum) && !crate::update::same(b"abc", "") && !crate::update::same(b"abc", &sum[1..]));
    assert_eq!(News::read(&serde_json::Value::Null, "1.0.0").newest(), None);
    assert_eq!(lines("- **Fast & new:** press `a`\r\n\r\nMore\n**Install or update** (64-bit)\n- hidden"), ["•  <b>Fast &amp; new:</b> press <tt>a</tt>", "More"]);
    assert_eq!(lines("- 2 ** 3 <b>"), ["•  2 ** 3 &lt;b&gt;"]);
    assert_eq!(lines("**a `b** c`"), ["**a `b** c`"]);
}

#[test]
fn screensaver_and_lock() {
    use crate::power::Away;
    let read = |set: &[(&str, &str)]| {
        let set: Vec<(String, String)> = set.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let a = Away::read(|k| set.iter().find(|s| s.0 == k).map(|s| s.1.clone()));
        (a.on, a.start, a.lock)
    };
    assert_eq!(read(&[]), (true, 5, true));
    assert_eq!(read(&[("/saver/enabled", "false")]), (false, 5, false));   // nothing locks by itself then
    assert_eq!(read(&[("/saver/idle-activation/delay", "10"), ("/lock/saver-activation/enabled", "false")]), (true, 10, false));
    assert_eq!(read(&[("/lock/enabled", "false")]), (true, 5, false));
}

#[test]
fn round_corners() {
    let c = crate::menu::corner(14);
    assert_eq!(c.len(), 14);
    assert!(c.windows(2).all(|w| w[0] >= w[1]) && c[0] > 6 && c[13] == 0);
    assert!(crate::menu::corner(0).is_empty());
}

#[test]
fn no_password_window() {
    let err = "Error creating textual authentication agent: Error opening current controlling terminal for the process (`/dev/tty'): No such device or address";
    let o = crate::sys::Out { ok: false, out: String::new(), err: err.into() };
    assert!(crate::sys::checked(&["pkexec"], o).unwrap_err().starts_with("The password window"));
}
