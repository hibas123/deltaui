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

## Parity with HTML (`perf.py run parity`)

The goal is that DeltaUI uses no more of the user's resources than the same page in HTML. The
`parity` target measures that in one fixed environment, Linux with Hyprland:

```sh
scripts/perf.py run parity --build                      # HTML, DeltaUI (Wasm) and the native gallery; 4K, DPR 2
scripts/perf.py run parity --scenario forms --repeat 3
scripts/perf.py run parity --subject native --cache     # one subject; DeltaUI's rows as `.cached()` sections
```

Three subjects show the same pages (`benchmarks/html_compare`, `crates/gallery/src/compare_pages.rs`)
with the same scroll path: `html` (DOM), `deltaui` (Wasm in the same Chromium) and `native` (the
gallery, `DELTAUI_COMPARE=<scenario>`, built with `--features html-bench`). The output's scale is the
DPR, so all three draw 1920×1080 logical pixels on 3840×2160 device pixels.

- **A virtual output.** The run creates a headless Hyprland output (3840×2160, name
  `perf-bench`) far to the left of your monitors, so the pointer cannot reach it, with its own
  workspace. Chromium runs fullscreen on it with a fresh profile and the class `perf-bench`; a
  window rule keeps every window of that class on the virtual workspace, and a guard ends the run
  if one ever shows up elsewhere. Your monitors are never touched; the output and the rule are
  removed on exit (`hyprctl output remove perf-bench` if a run was killed hard).
- **What is measured.** Everything runs in one systemd scope, so the numbers cover the whole
  browser: CPU time from the cgroup (browser, GPU, renderer and helper processes, also exited
  ones), GPU time from the per-process DRM statistics (`drm-engine-gfx`/`compute`, which GPU did
  the work is recorded by its PCI address), memory, and the card's power. Each number is for the
  window in which the page scrolls, per second and per frame, plus an idle window on the same page.
  `ratio/…` is DeltaUI divided by HTML: that is the number to bring to 1.
- **The 120 Hz limit.** Hyprland 0.57's headless output presents at 60 Hz whatever mode it has
  (a 30 Hz mode is honoured, 120 and 240 Hz are not). The cost per frame is real; the cost per
  second at 120 Hz is twice the one measured, and "does it keep 120 Hz" follows from the cost per
  frame against the 8.3 ms budget. Chromium without a display (`--headless`) has no vsync
  pacing at all and ran at about 26 frames/s at 4K, so it cannot be used for this.
- **Noise.** Power is the whole card (the compositor and idle draw included) and is recorded but
  never gates. Compare the GPU time, which belongs to the process. The same rules apply as above:
  a quiet machine, `--repeat 3`, a baseline per machine.

Results of 2026-12-15 (RX 7900 XTX, 4K at DPR 2, presented at 60 Hz; CPU and GPU time per second
of scrolling, DeltaUI divided by HTML):

| Page | Wasm CPU | Wasm GPU | native CPU | native GPU | native memory |
| --- | ---: | ---: | ---: | ---: | ---: |
| inventory | 3.5× | 1.8× | 1.1× | 1.5× | 0.11× |
| messages | 2.3× | 1.9× | 0.8× | 1.6× | 0.08× |
| forms | 3.2× | 2.0× | 1.1× | 1.7× | 0.08× |
| live tiles | 1.6× | 1.8× | 0.8× | 2.8× | 0.04× |

The native CPU time is on par with the DOM; the GPU time is not (Chromium composites finished
layers while DeltaUI redraws the visible content every frame), and the Wasm build spends most of
its extra time on the renderer's main thread (`cpu-by-thread/…`). `.cached()` rows made the cheap
pages worse (+24 to +33 % native CPU on inventory and messages: every frame still records the
section and compares it) and helped only the form page in Wasm (−22 % CPU).

### Scroll tiles

