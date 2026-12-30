<div align="center">

<img src="docs/logo.svg" width="128" alt="">

# Xettings

### The settings app XFCE deserves

**One modern window instead of a dozen old ones, and top bar menus that match.**<br>
Keep the light, fast desktop you like. Give it settings that feel like this decade.

![Desktop: XFCE](https://img.shields.io/badge/desktop-XFCE_4.20-2284F2?logo=xfce&logoColor=white)
![Display: X11](https://img.shields.io/badge/display-X11_only-F28834?logo=xorg&logoColor=white)
![Tested on Kali Linux](https://img.shields.io/badge/tested_on-Kali_Linux-557C94?logo=kalilinux&logoColor=white)
![Rust 1.92 or newer](https://img.shields.io/badge/Rust-1.92+-B7410E?logo=rust&logoColor=white)
![GTK 4](https://img.shields.io/badge/GTK-4.14+-4A86CF?logo=gtk&logoColor=white)
[![License: MIT](https://img.shields.io/badge/license-MIT-3DA639)](LICENSE)

[Before and after](#before-and-after) · [Features](#features) · [Compatibility](#compatibility) · [Install](#install) · [Usage](#usage) · [FAQ](#faq) · [Development](#development)

<img src="docs/screenshots/home.png" width="820" alt="Home page with quick settings, brightness, volume, storage and memory">

</div>

## Before and after

XFCE is fast and stable, but its settings are spread over many small windows, each with its own look. Wi-Fi is in one
place, Bluetooth in another, sound in a third. Xettings brings them together.

| Before: XFCE's settings | After: Xettings |
|:-:|:-:|
| <img src="docs/screenshots/before.png" alt="XFCE's settings window: a grid of icons, each opening another program"> | <img src="docs/screenshots/after.png" alt="Xettings: one window with a sidebar, search, quick settings, storage and memory"> |
| **The old top bar icons** | **The new ones, each with its own menu** |
| <img src="docs/screenshots/bar-before.png" alt="Top bar with XFCE's own icons"> | <img src="docs/screenshots/bar-after.png" alt="Top bar with the Xettings icons and the battery level"> |
| **XFCE's task manager** | **[Resources](https://apps.gnome.org/Resources/), opened from the System page** |
| <img src="docs/screenshots/tasks-before.png" alt="XFCE's task manager: a long list of processes"> | <img src="docs/screenshots/tasks-after.png" alt="Resources: apps with icons, and graphs for processor, memory, graphics card and disk"> |

Same computer, same theme. The network and sound devices on the right are made up; the desktop on the left has none.
Resources is a separate app, not part of Xettings. The System page can install it for you: **Get Resources**. Without it, the button opens XFCE's task manager.

### What moves where

| You used to open | Now it is in |
|---|---|
| Network icon (`nm-applet`) | **Wi-Fi**, and its top bar menu |
| Bluetooth Manager (Blueman) | **Bluetooth**, with file sharing and history |
| Volume Control (`pavucontrol`) | **Sound**, with a volume for each app |
| Power Manager | **Power and battery**, with a 24-hour graph |
| Screensaver preferences | **Power and battery**: on or off, when it starts, and if it locks |
| Appearance, Desktop and login screen settings | **Appearance**, all on one page |
| Display | **Display**: drag your screens into place |
| Keyboard, Mouse and Touchpad | **Keyboard**, **Mouse and touchpad** |
| Time and Date, Users and Groups, Session and Startup | **Time and region**, **Users and groups**, **Session and startup** |
| Task Manager | **System**: one button, next to processor and memory use |
| Log Out window | **Power menu**, which says what is blocking instead of graying buttons |
| Clipboard manager | <kbd>Super</kbd>+<kbd>V</kbd> |
| A terminal, to share your Wi-Fi | **Hotspot**: one switch and a QR code |

### Try it without risk

- **Nothing is removed.** XFCE's own settings stay installed and keep working, so you can use either.
- **The top bar is your choice.** The new icons are a separate step, and `./panel-icons.sh --undo` brings the old ones back.
- **One command to leave.** `./uninstall.sh` removes the app and restores your bar.
- **Free and open.** MIT license, no account, no ads, no tracking.

A few things still open XFCE's own windows, such as notifications, default apps, panel and window manager settings.

**Ready?** [Install it](#install) with one download and a few commands.

## Features

| | Page | What you can do |
|:-:|---|---|
| <img src="docs/icons/home.svg" width="36" alt=""> | **Home** | Quick toggles, brightness, volume, storage, memory and updates at a glance |
| <img src="docs/icons/wifi.svg" width="36" alt=""> | **Wi-Fi** | Join, forget and hidden networks, live speed graph, connection details, metered mode, VPN switches |
| <img src="docs/icons/bluetooth.svg" width="36" alt=""> | **Bluetooth** | Pair and connect devices, see their battery level, send and receive files, file history |
| <img src="docs/icons/hotspot.svg" width="36" alt=""> | **Hotspot** | Share Wi-Fi while staying online, QR code to join, WPA2/WPA3, hidden name, turn off when unused |
| <img src="docs/icons/appearance.svg" width="36" alt=""> | **Appearance** | Light, dark or automatic mode, 9 colors, wallpapers for the desktop, lock and login screens, fonts, icons |
| <img src="docs/icons/display.svg" width="36" alt=""> | **Display** | Several screens by drag and drop, resolution, refresh rate, rotation, size, night light |
| <img src="docs/icons/sound.svg" width="36" alt=""> | **Sound** | Choose speakers and microphone, set the volume of each app, hear a soft sound when the volume changes |
| <img src="docs/icons/power.svg" width="36" alt=""> | **Power and battery** | 24-hour battery graph, battery health, power modes, sleep times, screensaver, automatic power saver at 20% |
| <img src="docs/icons/keyboard.svg" width="36" alt=""> | **Keyboard** | Add languages, choose the keys that switch between them, show the language in the top bar, key repeat, change and add shortcuts |
| <img src="docs/icons/mouse.svg" width="36" alt=""> | **Mouse and touchpad** | Speed, scrolling direction, tapping, left-handed, turn the touchpad off while typing or while a mouse is connected |
| <img src="docs/icons/region.svg" width="36" alt=""> | **Time and region** | Automatic or manual time, time zone, clock format, system language, date and number formats |
| <img src="docs/icons/users.svg" width="36" alt=""> | **Users and groups** | Your picture, name and password, add and remove people, administrators, groups |
| <img src="docs/icons/startup.svg" width="36" alt=""> | **Session and startup** | Choose what starts at login, saved session, how long starting took, lock, sleep, restart, shut down |
| <img src="docs/icons/apps.svg" width="36" alt=""> | **Apps** | Search, open and uninstall. Shows what else would be removed, and refuses what the desktop needs |
| <img src="docs/icons/storage.svg" width="36" alt=""> | **Storage** | See what fills the disk, clean up, find large files, open and eject USB drives |
| <img src="docs/icons/system.svg" width="36" alt=""> | **System** | Updates, firmware, computer details, a button for the task manager, links to other settings |
| <img src="docs/icons/startup.svg" width="36" alt=""> | **Power menu** | Lock, sleep, hibernate, log out, restart and shut down, by mouse or with one key |
| <img src="docs/icons/clipboard.svg" width="36" alt=""> | **Clipboard history** | <kbd>Super</kbd>+<kbd>V</kbd> shows copied texts and pictures. Kept only until you log out, except texts you pin |

- **Safe screen changes:** a new resolution goes back by itself after 15 seconds unless you keep it.
- **No gray buttons:** when a program blocks sleep or shutdown, the power menu names it. If an app takes long to close, you can choose not to wait.
- **Smooth theme changes:** the whole desktop fades from the old look to the new one.
- **Opens at once:** one small program waits in the background from login.

### Top bar menus

Wi-Fi, Bluetooth, hotspot, sound and battery each get an icon in the top bar, with a menu in the same style.
They follow light mode, dark mode and your color.

<div align="center">
<img src="docs/screenshots/menus.png" width="900" alt="Wi-Fi, Bluetooth, sound and battery menus, in dark and light">

<img src="docs/screenshots/leave.png" width="900" alt="Power menu: lock, sleep, hibernate, log out, restart and shut down">
</div>

### Screenshots

| Appearance, in light mode | Display, with two screens |
|:-:|:-:|
| <img src="docs/screenshots/appearance.png" alt="Appearance page"> | <img src="docs/screenshots/display.png" alt="Display page"> |
| **Wi-Fi** | **Bluetooth** |
| <img src="docs/screenshots/wifi.png" alt="Wi-Fi page"> | <img src="docs/screenshots/bluetooth.png" alt="Bluetooth page"> |
| **Power and battery** | **Sound** |
| <img src="docs/screenshots/power.png" alt="Power and battery page"> | <img src="docs/screenshots/sound.png" alt="Sound page"> |
| **Keyboard** | **Mouse and touchpad** |
| <img src="docs/screenshots/keyboard.png" alt="Keyboard page"> | <img src="docs/screenshots/mouse.png" alt="Mouse and touchpad page"> |
| **System** | |
| <img src="docs/screenshots/system.png" alt="System page with processor, memory, storage, task manager and updates"> | |

The networks and devices in these pictures are made up.

## Compatibility

> [!IMPORTANT]
> This app is made for **XFCE on X11**. It changes XFCE's own settings, so it is not useful on GNOME, KDE or
> other desktops, and it does not support Wayland.

### Desktops

| Desktop | Works? |
|---|---|
| XFCE 4.20 on X11 | ✅ Tested |
| XFCE 4.18 on X11 | ❔ Not tested |
| XFCE on Wayland | ❌ No |
| GNOME, KDE Plasma, Cinnamon, MATE, LXQt and others | ❌ No |

### Systems

The installer supports `apt` (Debian-based) and `pacman` (Arch-based) systems.

| System | Works? | Notes |
|---|---|---|
| Kali Linux (rolling), XFCE | ✅ Tested | The system it is developed on |
| Arch Linux / EndeavourOS, XFCE | ✅ Tested | Uses `pacman` for packages, updates, and cleanup (optional: `checkupdates`, `paccache`, `yay`/`paru`) |
| Debian 13 or newer, XFCE | ❔ Should work, not tested | Debian 13's own Rust is too old: take `cargo` from `trixie-backports`, or use [rustup](https://rustup.rs) |
| Xubuntu 26.04 or newer | ❔ Should work, not tested | |
| Debian 12, Xubuntu 24.04, Linux Mint 22 XFCE | ❌ No | Their libadwaita is older than 1.7 |
| Void Linux, XFCE | ⚠️ Partly | Updates use `xbps-install`. You install the packages yourself, and Apps can't uninstall |
| Fedora, openSUSE and others, XFCE | ❌ Not by itself | No `apt` or `pacman`: you would install the packages yourself, and Apps and package cleaning would not work. For updates, choose your own command on the System page |

Tested on one computer so far, a Framework Laptop 13 (AMD). Reports from other computers are welcome.

### What it needs

| Part | Needed for |
|---|---|
| GTK 4.14+, libadwaita 1.7+ | The app itself |
| NetworkManager, `iw`, `dnsmasq` | Wi-Fi and hotspot |
| BlueZ and `bluez-obexd` | Bluetooth and file transfers |
| PipeWire with WirePlumber | Sound |
| `xfce4-genmon-plugin` | Top bar icons |
| `xfce4-xkb-plugin` | The language in the top bar |
| `xfce4-power-manager`, `power-profiles-daemon` | Power settings and power modes |
| Orchis theme (`orchis-gtk-theme`) | Appearance. On Kali, the Kali themes are used when Orchis is missing |
| `redshift`, `xdotool`, `xclip` | Night light, clipboard history |
| `fwupd`, `udisks2` | Firmware updates, USB drives |
| `resources` (optional) | A nicer task manager. Without it, the button opens `xfce4-taskmanager` |

The hotspot also needs a Wi-Fi card that can be connected and share at the same time.

## Install

### Ready-made (easiest)

For 64-bit Intel and AMD computers. Download `xettings-…-x86_64.tar.gz` from the
[latest release](https://github.com/amirmohammedi/xettings/releases/latest), then:

```bash
tar xf xettings-*-x86_64.tar.gz
cd xettings-*/
./install.sh
./panel-icons.sh     # optional: the top bar icons
```

The top bar icons are explained in step 4 below.

### Build it yourself

**1. Get what is needed to build it**

```bash
sudo apt install git cargo libgtk-4-dev libadwaita-1-dev
```

If `cargo --version` shows less than 1.92, install Rust from [rustup.rs](https://rustup.rs) instead.

**2. Get the code**

```bash
git clone https://github.com/amirmohammedi/xettings.git
cd xettings
```

**3. Build and install**

```bash
./install.sh
```

Run it as yourself, not with `sudo`. It asks for your password only to install missing packages and the small hotspot helper.

**4. Add the top bar icons** (optional)

```bash
./panel-icons.sh
```

This replaces the network, Bluetooth, volume and battery icons in the first panel, and connects the volume and media keys and
<kbd>Super</kbd>+<kbd>V</kbd>. It also puts the power menu in place of XFCE's log out button, in the applications menu, and on
<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Del</kbd>. The laptop's power button still belongs to XFCE's power manager. Keys that already do something else are left alone. `./panel-icons.sh --undo` brings the old icons back.

### Extras

| Command | What it does |
|---|---|
| `extras/alt-tab.sh` | <kbd>Alt</kbd>+<kbd>Tab</kbd> with large previews, in the colors of your theme |
| `extras/notifications.sh` | Rounded pop-up notifications that match the menus |

Both can be taken back with `--undo`.

### Update

When there is a new version, a notice appears at the bottom of the sidebar. Click it to see what is new, then **Install update**.
The app downloads the new version from GitHub, checks the file, installs it and opens again. Your settings are kept, and if anything goes wrong the old version stays.
**Settings → System → App updates** checks right away.

Version 2.5.0 and older can't do this yet: install the new version like the first time.

If you built it yourself:

```bash
git pull && ./build.sh && ./install.sh
```

### Uninstall

```bash
./uninstall.sh
```

It also brings your old top bar icons back. Received files, your hotspot settings and installed packages are kept.

Settings you changed in the app, such as the theme, fonts, wallpaper and screens, belong to XFCE and stay as they are.
Where the app kept a copy of an older file (`.bak`), the script lists it, so you can put it back yourself.

## Usage

Xettings is called **Settings** in the applications menu. Open it there, or click an icon in the top bar. <kbd>Ctrl</kbd>+<kbd>F</kbd> searches all settings.

The program is installed as `~/.local/share/xettings/xettings`. It can also be used from a terminal or a keyboard shortcut:

| Command | What it does |
|---|---|
| `xettings display` | Opens a page: `home`, `wifi`, `bluetooth`, `hotspot`, `appearance`, `display`, `sound`, `power`, `keyboard`, `mouse`, `region`, `users`, `startup`, `apps`, `storage`, `system` |
| `xettings --menu wifi` | Opens a menu: `wifi`, `bluetooth`, `hotspot`, `sound`, `battery`, `clipboard` |
| `xettings --leave` | Opens the power menu. Add `lock`, `sleep`, `hibernate`, `switch`, `logout`, `restart` or `shutdown` to do it straight away |
| `xettings --look dark teal` | Changes the look: `light`, `dark` or `auto`, and a color if you like |
| `xettings --volume up` | `up`, `down`, `mute`, `mic` |
| `xettings --media play` | `play`, `next`, `previous`, `stop` |

## Privacy and safety

- No account, no tracking. The app itself goes online for updates only. Once a day, when you open Settings, it asks GitHub for new versions of the app; nothing about you is sent, and you can turn it off in **System → Look for new versions**. A new version is only downloaded when you press **Install update**. Firmware is checked by `fwupd` when you press the button.
- Clipboard history stays in memory until you log out. Only texts you pin are saved. What a password manager marks as private is skipped.
- The hotspot switch works without a password for the person at the computer. A small helper with administrator rights
  makes this possible, and all it can do is add or remove the hotspot's Wi-Fi interface. See [`system/`](system).
- Removing apps, cleaning packages, and changing users, the system language or the login screen ask for your password.
- Passwords you type on the Users page go straight to the system tool that changes them. They are never saved or shown in a command line.

<details>
<summary><b>Where it keeps data</b></summary>

| What | Where |
|---|---|
| Hotspot name and password | NetworkManager |
| Preferences | `~/.config/xettings.json`, `~/.config/appearance.json` |
| Bluetooth file history | `~/.local/share/xettings/history.json` |
| Pinned clipboard texts | `~/.local/share/xettings/clipboard-pins.json` |
| Received files | `~/Documents/Bluetooth` |
| Theme colors other than blue | `~/.themes` |

</details>

## FAQ

<details>
<summary><b>Is this an official XFCE project?</b></summary>

No. It is independent, and works next to XFCE's own settings, which stay installed.
</details>

<details>
<summary><b>The hotspot uses a different band than I chose. Why?</b></summary>

A Wi-Fi card uses one channel at a time. While you are on Wi-Fi, the hotspot follows the channel of that network.
</details>

<details>
<summary><b>Some apps keep their old colors after I change the theme</b></summary>

Some programs only read the theme when they start. Close and open them again.
</details>

<details>
<summary><b>There is no fade when I change the theme</b></summary>

The fade needs the compositor: Window Manager Tweaks → Compositor → Enable display compositing.
</details>

## Development

```bash
cargo test                             # quick checks
./build.sh && ./install.sh             # build, install and restart
```

| Path | What it is |
|---|---|
| `src/app.rs`, `window.rs`, `menu.rs` | Background program, Settings window, top bar menus |
| `src/leave.rs` | The power menu |
| `src/news.rs`, `update.rs` | The notice about a new version, and installing it |
| `src/bar.rs` | Top bar icons, volume and media keys |
| `src/wifi.rs`, `bluetooth.rs`, `display.rs`, … | One file for each page |
| `src/theme.rs`, `fade.rs` | Changing the look of the desktop |
| `src/sys.rs` | Most of what talks to the system |
| `make-release.sh` | Makes the ready-made download |
| `src/ui.rs`, `core.rs` | Style, widgets, and what all pages share |
| `data/` | Menu entries, and the scripts that print the top bar icons |
| `system/` | The hotspot helper and its permission |
| `tests/fake_obexd.py` | A simulated phone for testing file transfers |

<details>
<summary><b>How it works</b></summary>

- One program stays in the background from login. Closing Settings only hides it, so files sent by Bluetooth can still arrive.
- Bluetooth uses BlueZ over the system D-Bus, and file transfers use `obexd` over the session D-Bus. `obexd` only writes
  inside `~/.cache/obexd`, so files are received there and then moved to `Documents/Bluetooth`.
- The hotspot is a NetworkManager connection named `Hotspot` on a second interface, `ap0`, so the computer stays online.
- Orchis comes in blue. For other colors, the app makes copies of it in `~/.themes`.
- The desktop picture is kept in XFCE's second workspace slot, because the lock screen always shows the first.

</details>

## Help it grow

Xettings is young, and has been tested on one computer. You can make a real difference:

- ⭐ **Star it**, so other XFCE users can find it.
- 🖥️ **Try it on your computer** and [say how it went](https://github.com/AmirMohammedi/xettings/issues), good or bad. Debian and Xubuntu reports help the most.
- 🐞 **Report a bug.** Please include your system, your XFCE version and what you did.
- 💡 **Suggest an idea**, or send a pull request.

## License

[MIT](LICENSE) © 2026 Amir Elcharif Mohammedi. You can use, change and share it, as long as you keep the license text with it.

## Credits

Built with [GTK](https://gtk.org), [libadwaita](https://gnome.pages.gitlab.gnome.org/libadwaita/) and
[gtk-rs](https://gtk-rs.org). Uses the [Orchis](https://github.com/vinceliuice/Orchis-theme) theme.
