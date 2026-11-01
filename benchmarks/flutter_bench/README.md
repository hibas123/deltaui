# Flutter replica of the deltaui benchmark page

`crates/gallery/src/pages/bench.rs` rebuilt in Flutter, to have a reference for how fast or slow
deltaui is overall. Same page, same amounts of data, same changes per tick:

- 12 KPI tiles (value, delta badge, 130x32 sparkline of 60 points, progress bar)
- chart: 8 series x 600 points
- People card: search, sort, virtual list of 10k rows (avatar, name, email, tags, team, status, load, score)
- orders table (20k rows, sortable, multi-select), tree (8 children per level, 5 deep), heat map (800 cells)
- event log (1000 lines)
- live data every 16 ms: all series/sparklines step, 1/50 of the loads and 1/10 of the heat cells change,
  one log line is added

Flutter 3.47 (stable, installed with `fvm`, pinned in `.fvmrc`), Material 3, release mode.

## Running

```
fvm flutter pub get

# desktop (Linux, Hyprland: opens floating on workspace 7)
fvm flutter build linux --release --dart-define=BENCH=true
./run_desktop.py --repeat 3 --live on --save results/flutter-desktop-on.json   # and --live off

# web (headless Chromium, no frame limit)
fvm flutter build web --release --no-web-resources-cdn --dart-define=BENCH=true
./run_web.py --repeat 3 --live on --save results/flutter-web-on.json
./run_phoneweb_deltaui.py --live on      # deltaui in Chrome on the phone (needs `perf.py run web --build`)

# Android phone (adb; JAVA_HOME must be a JDK 21: the system JDK 27 breaks AGP's jlink step)
JAVA_HOME=~/Android/jdk fvm flutter build apk --release --dart-define=BENCH=true            # build/variants/live-on.apk
JAVA_HOME=~/Android/jdk fvm flutter build apk --release --dart-define=BENCH=true --dart-define=LIVE=false   # live-off.apk
./run_android.py --repeat 3 --live on --save results/flutter-android-on.json
./run_android.py --app deltaui --repeat 3 --live on --save results/deltaui-android-on.json

./compare.py        # deltaui (perf/results, labels cmp-*) next to Flutter (results/)
```

The deltaui side comes from `scripts/perf.py` runs labelled `cmp-<target>-live0|live1`
(`DELTAUI_LIVE=0|1 scripts/perf.py run desktop --pages bench --repeat 3 --label cmp-desktop-live0`).

`BENCH=true` starts the live data, scrolls the page by itself on every frame (down for 120 frames,
then up) and keeps asking for the next frame, like deltaui's `DELTAUI_BENCH`: the frame rate is then
what the content (or the display) allows. Once per second the app prints a `flutterbench:` line
(build/raster time per frame from `FrameTiming`, frame gaps).

## How to read the comparison

The frame rates differ (Flutter's Linux embedder renders at ~60 fps even on a 144 Hz display, the
phone is at 60), and the page ticks every 16 ms regardless. A Flutter frame at 60 fps carries one
tick, a deltaui frame at 144 fps 0.43 of one, so cost per frame alone flatters the faster one. Each
side is measured with the live data off and on and split into

- cost of a **frame** = per-frame CPU with no data changing (the page just scrolls)
- cost of a **tick** = (per-frame CPU on - off) x fps / 62.5 ticks per second

CPU is user+sys of the process (all threads) on desktop and phone, the main thread in the browser.
`work` is the renderer phases only (deltaui scene+encode+present+GPU wait, Flutter build+raster).

## Differences between the two pages (read before quoting numbers)

- **Widgets**: Flutter uses Material widgets (`SegmentedButton`, `TextField`, ...), deltaui its own.
  Roughly the same visual structure, not pixel-identical.
- **Random numbers**: 32-bit xorshift here (Dart on the web has no 64-bit ints), 64-bit in Rust. The
  data differ, the shape and sizes do not.
- **Event log**: Flutter builds a reverse `ListView.builder` (only visible lines exist). deltaui makes
  one widget per line (1000). `--dart-define=EAGER_LOG=true` builds all lines eagerly for a closer
  match (not part of the numbers above).
- **Repaint isolation**: the Flutter page uses `RepaintBoundary` around tiles, chart and heat map so
  unchanged layers are not repainted; deltaui re-encodes the whole scene each frame it draws.
- **Frame rate limits**: Linux/GTK embedder ~60 fps, the phone 60 fps; deltaui renders at the
  display rate (144 Hz desktop). That is why the frame/tick split exists.
- **Scrolling**: deltaui's synthetic scroll sends wheel events (3 lines per tick), Flutter jumps 24 px
  per frame, the same direction flips every 120 frames. The scrolled distance per second differs.
- **Event path**: deltaui's frame statistics exclude event-path pass work; Flutter's `FrameTiming`
  covers build+layout+paint and raster. CPU per frame (from `/usr/bin/time` or `/proc`) is the
  comparable number, `work` is indicative only.
- **Web**: Flutter's default web renderer (CanvasKit, 5.4 MB wasm + 2.5 MB JS, 3.0 MB gzip) against
  deltaui's wasm bundle; both in headless Chromium without frame limit. `--no-web-resources-cdn`
  makes Flutter load CanvasKit locally.
- **Phone**: one device (LE2123), one thermal state; Play Protect asks about each install and has to
  be dismissed ("Nicht senden") or `adb install` hangs.
- Machine noise moves results by 10-50% (see `docs/performance.md`); numbers from different days or
  machines don't compare.
