#!/usr/bin/env bash
# Web smoke test (CI and by hand): builds the gallery with Trunk, serves it, and opens three pages
# in headless Chromium with each renderer (WebGPU and the CPU one). Fails on console errors, on
# exceptions, and when the renderer doesn't report itself. Screenshots go to $OUT (default
# target/web-smoke).
#
#   scripts/web-smoke.sh [--no-build]
#
# GPU_SCREENSHOTS=0: don't require the WebGPU screenshots to show anything. Headless Chromium on
# a machine without a GPU (a CI container) runs WebGPU on a software adapter but captures its
# canvases as blank, even a plain page that clears one to red; the CPU renderer's are checked
# all the same.
#
# Needs: trunk, chromium, python3 with `websockets`.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=${OUT:-target/web-smoke}
DIST=$OUT/dist
PORT=${PORT:-8123}
mkdir -p "$OUT"
if [[ "${1:-}" != "--no-build" ]]; then
    (cd crates/gallery && trunk build --release --cargo-profile web --dist "$PWD/../../$DIST")
fi
python3 -m http.server "$PORT" --directory "$DIST" >/dev/null 2>&1 &
server=$!
trap 'kill $server' EXIT
sleep 1

fail=0
for gpu in webgpu off; do
    # With WebGPU the app reports the renderer it got: "GPU rendering on …", or "no GPU rendering"
    # and the CPU (a runner without a GPU). The CPU renderer says nothing.
    expect=()
    [[ $gpu == webgpu ]] && expect=(--expect "GPU rendering")
    for page in counter inputs windows; do
        echo "== $page, gpu=$gpu"
        shot=$OUT/$page-$gpu.png
        clicks=()
        # The windows page opens its editor window (a panel on the web).
        [[ $page == windows ]] && clicks=(--click 301,116)
        if ! python3 scripts/web-check.py --url "http://127.0.0.1:$PORT/" --gpu "$gpu" --page "$page" \
            "${clicks[@]}" "${expect[@]}" --fail-on-errors --shot "$shot"; then
            fail=1
        fi
        # A page that drew nothing is a few KB of PNG; the gallery's pages are far more.
        if [[ $gpu == webgpu && ${GPU_SCREENSHOTS:-1} == 0 ]]; then
            continue
        fi
        if [[ ! -s $shot || $(stat -c %s "$shot") -lt 20000 ]]; then
            echo "FAIL: $shot is (nearly) empty"
            fail=1
        fi
    done
done
exit $fail
