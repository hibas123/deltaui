#!/usr/bin/env bash
# Device check (a nightly job on a runner with the phone attached, or by hand before a release):
# installs a profile build of the gallery on the connected Android phone and measures, per page,
# start time, idle CPU and the frame rate while swiping, against perf/baselines/android.json.
# Fails when a metric got worse beyond the threshold (10 % and the unit's floor, see
# scripts/perflib/compare.py).
#
#   scripts/device-check.sh [--no-install] [--serial SERIAL] [more scripts/perf.py run options]
#
# Needs: the Android SDK and NDK (see android/build.sh), adb, a phone with the screen unlocked
# and kept on (`adb shell svc power stayon usb`).
set -euo pipefail
cd "$(dirname "$0")/.."
install=(--install)
if [[ "${1:-}" == "--no-install" ]]; then
    install=()
    shift
fi
exec python3 scripts/perf.py run android --mode swipe --repeat 3 --compare --fail "${install[@]}" "$@"
