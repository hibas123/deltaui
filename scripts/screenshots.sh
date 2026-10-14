#!/usr/bin/env bash
# Regenerates docs/screenshots from the gallery (headless, no window, no GPU).
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -q -p gallery --features testing
out=docs/screenshots
mkdir -p "$out"
shot() { NATIVEGUI_SCREENSHOT="$out/$1.png" NATIVEGUI_SCRIPT="$2" ./target/debug/gallery >/dev/null 2>&1; echo "$out/$1.png"; }
shot counter   "click:Counter;click:+1;click:+1;click:+1"
shot inputs    "click:Inputs"
shot layout    "click:Layout"
shot todos     "click:To-dos;input:0;type:Ship nativegui 0.1;enter"
shot lists     "click:Big lists"
shot async     "click:Async"
shot dialog    "click:Overlays;click:Open dialog"
shot canvas    "click:Canvas"
shot light     "click:Inputs;click:Dark"
