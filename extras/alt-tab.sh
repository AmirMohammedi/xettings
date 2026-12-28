#!/bin/bash

# A better Alt+Tab: large live previews, minimized windows too.   ./alt-tab.sh     ./alt-tab.sh --undo
set -euo pipefail
css=${XDG_CONFIG_HOME:-$HOME/.config}/gtk-3.0/gtk.css
set_() { xfconf-query -c xfwm4 -p "/general/$1" -n -t bool -s "$2"; }
[ ! -e "$css" ] || sed -i '/^\/\* alt-tab: start \*\/$/,/^\/\* alt-tab: end \*\/$/d' "$css"
if [ "${1:-}" = --undo ]; then
  set_ cycle_draw_frame true; set_ cycle_raise true; set_ cycle_minimized false
  [ -s "$css" ] || rm -f "$css"
else
  set_ cycle_draw_frame false; set_ cycle_raise false; set_ cycle_minimized true; set_ cycle_preview true
  xfconf-query -c xfwm4 -p /general/cycle_tabwin_mode -n -t int -s 0
  wide=$(xrandr 2>/dev/null | sed -nE '/ connected/{s/.* ([0-9]+)x[0-9]+\+.*/\1/p}' | sort -n | head -1 || true)
  size=$(( ${wide:-1920} * 2 / 15 )); [ $size -le 400 ] || size=400
  mkdir -p "${css%/*}"
  sed "s/@SIZE@/$size/; s/@ICON@/$((size / 5))/" >> "$css" <<'CSS'
/* alt-tab: start */
#xfwm-tabwin {
  -XfwmTabwinWidget-preview-size: @SIZE@;
  -XfwmTabwinWidget-icon-size: @ICON@;
  -XfwmTabwinWidget-listview-icon-size: 32;
  padding: 18px;
  border-radius: 20px;
  border: 1px solid alpha(@theme_fg_color, .14);
  background-color: alpha(@theme_base_color, .97);
  color: @theme_fg_color;
}
#xfwm-tabwin button { padding: 12px; margin: 4px; border: 2px solid transparent; border-radius: 14px; background: none; box-shadow: none; }
#xfwm-tabwin button:hover { background: alpha(@theme_fg_color, .07); }
#xfwm-tabwin button:selected, #xfwm-tabwin button:checked, #xfwm-tabwin button:focus { background: alpha(@theme_selected_bg_color, .22); border-color: @theme_selected_bg_color; }
#xfwm-tabwin label { color: @theme_fg_color; font-weight: 600; }
/* alt-tab: end */
CSS
fi
# The window manager reads the style when it starts. Your windows stay open.
if pgrep -u "$UID" -x xfwm4 >/dev/null; then setsid -f xfwm4 --replace >/dev/null 2>&1; fi