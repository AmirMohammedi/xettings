#!/bin/bash
# Puts the app's icons (hotspot, Bluetooth, Wi-Fi, sound, battery) in XFCE's top bar, in place of the
# old network, volume and battery icons, and connects the volume and media keys and Win+V to the app.
#   ./panel-icons.sh        add them          ./panel-icons.sh --undo    bring the old ones back
set -euo pipefail
C=xfce4-panel P=/panels/panel-1/plugin-ids K=xfce4-keyboard-shortcuts
dir=$HOME/.local/share/xettings old=${XDG_CONFIG_HOME:-$HOME/.config}/xettings-panel.old
declare -A cmd=([209]="$dir/bar-status hotspot" [210]="$dir/bar-status bluetooth" [208]="$dir/wifi-status" [211]="$dir/bar-status sound" [212]="$dir/bar-status battery" [213]="$dir/clock-center")
mine=(209 210 208 211)
compgen -G '/sys/class/power_supply/BAT*' >/dev/null && mine+=(212)
keys=("<Super>v:--menu clipboard" XF86AudioRaiseVolume:"--volume up" XF86AudioLowerVolume:"--volume down" XF86AudioMute:"--volume mute" XF86AudioMicMute:"--volume mic"
      XF86AudioPlay:"--media play" XF86AudioNext:"--media next" XF86AudioPrev:"--media previous" XF86AudioStop:"--media stop")
if [ "${WINV:-yes}" = no ] && [ "${1:-}" != --undo ]; then keys=("${keys[@]:1}"); fi
mapfile -t ids < <(xfconf-query -c $C -p $P | grep -E '^[0-9]+$')
save() { local a=() i; for i in "$@"; do a+=(-t int -s "$i"); done; xfconf-query -c $C -p $P -n -a "${a[@]}"; }
key() { xfconf-query -c $K -p "/commands/custom/$1" "${@:2}" 2>/dev/null; }

if [ "${1:-}" = --undo ]; then
  if [ -s "$old" ]; then read -ra back < "$old"
  else back=(); for i in "${ids[@]}"; do [ -n "${cmd[$i]:-}" ] || back+=("$i"); done; fi
  save "${back[@]}"
  for i in "${!cmd[@]}"; do
    [[ " ${back[*]} " == *" $i "* ]] || xfconf-query -c $C -p /plugins/plugin-$i -r -R 2>/dev/null || true
  done
  for k in "${keys[@]}"; do [[ $(key "${k%%:*}") != *xettings/xettings* ]] || key "${k%%:*}" -r; done
  [[ " ${back[*]} " == *" 208 "* ]] || ! command -v gsettings >/dev/null || gsettings set org.gnome.nm-applet show-applet true
  rm -f "$old"
  xfce4-panel -r
  exit
fi

# With a clock between two stretching spaces: keep it in the exact middle.
center=()
if [[ " ${ids[*]} " =~ \ 101\ 19\ 102\  ]]; then center=(213); fi
for i in "${mine[@]}" "${center[@]}"; do
  type=$(xfconf-query -c $C -p /plugins/plugin-$i 2>/dev/null || echo genmon)
  [ "$type" = genmon ] || { echo "Panel item $i is already something else"; exit 1; }
done
[ -s "$old" ] || echo "${ids[*]}" > "$old"
font=$(xfconf-query -c xsettings -p /Gtk/FontName 2>/dev/null || echo "Sans 10")
for i in "${mine[@]}" "${center[@]}"; do
  set_() { xfconf-query -c $C -p "/plugins/plugin-$i$1" -n -t "$2" -s "$3"; }
  set_ "" string genmon
  set_ /command string "${cmd[$i]}"
  set_ /update-period int $([ $i = 208 ] || [ $i = 213 ] && echo 5000 || echo 60000)   # the app says when the others change
  set_ /use-label bool false
  set_ /enable-single-row bool true
  set_ /font string "$font"
done
new=() done=no
for i in "${ids[@]}"; do
  type=$(xfconf-query -c $C -p "/plugins/plugin-$i" 2>/dev/null || true)
  if [ -n "${cmd[$i]:-}" ] || [ "$type" = pulseaudio ] || [ "$type" = power-manager-plugin ]; then continue; fi
  [ "$i" != 101 ] || new+=("${center[@]}")
  new+=("$i")
  if [ "$type" = systray ]; then new+=("${mine[@]}"); done=yes; fi
done
[ $done = yes ] || new+=("${mine[@]}")
save "${new[@]}"
for k in "${keys[@]}"; do   # keys that already do something else are left alone
  [ -n "$(key "${k%%:*}")" ] || key "${k%%:*}" -n -t string -s "$dir/xettings ${k#*:}"
done
if command -v gsettings >/dev/null; then gsettings set org.gnome.nm-applet show-applet false; fi
xfce4-panel -r
