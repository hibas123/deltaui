# 05 Platform support

State: deltaui 0.0.38 (`0cd0cf2`). Tiers follow your scoping answers: tier 1 = Linux Wayland,
Android, Web; tier 2 = Windows; aspirational = X11, macOS.

## What was run in this audit

| Platform | What was done | Result |
|---|---|---|
| Linux, headless | `cargo build`, `cargo test` (497 passed, 0 failed), `cargo clippy -D warnings` (clean), `cargo fmt --check` (clean), `cargo doc` (34 warnings) with CI's feature set | passes (`scratch/logs/{build,test,clippy,fmt,doc}.log`) |
| Linux, Wayland (Hyprland, workspace 7) | Release gallery: start, 1 s benchmark, 12 s idle with GPU and with CPU renderer | runs; idle 0.13 s CPU / 12 s; RSS 111 MB (GPU), 64 MB (CPU) (`desk-*.log`). The workspace was not visible, so nothing visual was judged on a real Wayland surface |
| Android (OnePlus 9 Pro, Android 14) | Release APK built with `android/build.sh`, installed; cold start ×3; typing, autocorrect and Backspace on Gboard; drawer; scroll frame rate; memory; idle CPU; `simpleperf` | runs; start 252 to 271 ms; 116.9 fps; text input works; INC-01 found (`android-*.txt`, `scratch/shots/android-*.png`) |
| Web (headless Chromium) | `trunk build --release --cargo-profile web`; `scripts/web-check.py --gpu off` and `--gpu webgpu` on the Inputs page | renders with both renderers (`scratch/shots/web-off.png`, `web-webgpu.png`); one 404 for a missing resource in the console; no input was driven |
| Windows (MinGW build under Wine, Xvfb) | Release build; run with default backend, with `DELTAUI_RENDERER=cpu`, with `WGPU_BACKEND=vulkan` | builds with 5 warnings; default backend panics under Wine (INC-08); CPU and Vulkan run at about 440 frames/s |
| X11, macOS | nothing run | unverified |

Not done: a real Windows machine, a screen reader on any platform, a CJK input method, a mobile
browser, Firefox/Safari, an Android emulator or a second phone.

## Matrix

Legend: ✅ verified working in this audit · ◐ implemented, read in the code, not exercised here ·
△ partial · ✗ missing · ? unknown. Where a finding applies, its ID is given.

| Feature | Linux Wayland | Android | Web | Windows | X11 | macOS |
|---|---|---|---|---|---|---|
| Builds | ✅ | ✅ | ✅ | ✅ (5 warnings) | ✅ (same binary) | ? (target installed, not built) |
| Runs, draws | ✅ | ✅ | ✅ | ✅ under Wine with CPU or Vulkan; DX12 path panics there (INC-08) | ? | ? |
| GPU renderer | ✅ Vello Hybrid on wgpu | ✅ Vulkan, prewarmed | ✅ WebGPU; ◐ WebGL2 | ◐ | ? | ? |
| CPU fallback | ✅ (`DELTAUI_RENDERER=cpu`) | ◐ | ✅ | ✅ (Wine) | ? | ? |
| Automatic fallback when the GPU fails | △ only if no adapter is found (INC-08) | △ | ✅ restarts and falls back (`web.rs:405-457`, read) | △ (INC-08) | ? | ? |
| Idle without CPU use | ✅ | △ 0 to 1% normally; 100% in the bench build (INC-01) | ◐ rAF only when dirty (`web.rs:505-510`) | ◐ | ? | ? |
| Pointer, wheel | ◐ | ✅ touch, scroll, fling | ◐ | ◐ | ? | ? |
| Multi-touch / pinch | ◐ touchpad pinch | △ (INC-15) | ◐ | ◐ | ? | ? |
| Keyboard, shortcuts | ◐ | ✅ on-screen; ◐ hardware | ◐ (browser keys left to the browser, `web.rs:730-742`) | ◐ | ? | △ editing keys use Cmd for word moves (MIS-05) |
| Text input | ◐ | ✅ typing, autocorrect, Backspace | ◐ hidden textarea | ◐ | ? | ? |
| IME composition | △ preedit handled, candidate window not positioned (MIS-02) | ✅ through the winit fork; composing text not underlined (MIS-05) | △ candidate window at the page corner (MIS-02); no autofill (MIS-03) | △ (MIS-02) | ? | △ |
| On-screen keyboard kinds | n/a | △ text, multiline, password only (MIS-03) | △ (MIS-03) | n/a | n/a | n/a |
| Clipboard (text) | ◐ data-control protocol + fallback | ◐ JNI | ◐ paste event, async read | ◐ `copypasta` | ◐ | ◐ |
| Clipboard (images, files) | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ (MIS-07) |
| File drop into the app | ◐ own Wayland data device (`wayland_dnd.rs`) | ◐ via share intents | ◐ | ◐ winit | ◐ winit | ◐ winit |
| Drag out of the app | ◐ | ✗ | ◐ (`web.rs:744-806`) | ✗ | ✗ | ✗ (MIS-07) |
| File dialogs | ◐ `rfd` + built-in picker fallback | ◐ document picker through `DeltauiActivity` | ◐ `rfd` | ◐ | ◐ | ◐ |
| Several windows | ◐ | ✗ `window()` is a no-op (INC-02) | ✗ (INC-02) | ◐ | ◐ | ◐ |
| Window chrome (fullscreen, frameless, icon, on top) | ✗ | n/a | n/a | ✗ | ✗ | ✗ (MIS-06) |
| Transparent / blurred window | ◐ | ◐ "not tested on devices" (`app.rs:41-46`) | ◐ | ◐ acrylic | ◐ | ◐ |
| Dark/light follows the system | ? winit `ThemeChanged` only (MIS-07 hypothesis) | ◐ | ✅ light in headless Chromium (`web-webgpu.png`) | ◐ | ? | ◐ |
| System font scale | ✗ | ◐ | ✗ | ✗ | ✗ | ✗ (MIS-07) |
| Safe area / insets | n/a | ✅ content clear of bars; costly lookup (PERF-04) | ◐ | n/a | n/a | n/a |
| Screen reader | ◐ `accesskit_unix` (own wiring, `access.rs`) | ◐ TalkBack via forked `accesskit_android` | ◐ ARIA mirror, switched on by a placeholder button | ◐ `accesskit_winit` | ◐ | ◐ |
| Notifications | ✗ | ◐ | ✗ | ✗ | ✗ | ✗ (MIS-07) |
| Camera / QR | ◐ v4l2 | ◐ Camera2 | ◐ `getUserMedia` | ◐ Media Foundation | ◐ | ◐ AVFoundation |
| Persistence, dirs | ◐ | ◐ | ◐ localStorage | ◐ | ◐ | ◐ |
| Automated tests | ✅ headless suite | ✗ | ✗ | ✗ | ✗ | ✗ |
| CI | fmt, clippy, tests | `cargo check`, manual/cron, "has not been run yet" (`docs/ci.md`) | `cargo check` | `cargo check` (MinGW) | none | none |

