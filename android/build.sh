#!/usr/bin/env bash
# Builds the gallery APK: the Rust library with cargo, then the Java side with Gradle.
#   android/build.sh [--release] [--install]
# Needs the Android SDK + NDK (ANDROID_HOME, default ~/Android/Sdk), JDK 21 (JAVA_HOME,
# default ~/Android/jdk), Gradle (default ~/Android/gradle-*) and the rust target
# `aarch64-linux-android`.
set -euo pipefail
cd "$(dirname "$0")/.."

export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export JAVA_HOME=${JAVA_HOME_ANDROID:-$HOME/Android/jdk}
NDK=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
GRADLE=${GRADLE:-$(ls -d "$HOME"/Android/gradle-*/bin/gradle | tail -1)}
API=26
TARGET=aarch64-linux-android
PROFILE=debug; FLAGS=(); TASK=assembleDebug; INSTALL=0
for a in "$@"; do
  case $a in --release) PROFILE=release; FLAGS=(--release); TASK=assembleRelease;; --install) INSTALL=1;; esac
done

BIN=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin
export CC_aarch64_linux_android=$BIN/${TARGET}${API}-clang
export CXX_aarch64_linux_android=$BIN/${TARGET}${API}-clang++
export AR_aarch64_linux_android=$BIN/llvm-ar
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$BIN/${TARGET}${API}-clang

cargo build -p gallery --lib --target $TARGET "${FLAGS[@]}"
JNI=android/app/src/main/jniLibs/arm64-v8a
mkdir -p $JNI && cp target/$TARGET/$PROFILE/libgallery.so $JNI/

(cd android && "$GRADLE" --console=plain -q "$TASK")
APK=$(ls android/app/build/outputs/apk/${PROFILE}/*.apk | head -1)
echo "built $APK"
if [ $INSTALL = 1 ]; then
  ADB=$ANDROID_HOME/platform-tools/adb
  $ADB install -r "$APK"
  $ADB shell am start -n dev.hibas.deltaui.gallery/.MainActivity
fi
