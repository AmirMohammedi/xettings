#!/bin/bash
# Builds the program from src/ into bin/. Needs: cargo libgtk-4-dev libadwaita-1-dev
set -euo pipefail
cd "$(dirname "$0")"
command -v cargo >/dev/null || { echo "To build it, first run: sudo apt install cargo libgtk-4-dev libadwaita-1-dev"; exit 1; }
cargo build --release
install -Dm755 target/release/xettings bin/xettings
