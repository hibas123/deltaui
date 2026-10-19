#!/usr/bin/env bash
# Creates the key that signs release builds (once; keep the file and the passwords safe: an app
# can only be updated with the key it was first published with).
#   android/make-keystore.sh [path]      default: android/release.keystore (git-ignored)
# Then build with:
#   DELTAUI_KEYSTORE=... DELTAUI_KEYSTORE_PASSWORD=... android/build.sh --release
set -euo pipefail
cd "$(dirname "$0")/.."
export JAVA_HOME=${JAVA_HOME_ANDROID:-$HOME/Android/jdk}
OUT=${1:-android/release.keystore}
ALIAS=${DELTAUI_KEY_ALIAS:-deltaui}
[ -e "$OUT" ] && { echo "$OUT exists; not overwriting it" >&2; exit 1; }
read -r -s -p "Password for the keystore (and the key): " PASSWORD; echo
"$JAVA_HOME/bin/keytool" -genkeypair -v -keystore "$OUT" -alias "$ALIAS" \
  -keyalg RSA -keysize 4096 -validity 36500 \
  -storepass "$PASSWORD" -keypass "$PASSWORD" \
  -dname "${DELTAUI_KEY_DN:-CN=deltaui, O=deltaui}"
echo "created $OUT (alias $ALIAS)"
echo "build with: DELTAUI_KEYSTORE=$OUT DELTAUI_KEYSTORE_PASSWORD=... android/build.sh --release"
