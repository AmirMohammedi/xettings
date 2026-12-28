#!/bin/bash
# Removes the app. Received files, your hotspot settings and installed packages are kept.
set -euo pipefail
cd "$(dirname "$0")"
[ "$EUID" -ne 0 ] || { echo "Run without sudo; it asks when needed."; exit 1; }
if xfconf-query -c xfce4-panel -p /plugins/plugin-208 >/dev/null 2>&1; then ./panel-icons.sh --undo; fi
systemctl --user stop settings-nightlight 2>/dev/null || true
pkill -u "$UID" -x xettings || true
rm -f ~/.local/share/xettings/{xettings,wifi-status,bar-status,clock-center,history.json,clipboard-pins.json} ~/.local/share/icons/hicolor/scalable/status/xettings-hotspot-off-symbolic.svg
rmdir ~/.local/share/xettings 2>/dev/null || true
rm -f ~/.local/share/applications/xettings-{settings,bluetooth,hotspot}.desktop
rm -f ~/.config/autostart/{xettings-wifi-menu,xettings-hotspot,settings-nightlight}.desktop ~/.config/{xettings,settings-nightlight}.json
sudo rm -f /usr/local/libexec/hotspot-interface /usr/share/polkit-1/actions/local.hotspot-interface.policy
echo "Removed."
