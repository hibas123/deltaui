#!/usr/bin/env bash
# Builds the gallery: the Rust library with cargo, then the Java side with Gradle.
#   android/build.sh [--release|--profile] [--aab] [--abis arm64-v8a,x86_64] [--bench] [--features a,b] [--install]
#     --release   a release APK: optimized, shrunk (R8), signed (see below)
#     --profile   a release build that simpleperf can sample (never publish it)
#     --aab       a release app bundle for Google Play (implies --release)
#     --abis      the CPU architectures to build (default arm64-v8a; add x86_64 for emulators)
#     --bench     adds the gallery's "Benchmark" page (the `bench` feature)
#     --features  more gallery features, e.g. `devtools` (Ctrl+Shift+I) or `debug-overlay`
#     --install   installs the APK on the connected device and starts it
# Signing (release): DELTAUI_KEYSTORE, DELTAUI_KEYSTORE_PASSWORD, DELTAUI_KEY_ALIAS (default
# "deltaui"), DELTAUI_KEY_PASSWORD; see android/make-keystore.sh. Without a keystore the release
# is signed with the debug key.
# DELTAUI_VERSION_NAME and DELTAUI_VERSION_CODE override the version for CI builds.
# Needs the Android SDK + NDK (ANDROID_HOME, default ~/Android/Sdk), JDK 21 (JAVA_HOME,
# default ~/Android/jdk), Gradle (default ~/Android/gradle-*) and the rust targets of the ABIs
# (`rustup target add aarch64-linux-android x86_64-linux-android`).
set -euo pipefail
cd "$(dirname "$0")/.."

export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export JAVA_HOME=${JAVA_HOME_ANDROID:-$HOME/Android/jdk}
NDK=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
GRADLE=${GRADLE:-$(ls -d "$HOME"/Android/gradle-*/bin/gradle | tail -1)}
API=26
PROFILE=debug; VARIANT=debug; FLAGS=(); TASK=assembleDebug; INSTALL=0; ABIS=arm64-v8a; OUTPUT=apk
FEATURES=()
while [ $# -gt 0 ]; do
  case $1 in
    --release) PROFILE=release; VARIANT=release; FLAGS=(--release); TASK=assembleRelease;;
    --profile) PROFILE=release; VARIANT=profile; FLAGS=(--release); TASK=assembleProfile;;
    --aab) PROFILE=release; FLAGS=(--release); TASK=bundleRelease; OUTPUT=bundle;;
    --abis) ABIS=$2; shift;;
    --bench) FEATURES=(--features bench);;
    --features) FEATURES=(--features "$2"); shift;;
    --install) INSTALL=1;;
    *) echo "unknown option $1" >&2; exit 2;;
  esac
  shift
done

BIN=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin
rm -rf android/app/src/main/jniLibs
for ABI in ${ABIS//,/ }; do
  case $ABI in
    arm64-v8a) TARGET=aarch64-linux-android; CLANG=aarch64-linux-android;;
    x86_64) TARGET=x86_64-linux-android; CLANG=x86_64-linux-android;;
    *) echo "unsupported ABI $ABI" >&2; exit 2;;
  esac
  UPPER=$(echo "$TARGET" | tr 'a-z-' 'A-Z_')
  export "CC_${TARGET//-/_}=$BIN/${CLANG}${API}-clang"
  export "CXX_${TARGET//-/_}=$BIN/${CLANG}${API}-clang++"
  export "AR_${TARGET//-/_}=$BIN/llvm-ar"
  export "CARGO_TARGET_${UPPER}_LINKER=$BIN/${CLANG}${API}-clang"
  # The gallery crate is a plain library; the activity loads it as a cdylib.
  # 16 KB pages (Pixel 8+ can run with them, Google Play requires it): NDK 27 still links 4 KB.
  cargo rustc --locked -p gallery --lib --crate-type cdylib --target "$TARGET" "${FLAGS[@]}" "${FEATURES[@]}" \
    -- -C link-arg=-Wl,-z,max-page-size=16384
  mkdir -p "android/app/src/main/jniLibs/$ABI"
  cp "target/$TARGET/$PROFILE/libgallery.so" "android/app/src/main/jniLibs/$ABI/"
done

VERSION_NAME=${DELTAUI_VERSION_NAME:-$(cargo metadata --locked --no-deps --format-version 1 | python3 -c \
  'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]=="gallery"))')}
VERSION_CODE=${DELTAUI_VERSION_CODE:-$(git rev-list --count HEAD 2>/dev/null || echo 1)}
(cd android && "$GRADLE" --console=plain -q "$TASK" \
  -PversionName="$VERSION_NAME" -PversionCode="$VERSION_CODE")

if [ $OUTPUT = bundle ]; then
  echo "built $(ls android/app/build/outputs/bundle/release/*.aab | head -1)"
  exit 0
fi
APK=$(ls android/app/build/outputs/apk/${VARIANT}/*.apk | head -1)
echo "built $APK"
if [ $INSTALL = 1 ]; then
  ADB=$ANDROID_HOME/platform-tools/adb
  $ADB install -r "$APK"
  $ADB shell am start -n dev.hibas.deltaui.gallery${DELTAUI_APP_ID_SUFFIX:-}/dev.hibas.deltaui.gallery.MainActivity
fi
