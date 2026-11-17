#!/usr/bin/env bash
# Generates a project from templates/app and builds it for the desktop and the web (and Android
# with --android), against this checkout's deltaui. Needs cargo-generate (CARGO_GENERATE, default
# on the PATH) and Trunk.
#   scripts/check-template.sh [--android]
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
CG=${CARGO_GENERATE:-cargo-generate}
OUT=$(mktemp -d)
trap 'rm -rf "$OUT"' EXIT
cd "$OUT"
"$CG" generate --path "$ROOT/templates/app" --name check-app \
  --define title="Check App" --define app_id=dev.example.checkapp --vcs none --silent
cd check-app
# This checkout's deltaui instead of the release, so a template change and an API change are
# checked together.
cat >> Cargo.toml <<TOML

[patch.crates-io]
deltaui = { path = "$ROOT/crates/deltaui" }
deltaui_reactive = { path = "$ROOT/crates/reactive" }
deltaui_macros = { path = "$ROOT/crates/macros" }
TOML
CARGO_TARGET_DIR=$ROOT/target/template cargo build
CARGO_TARGET_DIR=$ROOT/target/template trunk build
if [ "${1:-}" = --android ]; then
  CARGO_TARGET_DIR=$ROOT/target/template android/build.sh
fi
echo "template ok"
