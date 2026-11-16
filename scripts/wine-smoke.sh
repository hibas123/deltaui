#!/usr/bin/env bash
# Windows smoke test (CI and by hand): builds the gallery for Windows (MinGW) and runs it under
# Wine in a virtual X server for a few seconds, once with the default renderer (under Wine its
# GPU path can't compile its shaders and must fall back to the CPU) and once with the CPU
# renderer. Fails when it exits with an error (a panic that isn't caught) or draws no frames
# (deltaui catches a panic of the GPU setup and falls back; its message stays in the log). Logs go to $OUT
# (default target/wine-smoke).
#
#   scripts/wine-smoke.sh [--no-build]
#
# Needs: the x86_64-pc-windows-gnu target with MinGW, wine, xvfb-run.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=${OUT:-target/wine-smoke}
EXE=target/x86_64-pc-windows-gnu/release/gallery.exe
mkdir -p "$OUT"
if [[ "${1:-}" != "--no-build" ]]; then
    cargo build --release --locked -p gallery --target x86_64-pc-windows-gnu
fi
export WINEDEBUG=-all WINEPREFIX=${WINEPREFIX:-$PWD/$OUT/prefix}
# DELTAUI_BENCH: redraw for that many seconds, then quit; the frame statistics show the renderer.
export DELTAUI_BENCH=4 DELTAUI_FRAME_STATS=1

fail=0
for renderer in default cpu; do
    log=$OUT/$renderer.log
    echo "== renderer: $renderer"
    status=0
    if [[ $renderer == cpu ]]; then
        DELTAUI_RENDERER=cpu timeout 120 xvfb-run -a wine "$EXE" >"$log" 2>&1 || status=$?
    else
        timeout 120 xvfb-run -a wine "$EXE" >"$log" 2>&1 || status=$?
    fi
    grep -E "^deltaui" "$log" | head -5 || true
    if [[ $status -ne 0 ]]; then
        echo "FAIL: exit status $status (see $log)"
        fail=1
    elif ! grep -qE "^deltaui (gpu|cpu)[^:]*: [1-9][0-9]* frames/s" "$log"; then
        echo "FAIL: no frames drawn (see $log)"
        fail=1
    fi
    if [[ $fail -ne 0 ]]; then
        grep -vE "^(MESA|fixme|err:)" "$log" | tail -25
    fi
done
exit $fail
