# CI (Woodpecker)

The pipelines are in `.woodpecker/`. Enable the repository in Woodpecker (it needs the forge
webhook, as for any repository); `ci.yaml` then runs on every push and pull request.

| Workflow | When | What |
|---|---|---|
| `ci.yaml` | push, pull request, manual | `cargo fmt --check`; `clippy -D warnings` on our crates, with the test features and with default features; the headless tests (Vello CPU, no GPU or display); the API docs with warnings denied and every doc example compiled; `clippy -D warnings` for the web (wasm32) and Windows (MinGW) |
| `android.yaml` | manual, cron | `clippy -D warnings` for Android arm64 with the NDK (r27c, about 600 MB, downloaded each time) |
| `gallery-release.yaml` | version tag, manual | Builds the arm64 Gallery APK. A tag such as `v0.6.19` publishes the signed APK and its SHA-256 checksum on the tag's Forgejo release. |
| `arch-release.yaml` | version tag | Builds the gallery and Theme Studio as Arch packages (`deltaui-gallery`, `deltaui-theme-studio`, one PKGBUILD in `packaging/arch`) in an `archlinux:base-devel` container and uploads them to the Forgejo Arch registry. |
| `web.yaml` | push, pull request, manual | `scripts/web-smoke.sh`: the gallery built with Trunk and opened in headless Chromium, three pages with WebGPU and with the CPU renderer; fails on console errors, exceptions, and pages that draw nothing |
| `windows.yaml` | push, pull request, manual | `scripts/wine-smoke.sh`: the gallery built for Windows (MinGW) and run under Wine in Xvfb with the default renderer (which has to fall back to the CPU there) and the CPU renderer; fails on an error exit or no frames |
| `device.yaml` | cron, manual | `scripts/device-check.sh` on a runner with the phone attached: start time, idle CPU and the swipe frame rate per page against `perf/baselines/android.json` |

Run the same checks locally:

```sh
cargo fmt --all --check
cargo clippy --locked --no-deps -p deltaui -p deltaui_reactive -p deltaui_macros -p gallery \
    --all-targets --features deltaui/testing,deltaui/camera,deltaui/icons,deltaui/highlight,deltaui/markdown-editor -- -D warnings -A clippy::cargo_common_metadata
cargo clippy --locked --no-deps -p deltaui -p deltaui_reactive -p deltaui_macros -p gallery \
    --all-targets -- -D warnings -A clippy::cargo_common_metadata
for target in wasm32-unknown-unknown x86_64-pc-windows-gnu; do
    cargo clippy --locked --no-deps -p deltaui -p deltaui_reactive -p gallery --target $target \
        -- -D warnings -A clippy::cargo_common_metadata
done
cargo test --locked --no-fail-fast -p deltaui -p deltaui_reactive -p deltaui_macros -p gallery \
    --features deltaui/testing,deltaui/camera,deltaui/icons,deltaui/highlight,deltaui/markdown-editor
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p deltaui -p deltaui_reactive -p deltaui_macros --all-features
cargo test --doc -p deltaui -p deltaui_reactive --all-features
```

The smoke tests and the device check are scripts first, so they run the same way by hand:

```sh
scripts/web-smoke.sh            # needs trunk, chromium, python3-websockets
scripts/wine-smoke.sh           # needs the MinGW target, wine, xvfb-run
scripts/device-check.sh         # needs the phone (adb) and the Android SDK/NDK
```

### Gallery APK releases

The Gallery uses the same Android builder image as BuddyBox. In the DeltaUI repository's
Woodpecker settings, configure these secrets for tag events:

| Secret | Value |
|---|---|
| `android_keystore_base64` | Base64-encoded Gallery release keystore from `android/make-keystore.sh` |
| `android_keystore_password` | Keystore password |
| `android_key_alias` | Signing key alias. Use `deltaui` for the default key. |
| `android_key_password` | Signing key password. Use the keystore password for the default key. |
| `sccache_memcached_endpoint` | Same Memcached URL as BuddyBox, in the form `tcp://host:11211` |
| `forgejo_token` | Forgejo token with repository write access to DeltaUI releases |

Keep the Gallery release key for future updates. Pushing a `vMAJOR.MINOR.PATCH` tag
sets the APK's version name from the tag and its version code from the full commit count.
The workflow adds `deltaui-gallery-<tag>.apk` and `deltaui-gallery-<tag>.apk.sha256` to the
Forgejo release. If a release already exists for the tag, it keeps its description and other
assets. Obtainium can use the DeltaUI repository as a Forgejo source.
A manual Woodpecker run builds and verifies the APK without publishing it. Make the
build step's secrets available for manual events as well if you use these runs.
The build logs sccache statistics. When sccache setup fails, Cargo builds directly.

