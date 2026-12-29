#!/bin/bash
# Puts the app's icons (hotspot, Bluetooth, Wi-Fi, sound, battery) in XFCE's top bar, in place of the
# old network, volume and battery icons, and connects the volume and media keys and Win+V to the app.
# Also puts the power menu in place of XFCE's log out buttons: top bar, applications menu and Ctrl+Alt+Del.
#   ./panel-icons.sh        add them          ./panel-icons.sh --undo    bring the old ones back
set -euo pipefail
C=xfce4-panel P=/panels/panel-1/plugin-ids K=xfce4-keyboard-shortcuts
dir=$HOME/.local/share/xettings old=${XDG_CONFIG_HOME:-$HOME/.config}/xettings-panel.old applet=${XDG_CONFIG_HOME:-$HOME/.config}/xettings-applet.old
declare -A cmd=([209]="$dir/bar-status hotspot" [210]="$dir/bar-status bluetooth" [208]="$dir/wifi-status" [211]="$dir/bar-status sound" [212]="$dir/bar-status battery" [213]="$dir/clock-center")
mine=(209 210 208 211)
compgen -G '/sys/class/power_supply/BAT*' >/dev/null && mine+=(212)
keys=("<Super>v:--menu clipboard" XF86AudioRaiseVolume:"--volume up" XF86AudioLowerVolume:"--volume down" XF86AudioMute:"--volume mute" XF86AudioMicMute:"--volume mic"
      XF86AudioPlay:"--media play" XF86AudioNext:"--media next" XF86AudioPrev:"--media previous" XF86AudioStop:"--media stop")
if [ "${WINV:-yes}" = no ] && [ "${1:-}" != --undo ]; then keys=("${keys[@]:1}"); fi
mapfile -t ids < <(xfconf-query -c $C -p $P | grep -E '^[0-9]+$')
save() { local a=() i; for i in "$@"; do a+=(-t int -s "$i"); done; xfconf-query -c $C -p $P -n -a "${a[@]}"; }
power=214 leave="$dir/xettings --leave" folder=${XDG_CONFIG_HOME:-$HOME/.config}/xfce4/panel/launcher-214 buttons=${XDG_CONFIG_HOME:-$HOME/.config}/xettings-buttons.old
kind() { xfconf-query -c $C -p "/plugins/plugin-$1" 2>/dev/null || true; }
strings() { local a=() i; for i in "${@:2}"; do a+=(-t string -s "$i"); done; xfconf-query -c $C -p "$1" -n -a "${a[@]}"; }
key() { xfconf-query -c $K -p "/commands/custom/$1" "${@:2}" 2>/dev/null; }

# Newer versions of the "Generic Monitor" plugin keep their settings in xfconf. Items that still have theirs in the
# old file, such as Kali's VPN address, would show "(genmon)XXX" after the restart, so their settings move along.
restart() {
  local i f k v
  for i in $(xfconf-query -c $C -p $P | grep -E '^[0-9]+$'); do
    f=${XDG_CONFIG_HOME:-$HOME/.config}/xfce4/panel/genmon-$i.rc
    [ "$(kind "$i")" = genmon ] && [ -s "$f" ] && [ -z "$(kind "$i/command")" ] || continue
    while IFS='=' read -r k v; do
      case $k in
        Command) set -- command string "$v" ;; Font) set -- font string "$v" ;; Text) set -- text string "$v" ;;
        UpdatePeriod) set -- update-period int "$v" ;; UseLabel) set -- use-label bool "$([ "$v" = 1 ] && echo true || echo false)" ;;
        *) continue ;;
      esac
      [ -z "$3" ] || xfconf-query -c $C -p "/plugins/plugin-$i/$1" -n -t "$2" -s "$3" || true
    done < "$f"
  done
  xfce4-panel -r
}

if [ "${1:-}" = --undo ]; then
  if [ -s "$old" ]; then read -ra back < "$old"
  else back=(); for i in "${ids[@]}"; do [ -n "${cmd[$i]:-}" ] || back+=("$i"); done; fi
  save "${back[@]}"
  for i in "${!cmd[@]}"; do
    [[ " ${back[*]} " == *" $i "* ]] || xfconf-query -c $C -p /plugins/plugin-$i -r -R 2>/dev/null || true
  done
  [ "$(kind $power)" != launcher ] || xfconf-query -c $C -p /plugins/plugin-$power -r -R
  rm -f "$folder/xettings-leave.desktop"; rmdir "$folder" 2>/dev/null || true
  if [ -s "$buttons" ]; then while read -r i items; do IFS=, read -ra a <<< "$items"; strings "/plugins/plugin-$i/items" "${a[@]}"; done < "$buttons"; rm -f "$buttons"; fi
  for i in "${ids[@]}"; do
    if [ "$(xfconf-query -c $C -p /plugins/plugin-$i/command-logout 2>/dev/null)" = "$leave" ]; then xfconf-query -c $C -p /plugins/plugin-$i/command-logout -r; fi
  done
  if [ "$(key '<Primary><Alt>Delete')" = "$leave" ]; then key '<Primary><Alt>Delete' -s xfce4-session-logout; fi
  for k in "${keys[@]}"; do [[ $(key "${k%%:*}") != *xettings/xettings* ]] || key "${k%%:*}" -r; done
  # Older versions didn't write down if the network icon was shown, so then it comes back.
  if [ -s "$applet" ]; then show=$(< "$applet"); elif [[ " ${ids[*]} " == *" 208 "* ]]; then show=true; else show=""; fi
  if [ -n "$show" ] && [[ " ${back[*]} " != *" 208 "* ]]; then gsettings set org.gnome.nm-applet show-applet "$show" 2>/dev/null || true; fi
  rm -f "$old" "$applet"
  restart
  exit
