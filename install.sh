#!/bin/bash
# Installs or updates the app for the current user. Run as yourself, not with sudo.
set -euo pipefail
# From the "Install update" button there is no terminal, so a window asks for the password.
as=(sudo); [ "${XETTINGS_UPDATE:-}" != 1 ] || as=(pkexec env DEBIAN_FRONTEND=noninteractive)
[ "$EUID" -ne 0 ] || { echo "Run without sudo; it asks when needed."; exit 1; }
cd "$(dirname "$0")"
dir=$HOME/.local/share/xettings app=$HOME/.local/share/xettings/xettings
menu=$HOME/.local/share/applications

# System part: only when something is missing or changed.
helper=/usr/local/libexec/hotspot-interface
policy=/usr/share/polkit-1/actions/local.hotspot-interface.policy
if command -v apt-get >/dev/null; then   # first, because Debian also has a game called pacman
  pkgs=(libgtk-4-1 libadwaita-1-0 xfce4-genmon-plugin xfce4-xkb-plugin redshift bluez bluez-obexd xdotool xclip x11-utils curl network-manager dnsmasq-base iw pkexec)
  if ! dpkg -s "${pkgs[@]}" >/dev/null 2>&1; then "${as[@]}" apt-get install -y "${pkgs[@]}"; fi
elif command -v pacman >/dev/null; then
  pkgs=(gtk4 libadwaita xfce4-genmon-plugin xfce4-xkb-plugin redshift bluez bluez-utils bluez-obex xdotool xclip xorg-xprop xorg-xwininfo curl networkmanager dnsmasq iw polkit)
  missing=()
  for p in "${pkgs[@]}"; do pacman -Qq "$p" >/dev/null 2>&1 || missing+=("$p"); done
  if [ "${#missing[@]}" -gt 0 ]; then "${as[@]}" pacman -S --needed --noconfirm "${missing[@]}"; fi
fi
cmp -s system/hotspot-interface "$helper" || "${as[@]}" install -D -o root -g root -m 755 "$PWD/system/hotspot-interface" "$helper"
cmp -s system/local.hotspot-interface.policy "$policy" || "${as[@]}" install -D -o root -g root -m 644 "$PWD/system/local.hotspot-interface.policy" "$policy"

[ -x bin/xettings ] || ./build.sh
if ! libs=$(ldd bin/xettings) || grep -q 'not found' <<< "$libs" || ! bin/xettings --version >/dev/null 2>&1; then
  if [ "${XETTINGS_UPDATE:-}" = 1 ]; then echo "The new version doesn't run on this computer, so the old one stays"; exit 1; fi
  echo "The ready-made program doesn't run on this computer. Run ./build.sh first, then this again."; exit 1
fi
install -Dm755 bin/xettings "$app.new"   # the old one stays until the new one is complete
mv -f "$app.new" "$app"
install -m755 data/wifi-status data/bar-status data/clock-center "$dir/"
install -Dm644 -t "$HOME/.local/share/icons/hicolor/scalable/status" data/xettings-hotspot-off-symbolic.svg
install -Dm644 data/xettings.svg "$HOME/.local/share/icons/hicolor/scalable/apps/xettings.svg"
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
  if [ "${XETTINGS_UPDATE:-}" = 1 ]; then start=(--updated); else start=(--wifi-menu --ready); fi
  setsid "$app" "${start[@]}" >/dev/null 2>&1 &
  ./panel-icons.sh --repair >/dev/null 2>&1 || true
fi
echo "Installed."
