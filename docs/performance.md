# Measuring performance

`scripts/perf.py` measures the gallery on four targets and stores every run in one format, so
runs can be compared over time and between changes.

| Target     | What it measures                                                                 | Needs |
|------------|-----------------------------------------------------------------------------------|-------|
| `headless` | interaction timings of the real gallery without window or GPU (CPU renderer): scrolling, drags, theme changes, page build, live data | cargo |
| `desktop`  | per page, real window with the GPU renderer: work per phase, CPU time per frame, memory (forced redraws) | a display, `cargo build --release -p gallery` |
| `web`      | per page in headless Chromium: frame rate and intervals, main-thread time, scene/render split, bundle size | `chromium`, `trunk`, `pip install websockets` |
| `android`  | per page on a connected phone: start-up, frame intervals, jank, CPU load, memory | `adb`, a debug or profile build |

```
scripts/perf.py run headless
scripts/perf.py run desktop --pages lists visuals --seconds 5
scripts/perf.py run web --gpu webgpu          # --build rebuilds with trunk, --dist DIR serves another build
scripts/perf.py run android --install         # builds and installs a profile APK with the bench page
scripts/perf.py run android --mode synthetic  # the app's own forced-redraw benchmark instead of swipes

scripts/perf.py baseline desktop              # latest result becomes perf/baselines/desktop.json
scripts/perf.py compare desktop               # latest against the baseline
scripts/perf.py run desktop --repeat 3 --compare --fail   # median of 3 runs, exit 1 on a regression
scripts/perf.py list
```

## Inventory scroll benchmark

Open **Inventory** in the gallery or use the page key `inventory` (`#inventory` on the web).
It starts with 250 virtualized cards with SVG icons, variable-height text, status badges and
prices. Select **2 500** to exercise a longer list manually. Both sizes use fixed local data so
fresh starts and repeated visits to a card produce the same content.

```sh
scripts/perf.py run android --install --pages inventory --repeat 3
scripts/perf.py run web --build --gpu webgpu --pages inventory
scripts/perf.py run desktop --pages inventory
```

The default Android run includes this page and sends real swipes. The web runner sends wheel
events. The desktop runner measures forced redraws of the visible inventory cards.

## Results

`perf/results/<target>-<time>[-label].json` (gitignored) holds the metrics plus git commit
(`+` when the tree was dirty), host, device and settings. Metrics are
`{name, value, unit, better, samples?}` with stable names (`desktop/lists/work`,
`web/webgpu/bench/fps`, `android/swipe/lists/janky`). `--label` names an experiment.
`perf/baselines/` is committed: the numbers a change is held against, per target. Re-record a
baseline on purpose (`perf.py baseline`) when a change makes things better or the machine changes.

`compare` flags a metric as WORSE when it moved the wrong way by more than `--threshold` (10%)
and by more than a floor per unit (0.05 ms, 2 fps, ...), so noise on tiny numbers is ignored.
Single-outlier metrics (worst frame gap, p99, GPU frame time) are recorded but never gate.

Other programs are the biggest source of noise (a game or a build running beside the benchmark
moved results by 10-50% in both directions). Before every run the tool measures how much of the
CPU others use: above 15% it warns, stores `noisy` in the result and `compare` repeats the warning.
Record baselines on a quiet machine, and compare the best sample of each side (the least disturbed).

Numbers from different machines don't compare; use a baseline per machine (`compare` warns when
the device differs). Use `--repeat 3` or more for anything you want to act on: the file keeps all
samples, the comparison uses the median.

## What each target tells

- **headless** is deterministic and fast to run, and the right place for layout, reactivity and
  event-handling work. It uses the CPU rasterizer, so its "+ render" numbers are not GPU-path costs.
  Add a measurement by calling `deltaui::testing::record_metric(name, value, unit)` in a test of
  `crates/gallery/tests/`; `per_step` there already does it.