## Findings

### PLAT-01 Only the headless Linux configuration is tested; the other targets are compiled at most

- **Category:** test coverage, CI
- **Severity:** high
- **Evidence (read, plus two bugs found by simply running):** `.woodpecker/ci.yaml` runs fmt,
  clippy and tests on Linux and `cargo check` for wasm and Windows; `.woodpecker/android.yaml` is
  manual/cron and, per `docs/ci.md`, "has not been run yet", as the pipelines themselves "have
  not run on a Woodpecker server". No job builds a release, runs the web build in a browser,
  installs an APK, or builds with default features and `-D warnings` (INC-11). In this audit one
  manual run per platform found INC-01 (Android CPU spin) and INC-08 (Windows start-up panic
  under Wine), and reading found INC-02 (windows on web and Android) and INC-03, none of which
  a headless test can see. The scripts to do better exist (`scripts/web-check.py`,
  `scripts/perf.py`, `scripts/android-fps.py`) but are run by hand.
- **Impact:** G2. Regressions on two of the three tier-1 platforms reach consumers; the
  consumers' own notes show that this is how bugs were found so far
  (`FGraph/frontend-deltaui/DELTAUI_BUGS.md`, `AndroidLauncherCyberpunk/DELTAUI_LIMITS.md`).
- **Proposed fix:** (1) get the existing pipelines running; (2) add a web smoke job: build with
  Trunk, run `web-check.py` for both renderers, fail on console errors, keep the screenshot;
  (3) add a "second host" to the test suite: run a subset of the harness tests against the real
  web host in headless Chromium through `wasm-bindgen-test`; (4) a nightly device job on a
  self-hosted runner with the phone attached: install, cold start, idle CPU, `android-fps.py`,
  compared against `perf/baselines/android.json`; (5) a Wine job for Windows with
  `DELTAUI_RENDERER=cpu`.
- **Effort:** L
- **Breaking change:** no

### PLAT-02 The platform claims in the README are ahead of what is verified

- **Category:** documentation
- **Severity:** low
- **Evidence (read):** README `## Platforms` marks Windows "✅ builds and runs (checked with MinGW
  + Wine)" although the default renderer path panics under Wine today (INC-08), and macOS "should
  work (winit), untested". The feature list at the top says "One codebase for Linux (Wayland),
  Windows, the web and Android" without the gaps of INC-02, MIS-06 and MIS-07. X11 is not
  mentioned at all although the Linux binary contains winit's X11 backend.
- **Impact:** G7 (trust of early adopters).
- **Proposed fix:** replace the table by the matrix above (kept current by PLAT-01's jobs), with a
  date and a "last verified on" column.
- **Effort:** S
- **Breaking change:** no

### PLAT-03 X11 and macOS are unknown

- **Category:** unverified platform
- **Severity:** low (aspirational tier)
- **Evidence:** nothing in the repository runs on either; 32 `target_os = "macos"` conditions and
  an AVFoundation camera backend exist (`camera/macos.rs`) and have, by the README's own words,
  never run. On X11 the Wayland-only pieces (`wayland_dnd.rs`, `wl-clipboard-rs`) are skipped at
  run time when no Wayland connection exists (read: `WaylandDnd::new` returns `None`).
- **How to verify:** X11: run the gallery under Xwayland with `WAYLAND_DISPLAY` unset, or in
  Xephyr; macOS: a GitHub-hosted macOS runner with `cargo test` and a screenshot of the gallery.
- **Proposed fix:** one manual pass each, then record the result in the matrix; no engineering
  before that.
- **Effort:** S (to verify)
- **Breaking change:** no