### Arch packages

A `vMAJOR.MINOR.PATCH` tag also builds `deltaui-gallery` and `deltaui-theme-studio` with
`scripts/build-arch.sh` and uploads them with `scripts/upload-arch.sh` to the pacman
repository of the Forgejo packages (the way BuddyBox publishes its desktop client). The
upload uses the `forgejo_token` secret, so that token needs the `write:package` scope as
well as access to the releases. Forgejo signs the packages and builds the database itself.
To install:

```sh
wget -O sign.gpg https://git.hibas.dev/api/packages/hibas123/arch/repository.key
sudo pacman-key --add sign.gpg
sudo pacman-key --lsign-key hibas123@noreply.git.hibas.dev
# /etc/pacman.conf:
#   [hibas123.extra.git.hibas.dev]
#   SigLevel = Required
#   Server = https://git.hibas.dev/api/packages/hibas123/arch/extra/$arch
sudo pacman -Sy deltaui-gallery deltaui-theme-studio
```

The version comes from the tag. Run `scripts/build-arch.sh` (with `MAKEPKG_FLAGS=--nodeps`
if the makedepends are not installed) to build the packages locally into `dist/`.

### The phone runner

`device.yaml` asks for a runner with the label `phone=attached`: a Woodpecker agent on the machine
the phone is plugged into, with the local backend (no containers) and adb, the Android SDK and
NDK and a JDK as for `android/build.sh`. Set `WOODPECKER_BACKEND=local` and
`WOODPECKER_AGENT_LABELS=phone=attached` for that agent, and add a cron job (for example nightly)
in the repository settings. The phone has to stay unlocked with the screen on while it charges:
`adb shell svc power stayon usb`. Without such a runner the job waits; run the script by hand
before a release instead.

The baseline in `perf/baselines/android.json` is a measured run (`scripts/perf.py baseline
android` makes the latest one the baseline). Replace it deliberately, after looking at what got
worse: the check compares with whatever is there.

## What is linted

Only our crates (`--no-deps`). winit and the other forked crates are dependencies of ours, so
they are not linted (they have upstream's lints, not ours).

## Speed

A cold run compiles every dependency (with optimizations, `[profile.dev.package."*"]`). In a fresh
`rust:1` container on a development machine, compiling and running all tests took about a minute,
and each of the lint and check steps 15 to 20 seconds on top; a CI runner may be slower.
Woodpecker keeps nothing between runs by default. To keep the build, mount a volume for Cargo's
registry and the target directory in the steps of `ci.yaml` (an admin has to mark the repository
*trusted* with *volumes* allowed first):

```yaml
    environment:
      <<: *env
      CARGO_HOME: /cache/cargo
      CARGO_TARGET_DIR: /cache/target
    volumes:
      - deltaui-cache:/cache
```

Alternatives are an S3 cache plugin or `sccache`.

## How it was checked

Each step's commands were run in a clean `docker.io/library/rust:1` container with only the
packages listed in `ci.yaml` installed: 264 tests passed, and format, lint, web and Windows checks
succeeded. The web and Windows smoke jobs were run the same way (Chromium 156 and Wine 10 from
Debian 13); the Wine job found a panic in wgpu's adapter search that now falls back to the CPU.
The device check was run by hand on a OnePlus 9 Pro. The Android workflow (NDK download) has not
been run yet, and the pipeline files themselves have not run on a Woodpecker server.

In a container, headless Chromium runs WebGPU on a software adapter but captures its canvases
as blank (even a plain page that clears one to red), so `web.yaml` checks the WebGPU pages for
errors only (`GPU_SCREENSHOTS=0`) and the CPU renderer's pages also for what they draw.

## Not covered

- The GPU renderer at run time on a real GPU (the web job runs WebGPU on a software adapter,
  the Wine job falls back to the CPU), the Linux desktop shells (Wayland, X11), and macOS.
  `scripts/bench-desktop.py` and `scripts/perf.py` measure the desktop by hand.
- The test harness against the real web host (`wasm-bindgen-test` in a browser): not yet.
- The all-pages-by-theme-switch test (`crates/gallery/tests/theme_editor.rs`) takes about 40
  seconds in a debug build. It runs with the rest; give it its own step if it becomes a problem.
