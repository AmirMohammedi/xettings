#!/bin/bash
# Removes the app. Received files, your hotspot settings, installed packages and how the desktop looks now are kept.
set -euo pipefail
cd "$(dirname "$0")"
[ "$EUID" -ne 0 ] || { echo "Run without sudo; it asks when needed."; exit 1; }
if xfconf-query -c xfce4-panel -p /plugins/plugin-208 >/dev/null 2>&1; then ./panel-icons.sh --undo; fi
systemctl --user stop settings-nightlight 2>/dev/null || true
pkill -u "$UID" -x xettings || true
rm -f ~/.local/share/xettings/{xettings,wifi-status,bar-status,clock-center,history.json,clipboard-pins.json} ~/.local/share/icons/hicolor/{scalable/status/xettings-hotspot-off-symbolic,scalable/apps/xettings}.svg
rmdir ~/.local/share/xettings 2>/dev/null || true
rm -f ~/.local/share/applications/xettings-{settings,bluetooth,hotspot}.desktop
rm -f ~/.config/autostart/{xettings-wifi-menu,xettings-hotspot,settings-nightlight}.desktop ~/.config/{xettings,settings-nightlight,appearance}.json ~/.cache/xettings-news.json
rm -rf ~/.cache/xettings-update "${XDG_RUNTIME_DIR:-/run/user/$UID}/xettings"   # an interrupted update, and the top bar's temporary files

# Copies of Orchis in other colors, made by the app. One that is in use stays, or the desktop would lose its theme.
kept=()
if used=$(xfconf-query -c xsettings -p /Net/ThemeName 2>/dev/null); then
  used+=$'\n'$(xfconf-query -c xfwm4 -p /general/theme 2>/dev/null || true)
  for t in ~/.themes/Orchis-{Light,Dark}-*; do
    grep -qsx 'Comment=Made by Settings from Orchis' "$t/index.theme" || continue
    if grep -qxF "${t##*/}" <<< "$used"; then kept+=("$t (in use)"); else rm -rf "$t"; fi
  done
fi
sudo rm -f /usr/local/libexec/hotspot-interface /usr/share/polkit-1/actions/local.hotspot-interface.policy
echo "Removed. Settings you changed, such as the theme, fonts, wallpaper and screens, stay as they are now."

for f in ~/.config/qt5ct/qt5ct.conf.bak ~/.config/qt6ct/qt6ct.conf.bak ~/.config/qterminal.org/qterminal.ini.bak ~/.face.bak /etc/lightdm/lightdm-gtk-greeter.conf.bak; do
  [ ! -e "$f" ] || kept+=("$f (how it was before the app changed it)")
done
[ ! -e /usr/local/share/backgrounds/login-picture ] || kept+=("/usr/local/share/backgrounds/login-picture (the login screen may use it)")
if nmcli -t -f NAME con show 2>/dev/null | grep -qx Hotspot; then kept+=("The network connection \"Hotspot\""); fi
if [ ${#kept[@]} -gt 0 ]; then echo "Also kept:"; printf '  %s\n' "${kept[@]}"; fi
