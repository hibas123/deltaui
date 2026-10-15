#!/usr/bin/env bash
# Runs the multi_window example inside a headless virtual KWin compositor (no visible
# window, doesn't touch your session) and prints what the window reports. Useful to check
# window sizing on a "normal" Wayland compositor (Hyprland marks all windows as tiled).
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -q -p nativegui --example multi_window
app="$(mktemp)"
cat > "$app" <<SH
#!/bin/sh
NATIVEGUI_DEMO_AUTOCLOSE=1 timeout 4 $PWD/target/debug/examples/multi_window
SH
chmod +x "$app"
timeout 20 kwin_wayland --virtual --width 1280 --height 900 --socket "nativegui-check-$$" \
    --no-lockscreen --exit-with-session "$app" 2>&1 | grep -E "^window:" || true
rm -f "$app"