- **desktop** is capped by the display's vsync: compare `work` (scene + encode + present + GPU
  wait) and `cpu-per-frame`, not `fps`. Hyprland windows open floating on workspace 7.
- The **bench** page is a dashboard fed by live data. Without the data it is a static page, so the
  benchmarks switch it on: `DELTAUI_BENCH` (desktop), `DELTAUI_LIVE=1` (the android target does
  it), `?live` in the URL (the web target does it). Measure it that way or the numbers say little.
  The event log starts full (1000 lines), so the page is in its steady state from the first frame.
  Until 2026-10-31 it started empty and filled up during the first 16 seconds of live data: frame
  rate and memory seemed to sink and grow with the run time (and results depended on `--seconds`).
  Results recorded before that are not comparable with later ones.
- **web** runs Chromium without frame rate limit so `fps` is capacity. `paint` splits into `scene`
  (our side) and `render-call` (rasterizer or GPU submission). Software-rendered or virtualised
  GPUs make `gpu-frame` meaningless, it is informational.
- **android** `swipe` is real input through the whole system (what a user feels); `synthetic`
  reproduces the desktop numbers on the phone. Pauses between two swipes (> 150 ms) are not frames
  and are dropped. Only debug and profile builds accept the `env_NAME` intent extras that pick the
  page (`DeltauiActivity.applyEnvExtras`); a release build ignores them. Keep the phone awake,
  unlocked and cool: thermal throttling moves results more than most code changes.

## Scroll cache (`.cached()`)

`DELTAUI_CACHE=1` makes the rows of the inventory page `.cached()` sections; with
`DELTAUI_FRAME_STATS` (the android swipe runs set it) the `cache-*` metrics say how the sections
were drawn: from a snapshot (`hit`), live, off the device-pixel grid (`unaligned`) or not eligible
(`rejected`: rows that just came into view are drawn live once, so a scrolling virtual list always
has some). A phone's own copy of the gallery with another signature is installed beside it with
`DELTAUI_APP_ID_SUFFIX=.perf scripts/perf.py run android --install --package dev.hibas.deltaui.gallery.perf`.

OnePlus 9 Pro (120 Hz, scale 4), inventory page, real swipes, median of 3 runs of 12 s:

| | scene ms | render ms | CPU load | hit / unaligned / rejected / live | cache MiB | PSS MB |
|---|---:|---:|---:|---|---:|---:|
| no cache | 0.32 | 4.38 | 84 % | | | 187 |
| `.cached()` rows | 0.43 | 3.44 | 74 % | 82 / 0 / 14 / 5 % | 17.7 | 204 |
| `.cached()` rows, scroll offsets not snapped to device pixels | 0.30 | 5.90 | 94 % | 0.5 / 86 / 13 / 0 % | 17.7 | 208 |

Both run at 120 fps without jank: the page is not frame-time bound on this phone, so the gain is
CPU and battery headroom (about 18 % of the frame's CPU time), not frames. Without snapping the
cache hardly ever applies and costs more than it saves.

## A/B runs of an experiment

Settings that only exist for experiments go along to the app: `DELTAUI_LIVE=0|1`,
`DELTAUI_CACHE=1` (the inventory page's rows become `.cached()` sections; the frame statistics
then count them by outcome) and `VELLO_NO_OP_CACHE=1` (the desktop and android targets forward them; Hyprland and the intent
extras start the app with their own environment, so a variable set in your shell is otherwise lost).
For example the cache of path operations in the Vello fork, off versus on, on the same build:
`VELLO_NO_OP_CACHE=1 scripts/perf.py run desktop --pages bench --repeat 3`. The web has no
environment: build two dists (`--dist DIR`) and compare them.

## Finding where time goes

The measurements say *that* something got slower; for *where*: `DELTAUI_FRAME_STATS=1` (phases per
second), `perf`/`cargo flamegraph` on the desktop binary, `?deltaui-timing` in the browser, and
`simpleperf` against the profile APK.
