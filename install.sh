#!/bin/bash
# Installs or updates the app for the current user. Run as yourself, not with sudo.
set -euo pipefail
[ "$EUID" -ne 0 ] || { echo "Run without sudo; it asks when needed."; exit 1; }
cd "$(dirname "$0")"
dir=$HOME/.local/share/xettings app=$HOME/.local/share/xettings/xettings
menu=$HOME/.local/share/applications

# System part: only when something is missing or changed.
helper=/usr/local/libexec/hotspot-interface
policy=/usr/share/polkit-1/actions/local.hotspot-interface.policy
if command -v pacman >/dev/null 2>&1; then
  pkgs=(gtk4 libadwaita xfce4-genmon-plugin xfce4-xkb-plugin redshift bluez bluez-utils xdotool xclip xorg-xprop curl networkmanager dnsmasq iw polkit)
  missing=()
  for p in "${pkgs[@]}"; do pacman -Qq "$p" >/dev/null 2>&1 || missing+=("$p"); done
  if [ "${#missing[@]}" -gt 0 ]; then sudo pacman -S --needed --noconfirm "${missing[@]}"; fi
elif command -v dpkg >/dev/null 2>&1; then
  pkgs=(libgtk-4-1 libadwaita-1-0 xfce4-genmon-plugin xfce4-xkb-plugin redshift bluez bluez-obexd xdotool xclip x11-utils curl network-manager dnsmasq-base iw pkexec)
  if ! dpkg -s "${pkgs[@]}" >/dev/null 2>&1; then sudo apt-get install -y "${pkgs[@]}"; fi
fi
cmp -s system/hotspot-interface "$helper" || sudo install -D -o root -g root -m 755 system/hotspot-interface "$helper"
cmp -s system/local.hotspot-interface.policy "$policy" || sudo install -D -o root -g root -m 644 system/local.hotspot-interface.policy "$policy"

[ -x bin/xettings ] || ./build.sh
if ! libs=$(ldd bin/xettings) || grep -q 'not found' <<< "$libs"; then
  echo "The ready-made program doesn't run on this computer. Run ./build.sh first, then this again."; exit 1
fi
install -Dm755 bin/xettings "$app"
install -m755 data/wifi-status data/bar-status data/clock-center "$dir/"
install -Dm644 -t "$HOME/.local/share/icons/hicolor/scalable/status" data/xettings-hotspot-off-symbolic.svg
mkdir -p "$HOME/.config/autostart" "$menu"
printf '[Desktop Entry]\nType=Application\nName=Wi-Fi menu\nExec="%s" --wifi-menu --ready\nOnlyShowIn=XFCE;\nNoDisplay=true\n' "$app" \
  > "$HOME/.config/autostart/xettings-wifi-menu.desktop"
for f in data/*.desktop.in; do
  content=$(<"$f")
  printf '%s\n' "${content//@APP@/\"$app\"}" > "$menu/$(basename "$f" .in)"
done

# Start the new version in the background.
pkill -u "$UID" -x xettings || true
if [ -n "${DISPLAY:-}" ]; then
  sleep .5
  setsid "$app" --wifi-menu --ready >/dev/null 2>&1 &
fi
echo "Installed."
