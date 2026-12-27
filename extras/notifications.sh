#!/bin/bash
# Rounded pop-up notifications in the colors of your theme.   ./notifications.sh     ./notifications.sh --undo
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
q() { xfconf-query -c xfce4-notifyd -p "$@"; }
if [ "${1:-}" = --undo ]; then
  q /theme -s Default 2>/dev/null || true
  q /initial-opacity -r 2>/dev/null || true
else
  install -Dm644 notify.css ~/.themes/Settings-Notify/xfce-notify-4.0/gtk.css
  q /theme -n -t string -s Settings-Notify
  q /initial-opacity -n -t double -s 1.0          # no see-through cards
  q /notify-location -n -t uint -s 2              # top right
fi
echo "Notifications changed."
