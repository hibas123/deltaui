# {{title}}

A [deltaui](https://crates.io/crates/deltaui) app for the desktop, the web and Android. The view
tree is in `src/lib.rs`; `src/main.rs` starts it on the desktop and the web, `android_main` in
`src/lib.rs` on Android.

## Desktop

```sh
cargo run
```

## Web

Needs [Trunk](https://trunkrs.dev) and the wasm target:

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk
trunk serve --open          # http://127.0.0.1:8080, rebuilds on changes
trunk build --release       # the site in dist/
```

## Android

Needs the Android SDK with an NDK (`ANDROID_HOME`, default `~/Android/Sdk`), a JDK 17 or 21
(`JAVA_HOME`), Gradle 8.9 or newer (`gradle` on the `PATH`, or `GRADLE=/path/to/gradle`) and the
Rust targets:

```sh
rustup target add aarch64-linux-android x86_64-linux-android
android/build.sh --install                  # debug APK on the connected phone
android/build.sh --abis x86_64 --install    # for the emulator
android/build.sh --release                  # release APK; android/make-keystore.sh for the key
android/build.sh --aab                      # app bundle for Google Play
```

The app id is `{{app_id}}` (`android/app/build.gradle.kts`), the name shown under the icon is in
`android/app/src/main/res/values/strings.xml`, the icon in `android/app/src/main/res/drawable`.
