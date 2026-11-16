#!/usr/bin/env bash
# Regenerates docs/screenshots from the gallery (headless, no window, no GPU).
set -euo pipefail
cd "$(dirname "$0")/.."
# The scripts click English labels: pin the language, whatever the system's is.
export LC_ALL=en_US.UTF-8 LANG=en_US.UTF-8 LANGUAGE=en
cargo build -q -p gallery --features testing
out=docs/screenshots
mkdir -p "$out"
# A label the script can't find panics in the app: the error is shown and the script stops.
shot() {
    if ! DELTAUI_SCREENSHOT="$out/$1.png" DELTAUI_SCRIPT="$2" ./target/debug/gallery >/dev/null 2>"$out/.err"; then
        cat "$out/.err" >&2
        rm -f "$out/.err"
        echo "screenshot $1 failed (script: $2)" >&2
        exit 1
    fi
    rm -f "$out/.err"
    echo "$out/$1.png"
}
shot counter   "click:Counter;click:+1;click:+1;click:+1"
shot inputs    "click:Inputs"
shot layout    "click:Layout"
shot todos     "click:To-dos;input:0;type:Ship deltaui 0.1;enter"
shot lists     "click:Big lists"
shot async     "click:Async"
shot dialog    "click:Overlays;click:Open dialog"
shot canvas    "click:Canvas"
shot light     "click:Inputs;click:Dark"