On by default (`DELTAUI_SCROLL_LAYER=0` turns it off, `layers=off` in the address of the Wasm page;
`scripts/perf.py run parity` without `--layer` is the baseline; design in `scroll_layer.rs`). A host
whose renderer can't make tiles (the CPU renderer, a web page without a GPU) turns them off for
good, and a GPU that is still starting or was lost shows the area live until it is back. The tiles
of all areas hold at most 128 MB of texture (64 MB on Android): a tile of a viewport is made
only after tiles around the viewports (the farthest first) made room, one outside it is not
made at all, and the free textures kept for reuse are held to 6 and 24 MB. The scroll tiles cut the content of a big scroll area into tiles of half a
viewport, renders each once into a GPU texture and draws the tiles that cover the viewport as
images at the scroll offset, without walking or replaying the content. One tile is rendered per
frame (the viewport's first, then those the scroll heads to), so a scroll never stalls on a
rebuild. Any write below the area drops its tiles, and an area that keeps changing waits longer
before it is tiled again (6 frames, doubling each time young tiles are dropped, up to 60, halving
when a build starts). A virtual list keeps a viewport of rows on each side for it; building or
dropping rows is no change, and writes inside a row that was built in the last 4 frames (effects
of a fresh row) delay the tiling without dropping tiles. Tile textures of equal size are pooled
(a texture allocation costs a hitch on Adreno), and the frame after a build is drawn live if the
last one was. Tests compare tiles with the live
content pixel by pixel (`scroll_layer::tests`, needs a GPU adapter and skips without one).

Native, 4K at DPR 2, per second of scrolling, all in one session (the HTML side drifted by up to
40 % between sessions, so only numbers of one run are compared):

| Page | HTML CPU / GPU | native CPU / GPU | with tiles CPU / GPU | tiles memory |
| --- | ---: | ---: | ---: | ---: |
| inventory | 83.6 / 8.5 | 78.0 / 17.1 | 28.9 / 17.6 | 26 MB |
| messages | 141.7 / 8.8 | 89.6 / 20.3 | 30.7 / 17.4 | 26 MB |
| forms | 97.5 / 9.5 | 87.7 / 19.8 | 24.9 / 17.9 | 33 MB |
| live tiles (no scroll area) | 94.3 / 2.9 | 67.1 / 15.6 | 69.0 / 14.8 | 25 MB |

The CPU time of a scrolling page falls to a third of the old one and to 0.2–0.35 of the DOM's. The
GPU time did not move: the swap chain frame still costs a clear, the Vello fills of the window
background and the tiles, and the copy from the intermediate target. Drawing into the swap chain
directly (`Rgba8Unorm`, no intermediate target and no copy; `DELTAUI_NO_DIRECT=1` turns it off)
takes 17.5 to 14.1 ms/s on inventory and 33 MB of memory. An empty scene costs 5 ms/s of that,
so the rest is Vello filling the viewport with images; skipping the clear, or telling Vello that
a tile is opaque, changed nothing. What is left on the GPU is a dedicated pass for the tiles.

A write that changes paint only (hover, press, a colour in motion) drops just the tiles it overlaps
(`scroll_layer_region`: the node's box, grown by 60 px for a shadow); anything that touches layout
(structure, text, a changed taffy style) still drops all tiles of the areas around it, as does a
node that is transformed or draws outside its box. A frame that lacks some tiles is drawn from the
others, and the children are painted only inside the bands of the missing ones (`Layered::Partial`).
An area with a lot of content (two viewports or more) inside another one (a list in an app page)
gets the tiles; the outer area is drawn live while the list is on screen (and for 30 frames after),
since scrolling the list would drop the outer tiles under its box every frame. A small scroll box
in a page does not stop the page from being tiled; the scroll offset of one is a change of the
outer tiles under its box.
`crates/gallery/tests/scroll_tiles.rs` compares every gallery page, at three window sizes and
scales and four scroll offsets, drawn from tiles and live, pixel by pixel (needs a GPU adapter;
offsets are whole device pixels: at half pixels a live frame puts text on the pixel above or
below the tile's).

Default-on check, native 4K, one session each (CPU ms/s off → on): inventory 66.7 → 18.3, messages
80.0 → 21.7, forms 71.6 → 16.6, live tiles 50–53 → 52–57 (no scroll area to tile: noise); memory
unchanged (25–35 MB). On the phone: CPU load 76.9 → 66.9 %, render 3.66 → 3.08 ms, 70 % of the
frames drawn from tiles, 19 % mixed, 11 % live. A touch starts a press animation on a row (about ten
paint writes), which drops the tile under it; a paint change therefore only holds back the tiles
it overlaps for 6 frames (`Area::busy`) and no longer the whole area, which had left every swipe
start live (31 % live frames before).
Wasm in Chromium, inventory, one session (renderer CPU ms/s / GPU process ms/s): HTML 53 / 33,
DeltaUI 172 / 65 without tiles, 76 / 66 with (3.2× → 1.4× of the DOM's renderer CPU); memory
739 → 381 MB (HTML 235).

On the phone (Adreno 660, `scripts/perf.py run android`, inventory page, swipes, one session, 2 runs):
CPU load 78.2 → 67.8 %, render 3.80 → 2.39 ms per frame, janky frames 0 % in both; the share of
frames drawn from tiles went from 41 % (whole-area invalidation, nested outer area) to 85 %.
(Single runs show 70–90 ms frame gaps and 1–3 % janky frames with tiles on *and* off; they are the
device, not the tiles.) `DELTAUI_SCROLL_LAYER_TRACE=<n>` adds a per-area line to the frame
statistics and prints what invalidates all tiles of an area.

A dedicated pass for the tiles was tried and dropped: Vello renders what is painted before the tiles,
one render pass draws the tile textures as rectangles (blended over), and a second Vello run
(`TargetInit::SrcOver`) draws what comes after. It was pixel-identical to the single scene, but the
GPU time on the desktop did not change (19.4 against 18.5 ms/s, one RX 7900 XTX at 4K) and on the
phone the extra passes and submissions cost CPU (render 2.5 → 3.7 ms, CPU load 67.8 → 75.8 %). The
image fill is not what the GPU spends its time on; the full-frame clear and write are, and one
submission per frame is cheaper than three.

Wasm in Chromium (WebGPU), inventory, one session: HTML 76.6 ms/s CPU and 9.3 GPU, DeltaUI 279.5 / 28.7
without tiles and 158.0 / 24.9 with `layers=on` (3.65× → 2.06× of the DOM's CPU). The idle cost of
both is the same (about 20 ms/s).

#### Where the Wasm build spends its time

Two switches of the parity run look inside the browser: `HC_TRACE=<prefix>` records a Chromium
trace of the measured seconds of every process (`scripts/trace-summary.py <prefix>.<subject>.<scenario>.json
--process GPU` lists the busiest events per thread; `HC_TRACE_CATEGORIES` changes the categories, for
example `toplevel,v8,v8.gc,disabled-by-default-v8.gc,devtools.timeline,blink,v8.wasm` for the renderer),
and `HC_WEBGPU_CALLS=1` counts every WebGPU call of the page. Tracing itself costs CPU: compare
traces with traces. Inventory, tiles on, 4K at DPR 2:

- The renderer's main thread is on par with the DOM (38 against 38 ms/s once the warm-up is over,
  `--warmup 15`). The rest of the renderer's excess, 13 to 16 ms/s with the default 2 s of warm-up,
  is V8 compiling the module with its top tier (`wasm.TopTierCompilation` on a thread pool worker:
  8 units per second of 1.7 ms) and falls to 6 ms/s after 15 s: a start-up cost, not a per-frame one.
- A frame is 1 render pass, 4 draws, 4 bind groups, 2 copies into textures, 1 buffer copy and
  1 mapped staging buffer: about 50 WebGPU calls, one submit (`WebGPU calls` per frame as counted
  by `HC_WEBGPU_CALLS`), and 143 KiB of texture writes per second. The GPU process still spends 0.5 ms per frame
  in the decoder (26 ms/s, of that `Queue::Submit` 10 ms/s, `vkQueueSubmit` 3 ms/s) on top of
  the compositor work both pages cause: 61 ms/s against 33 for the DOM, the same with and without
  tiles. This is the price of the WebGPU canvas path (decode, submit, a second small submit of
  the swap chain, a 4K surface for the compositor to take) more than of anything DeltaUI does per frame;
  fewer calls would not move it much.
  What was tried: the canvas format (the first one the surface lists instead of `Rgba8Unorm`; Chromium
  copies a canvas that is not in its preferred format once per frame, but on this machine the
  preferred one is `Rgba8Unorm`, so there was nothing to gain) and `desired_maximum_frame_latency`
  1, 2 and 3: the GPU process stayed at 55 to 60 ms/s in all of them (`HC_URL_EXTRA="&latency=1"`
  adds a parameter to the page's address). Searches for a known remedy found only the same advice
  (use the preferred canvas format, fewer calls per frame; Chromium has made `writeBuffer`/
  `writeTexture` and encoder calls cheaper in later versions). The one thing that helped is in the
  Vello fork: the staging belt (a mapped buffer every frame, `mapAsync`, the decoder polls for it)
  gave way to `Queue::write_buffer`/`write_texture` (`deltaui_vello_gpu` 0.4.2): the GPU process
  went from 58 to 53 ms/s (HTML 33), the GPU time stayed. A cache of the tiles' bind groups
  across frames (`createBindGroup` fell from about 4 to 0.13 calls per frame) changed nothing
  measurable (53 to 55 ms/s) and was not released. What remains is the fixed price of the
  WebGPU canvas path: about 50 calls, one submit and the compositor taking a 4K surface per frame.
  Tile builds write ~8 MB/s of textures (`writeTexture` 2.5 per frame) while scrolling.
- Memory (`HC_MEMORY=1`, per process from `smaps_rollup`): the Wasm page holds 365 to 380 MB
  against 245 MB for the DOM (cgroup). The renderer process has a PSS of ~138 MB (83 private)
  against 51 to 64, the GPU process ~84 against ~50; shared memory is 70 against 23.5 MB and
  file-mapped 44 against 5 MB (the module's code). The JS heap is only ~3 MB: the excess is the
  module's linear memory and native allocations, not JavaScript objects. The tracker could not
  see the module's own memory, so the split inside it (tiles' texture mirrors, glyph/strip arenas,
  the code itself) is still open.

Needs `chromium`, `trunk` (for `--build`), Hyprland and `python3-websockets`. Unit tests of the
parts that need no display: `cd scripts && python3 -m unittest discover -s . -p test_parity.py -t .`.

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
