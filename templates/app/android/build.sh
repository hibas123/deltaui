#!/usr/bin/env bash
# Builds the Android app: the Rust library with cargo, then the APK with Gradle.
#   android/build.sh [--release] [--aab] [--abis arm64-v8a,x86_64] [--install]
#     --release   a release APK: optimized, shrunk (R8), signed (see app/build.gradle.kts)
#     --aab       a release app bundle for Google Play (implies --release)
#     --abis      the CPU architectures to build (default arm64-v8a; add x86_64 for emulators)
#     --install   installs the APK on the connected device and starts it
# Needs the Android SDK and NDK (ANDROID_HOME, default ~/Android/Sdk; the newest NDK in it),
# a JDK 17 or 21 (JAVA_HOME), Gradle 8.9 or newer (GRADLE, default: `gradle` on the PATH) and
# the Rust targets: rustup target add aarch64-linux-android x86_64-linux-android
set -euo pipefail
cd "$(dirname "$0")/.."

CRATE={{project-name}}
LIB={{crate_name}}
APP_ID={{app_id}}

export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
NDK=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
GRADLE=${GRADLE:-gradle}
API=26
PROFILE=debug; VARIANT=debug; FLAGS=(); TASK=assembleDebug; INSTALL=0; ABIS=arm64-v8a; OUTPUT=apk
while [ $# -gt 0 ]; do
  case $1 in
    --release) PROFILE=release; VARIANT=release; FLAGS=(--release); TASK=assembleRelease;;
    --aab) PROFILE=release; FLAGS=(--release); TASK=bundleRelease; OUTPUT=bundle;;
    --abis) ABIS=$2; shift;;
    --install) INSTALL=1;;
    *) echo "unknown option $1" >&2; exit 2;;
  esac
  shift
done

case $(uname -s) in
  Linux) HOST=linux-x86_64;;
  Darwin) HOST=darwin-x86_64;;
  *) echo "build on Linux or macOS (or adapt the NDK path below)" >&2; exit 2;;
esac
BIN=$NDK/toolchains/llvm/prebuilt/$HOST/bin

rm -rf android/app/src/main/jniLibs
for ABI in ${ABIS//,/ }; do
  case $ABI in
    arm64-v8a) TARGET=aarch64-linux-android;;
    x86_64) TARGET=x86_64-linux-android;;
    *) echo "unsupported ABI $ABI" >&2; exit 2;;
  esac
  UPPER=$(echo "$TARGET" | tr 'a-z-' 'A-Z_')
  export "CC_${TARGET//-/_}=$BIN/${TARGET}${API}-clang"
  export "CXX_${TARGET//-/_}=$BIN/${TARGET}${API}-clang++"
  export "AR_${TARGET//-/_}=$BIN/llvm-ar"
  export "CARGO_TARGET_${UPPER}_LINKER=$BIN/${TARGET}${API}-clang"
  # 16 KB pages: Google Play requires them; NDK 27 still links for 4 KB by default.
  cargo rustc -p "$CRATE" --lib --crate-type cdylib --target "$TARGET" "${FLAGS[@]}" \
    -- -C link-arg=-Wl,-z,max-page-size=16384
  mkdir -p "android/app/src/main/jniLibs/$ABI"
  cp "${CARGO_TARGET_DIR:-target}/$TARGET/$PROFILE/lib$LIB.so" "android/app/src/main/jniLibs/$ABI/"
done

# deltaui's Java activity ships inside the crate: hand its directory to Gradle.
DELTAUI_JAVA=$(cargo metadata --format-version 1 | python3 -c '
import json, sys
m = json.load(sys.stdin)
path = next(p["manifest_path"] for p in m["packages"] if p["name"] == "deltaui")
print(path.rsplit("/Cargo.toml", 1)[0] + "/android/java")')
VERSION_NAME=$(cargo metadata --no-deps --format-version 1 | python3 -c \
  "import json,sys; print(next(p['version'] for p in json.load(sys.stdin)['packages'] if p['name']=='$CRATE'))")
VERSION_CODE=$(git rev-list --count HEAD 2>/dev/null || echo 1)
(cd android && "$GRADLE" --console=plain -q "$TASK" \
  -PversionName="$VERSION_NAME" -PversionCode="$VERSION_CODE" -PdeltauiJava="$DELTAUI_JAVA")

if [ $OUTPUT = bundle ]; then
  echo "built $(ls android/app/build/outputs/bundle/release/*.aab | head -1)"
  exit 0
fi
APK=$(ls android/app/build/outputs/apk/$VARIANT/*.apk | head -1)
echo "built $APK"
if [ $INSTALL = 1 ]; then
  ADB=$ANDROID_HOME/platform-tools/adb
  "$ADB" install -r "$APK"
  "$ADB" shell am start -n "$APP_ID/dev.hibas.deltaui.DeltauiActivity"
fi