fi

# With a clock between two stretching spaces: keep it in the exact middle.
center=()
if [[ " ${ids[*]} " =~ \ 101\ 19\ 102\  ]]; then center=(213); fi
for i in "${mine[@]}" "${center[@]}"; do
  type=$(xfconf-query -c $C -p /plugins/plugin-$i 2>/dev/null || echo genmon)
  [ "$type" = genmon ] || { echo "Panel item $i is already something else"; exit 1; }
done
case $(kind $power) in ""|launcher) ;; *) echo "Panel item $power is already something else"; exit 1 ;; esac
if [ ! -s "$old" ]; then
  echo "${ids[*]}" > "$old"
  gsettings get org.gnome.nm-applet show-applet > "$applet" 2>/dev/null || rm -f "$applet"
fi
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

# The power button takes the place of "log out" in XFCE's action buttons. Others there, such as Lock, stay.
mkdir -p "$folder"
printf '[Desktop Entry]\nType=Application\nName=Power menu\nComment=Lock, sleep, log out, restart or shut down\nExec=%s\nIcon=system-shutdown-symbolic\n' "$leave" > "$folder/xettings-leave.desktop"
xfconf-query -c $C -p /plugins/plugin-$power -n -t string -s launcher
strings /plugins/plugin-$power/items xettings-leave.desktop
after="" drop=" "
for i in "${ids[@]}"; do
  case $(kind "$i") in
  actions)
    mapfile -t items < <(xfconf-query -c $C -p "/plugins/plugin-$i/items" 2>/dev/null | grep -E '^[+-]')
    if [[ " ${items[*]} " == *" +logout"* ]]; then
      grep -qs "^$i " "$buttons" || (IFS=,; echo "$i ${items[*]}" >> "$buttons")
      items=("${items[@]/#+logout/-logout}")
      strings "/plugins/plugin-$i/items" "${items[@]}"
      after=$i
      [[ " ${items[*]/+separator/} " == *" +"* ]] || drop+="$i "
    fi ;;
  whiskermenu)
    now=$(xfconf-query -c $C -p "/plugins/plugin-$i/command-logout" 2>/dev/null || true)
    if [ -z "$now" ] || [ "$now" = xfce4-session-logout ]; then xfconf-query -c $C -p "/plugins/plugin-$i/command-logout" -n -t string -s "$leave"; fi ;;
  esac
done
now=$(key '<Primary><Alt>Delete' || true)
if [ -z "$now" ] || [ "$now" = xfce4-session-logout ]; then key '<Primary><Alt>Delete' -n -t string -s "$leave"; fi

# Icons that are all there already stay where they are.
new=() done=yes
for i in "${mine[@]}"; do [[ " ${ids[*]} " == *" $i "* ]] || done=no; done
here=$done
for i in "${ids[@]}"; do
  type=$(xfconf-query -c $C -p "/plugins/plugin-$i" 2>/dev/null || true)
  if { [ -n "${cmd[$i]:-}" ] && { [ $here = no ] || [ "$i" = 213 ]; }; } || [ "$type" = pulseaudio ] || [ "$type" = power-manager-plugin ]; then continue; fi
  [ "$i" != 101 ] || new+=("${center[@]}")
  [[ $drop == *" $i "* ]] || new+=("$i")
  if [ "$i" = "$after" ] && [[ " ${ids[*]} " != *" $power "* ]]; then new+=($power); fi
  if [ "$type" = systray ] && [ $here = no ]; then new+=("${mine[@]}"); done=yes; fi
done
[ $done = yes ] || new+=("${mine[@]}")
[[ " ${new[*]} " == *" $power "* ]] || new+=($power)
save "${new[@]}"
for k in "${keys[@]}"; do   # keys that already do something else are left alone
  [ -n "$(key "${k%%:*}")" ] || key "${k%%:*}" -n -t string -s "$dir/xettings ${k#*:}"
done
gsettings set org.gnome.nm-applet show-applet false 2>/dev/null || true
restart
