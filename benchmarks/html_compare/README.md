# DeltaUI versus native HTML

This suite compares standalone DeltaUI WebAssembly pages with plain HTML, CSS and JavaScript
in the same Chromium session. The pages use the same content, row sizes, update sequence and
scroll trajectory. They omit the Gallery sidebar and the browser-side page has no framework.

| Scenario | Content | Workload |
| --- | --- | --- |
| `inventory` | 250 cards with icon, metadata, stock bar and status badge | Scroll from the top |
| `inventory-large` | 2,500 of the same cards | Scroll deep in the list, starting near row 1,501 |
| `messages` | 1,000 conversation rows with initials, title, preview and timestamp | Scroll from the top |
| `forms` | 40 account sections, each with a text input, email input, dropdown, slider and checkbox | Scroll through 200 editable controls |
| `live-tiles` | 96 tiles with a label, value and threshold color | Update 24 tiles per tick at 30 Hz |

The scroll driver moves at 900 CSS px/s over an 1,800 px path and reverses direction at the ends.
DeltaUI uses its virtual list for inventory and messages. The form mounts all 200 controls in
both variants. The benchmark scrolls past them with no field focused, leaving typing and popup
latency for separate tests. HTML uses a native scroll container whose rows are all in the DOM,
with `content-visibility: auto` so Chrome can skip offscreen rendering. On the dashboard,
DeltaUI updates individual tile signals. JavaScript mutates the corresponding text and class
in the DOM. Fonts and rasterization can differ.

## Run

From the repository root, with Chromium, Trunk, the `wasm32-unknown-unknown` Rust target and
Python's `websockets` installed:

```sh
python3 benchmarks/html_compare/run.py --build --save perf/results/html-compare-desktop.json

# Run just the large form
python3 benchmarks/html_compare/run.py --scenario forms --save perf/results/html-compare-forms.json

# Same desktop browser, phone-size viewport and higher pixel density
python3 benchmarks/html_compare/run.py --width 390 --height 720 --dpr 3 \
    --save perf/results/html-compare-dpr3.json

# On the phone: open Chrome in the foreground, connect adb, keep the same device orientation
python3 benchmarks/html_compare/run.py --android --refresh 120 \
    --save perf/results/html-compare-android.json
```

The runner serves both implementations on an ephemeral localhost port. On Android it uses
`websockets` 11 or later to open a temporary Chrome tab and removes its ADB forwarding after
the run. `--android` uses the real
Chrome viewport and device pixel ratio. The full grid requires a viewport at least 360×636 CSS
pixels. Use individual `--scenario` options when only the scroll cases fit. Use `--gpu webgl` or
`--gpu off` to measure a different DeltaUI renderer and save the result separately. GPU runs
require DeltaUI to confirm GPU initialization in the console.

## Reading the numbers

- The runner warms up each page, alternates which implementation goes first and saves individual
  runs and medians. Keep browser, viewport, DPR, device and refresh target fixed.
- **rAF gaps and late callbacks** reveal missed browser scheduling intervals. A callback is marked
  late above 1.5 times the target interval (`--refresh`). At 120 Hz the target is 8.33 ms. Check
  `idle_raf_p50_ms` in the output to establish the browser's actual cadence before interpreting
  late callbacks. rAF is a browser callback, not a count of presented frames.
- **Main-thread occupancy** is Chromium DevTools' `TaskDuration` divided by elapsed time. It
  shows work headroom when both implementations hit the same rAF cadence. It omits GPU,
  compositor and other thread time. DeltaUI's separate paint rate counts calls to its
  renderer that completed. Chromium does not expose a matching DOM paint rate here.
- The driver registers its next workload callback after allowing the host to schedule a paint.
  Registering it immediately from the previous callback coalesced two scroll offsets into
  one DeltaUI paint, even while the driver itself ran at 60 Hz. Treat results from that
  earlier driver as a different workload.
- This is programmatic scrolling with the same offsets, so it measures the workload at matched
  speeds. Drag latency, native compositor input scrolling, and Android APK presentation need
  separate measurements. A phone-sized Linux viewport is a raster-load check, not a phone result.

## Scroll-tile experiment

`forms-virtual` mounts the original editable sections in the virtual list. `forms-tiles` uses
the same virtual list and replaces the controls with read-only raster snapshots. The runner
builds the dedicated experiment feature only when one of these scenarios is selected. Use a
separate dist and a fixed viewport, theme and DPR throughout a run.

```sh
python3 benchmarks/html_compare/run.py --build --dist target/html-compare-tiles-dist \
    --scenario forms-virtual --scenario forms-tiles --width 390 --height 720 --dpr 3 \
    --seconds 4 --warmup 1 --save perf/results/html-compare-tiles-cold.json
python3 benchmarks/html_compare/run.py --dist target/html-compare-tiles-dist \
    --scenario forms-virtual --scenario forms-tiles --width 390 --height 720 --dpr 3 \
    --seconds 4 --warmup 4 --save perf/results/html-compare-tiles-warm.json
```

The tile cache retains up to 48 MiB of RGBA pixels in recently used entries. The currently
mounted tiles and WebGPU textures may use additional memory. A miss rasterizes one account
section on the main thread and uploads its image on demand. The JSON includes hit and miss
counts and retained pixel bytes. The experiment measures rendering savings against miss cost.
It models static, opaque sections with fixed configuration.

## Interactive scroll sections

`forms-retained-live` and `forms-retained` both mount the same 40 editable sections. The
second opts into `cached_scroll_section`. Each is also compared against the HTML form.
The JSON records section cache hits, misses and retained RGBA bytes for `forms-retained`.
The cache warms visible sections during idle time, so hit rates depend on the scroll path,
warmup duration and device pixel alignment.
Pass `--prime-sections` to pause along the scroll path and warm the sections before timing.

```sh
python3 benchmarks/html_compare/run.py --build --dist target/html-compare-retained-dist \
    --scenario forms-retained-live --scenario forms-retained --width 390 --height 720 --dpr 3 \
    --seconds 4 --warmup 4 --prime-sections --save target/html-compare-retained-linux.json
python3 benchmarks/html_compare/run.py --dist target/html-compare-retained-dist \
    --scenario forms-retained-live --scenario forms-retained --android --refresh 120 \
    --seconds 4 --warmup 4 --prime-sections --save target/html-compare-retained-android.json
```

## Direct WebGPU rectangle pass

Build the Gallery with `html-bench-tiles`, as above. `quads.py` runs the same editable form page
with `quad=off` (Vello) and `quad=on` (experimental). Both cache the header and warm a short scroll
route that fits in the cache at DPR 4. The pass accepts pixel-aligned opaque rectangles and
already uploaded opaque images with rectangular clips. A cold section or another draw operation
sends the whole frame through Vello. The runner checks that fallback on a jump outside the warm
route, records PNG hashes and counts directly rendered frames. `render_ms_per_frame` measures
the CPU time inside presentation. `main_ms_per_frame` also includes Chrome and the scroll driver.

```sh
python3 benchmarks/html_compare/quads.py --dist target/html-compare-retained-dist \
    --android --swipes 4 --save target/html-compare-quads-oneplus.json
```

`--subpixel` compares `quad=on` and `quad=subpixel` at a half-device-pixel offset, then
measures both regular and slow swipes on Android. The experimental mode linearly filters
resident snapshots at the actual scroll offset. A fallback frame uses the original live scene.
In both modes, `window.__quadFallbacks()` reports cumulative counts for the first rejection
in each presented fallback frame. `quad=subpixel` also attributes rejected drawing commands
to a scrollbar or to a cache-enabled section that was drawn live. `missing_snapshot` means
the section had no image of the required size when painted. Early rejections can hide other
unsupported operations later in the same frame.

```sh
python3 benchmarks/html_compare/quads.py --dist target/html-compare-subpixel-dist \
    --android --subpixel --swipes 4 --screenshots target/subpixel-shots \
    --save target/html-compare-subpixel-oneplus.json
```

`--layers` leaves a translucent scrollbar visible in both runs and compares `quad=subpixel`
with `quad=layers`. The latter draws the cached content first, then asks Vello to composite
the scrollbar over the same RGBA target. The overlay must be above the cached content in
paint order. The regular whole-frame renderer handles later draws and live content outside
the overlay, including a section whose snapshot is missing.

```sh
python3 benchmarks/html_compare/quads.py --dist target/html-compare-layers-dist \
    --android --layers --swipes 3 --save target/html-compare-layers-oneplus.json
```

`--mixed` compares `quad=layers` with `quad=mixed` on a variant of the same form page
with two sections forced to paint live. The mixed pass draws resident images and
source-over Vello sections in the original paint order. Consecutive live sections share
a pass. Unsupported drawing, more than four live passes, or a frame without a resident
image uses the regular renderer. The cold jump can still use the cached header in mixed
mode while Vello paints the newly visible sections.

```sh
python3 benchmarks/html_compare/quads.py --dist target/html-compare-mixed-dist \
    --android --mixed --swipes 3 --save target/html-compare-mixed-oneplus.json
```

In two OnePlus runs at DPR 4, with the mode order reversed for the second run, mixed
rendering used the layer path on all 265 warm scripted frames. Mean CPU time inside
presentation fell from 8.48 to 5.39 ms per frame. For slow touch gestures it fell from
5.14 to 3.65 ms per frame, while the 99th-percentile animation callback interval stayed
around 16.7 ms. The offscreen GPU test checks exact pixel equality for overlapping
live and resident content. Gallery screenshots matched at an integral pixel offset.
At fractional offsets, sampling the cached images changes edge pixels inside the
cached cards.

The separate BuddyBox fixture used the actual item cards with 250 synthetic entries.
Across two OnePlus runs in opposite mode order, the mixed path rendered all 453 warm
swipe frames. The original layer mode sent all 304 warm swipe frames through Vello.
For slow swipes, mean CPU time inside presentation fell from 25.74 to 13.91 ms per
frame and the 99th-percentile animation callback interval fell from 41.7 to
33.3–33.4 ms. Fast-swipe p99 varied between 16.8 and 33.3 ms in mixed mode,
compared with 41.8 ms in both runs of the original mode.

### Touch frame profiling

Add `--profile` to an Android run with `--swipes` to collect per-frame timings.
This opts into `profile=on` on benchmark builds. Each touch sample covers the CPU
work of DeltaUI's frame callback from update through presentation, plus the browser's
animation callback intervals. Scene construction includes the cache validity checks.
Presentation includes quad planning, Vello scene replay and encoding, and GPU command
submission. These are CPU timings in milliseconds. The Vello pass count records
calls to its renderer.

`cpu_within_budget_pct` is the share of presented frames whose measured CPU work
took at most 8.33 ms. `raf_single_interval_pct` counts callback gaps shorter than
12.5 ms, the midpoint between one and two refresh intervals at 120 Hz. This accounts
for timestamp rounding and reports callback cadence on a 120 Hz display.

```sh
python3 benchmarks/html_compare/quads.py --dist target/html-frame-profile-dist \
    --android --mixed --profile --swipes 3 --repeat 2 --seconds 2.2 \
    --save target/html-frame-profile-oneplus.json
```

Match the consuming application's WASM build flags when comparing apps. The
Gallery workspace uses `opt-level = 3` for the renderer packages and
`-C target-feature=+simd128` on the WASM target. A consuming workspace supplies
its own package profile overrides and can add the target flag alongside its
existing Rust flags. The BuddyBox fixture was built with its original flags,
then with the Gallery package profile overrides, and finally with the overrides
and SIMD together. Each build uses the same fixture, gesture schedule and
`wasm-opt -Oz`.

#### OnePlus results

The table gives the mean of two runs in opposite renderer order. The viewport was
360 × 700 CSS pixels at DPR 4. All `quad=layers` frames in the slow BuddyBox swipes
fell back to one Vello render. All `quad=mixed` frames used the mixed path.

| BuddyBox build | CPU ms/frame, layers | CPU ms/frame, mixed | Vello replay ms, layers / mixed | 120 Hz callback gaps, layers / mixed |
|---|---:|---:|---:|---:|
| Original | 25.58 | 17.04 | 23.40 / 14.40 | 0% / 7–9% |
| Renderer package overrides | 8.82 | 6.38 | 6.37 / 3.57 | 68–71% / 87–89% |
| Renderer overrides and SIMD | 5.96 | 6.18 | 3.46 / 2.87 | 93–96% / 86–87% |

With the original flags, Vello replay accounted for about 85% of mixed frame time,
and the cache check averaged 0.15 ms. With both build options, the mixed path
usually called Vello twice and sometimes three times. It saved replay time but
spent more on command encoding and submission. At 120 Hz, 90–96% of the single
Vello path's measured CPU frames fit within 8.33 ms, compared with about 87% of
mixed frames. Both paths continued to show p99 callback intervals near 16.8 ms.
The gzipped fixture WASM went from 2.51 MB to 2.33 MB.

On the Gallery with both options, slow swipes averaged 5.19 ms in `quad=layers`
and 4.73 ms in `quad=mixed`. About 99% and 96–98% of their respective callback
gaps fit into a single 120 Hz interval. The mixed path spent 0.31 ms per frame on
cache checks and 1.80 ms on Vello replay. These callback measurements cover
browser scheduling and complement the DeltaUI CPU timings.

### Cached sections in one Vello render

`--single` compares `quad=layers`, `quad=mixed` and `quad=single` on the same form
page with two live sections. In `quad=single`, DeltaUI records valid fractional
snapshots as images in the original scene. The usual Vello renderer processes
the whole scene, including live content and the scrollbar. The original drawing
commands are used for cache misses and invalid snapshots. In this mode, the
`direct` counter reports frames containing at least one fractional snapshot.

```sh
python3 benchmarks/html_compare/quads.py --dist target/html-single-dist \
    --android --single --profile --swipes 2 --repeat 2 --seconds 2.2 \
    --save target/html-single-oneplus.json
```

These results cover warm, slow swipes in the SIMD BuddyBox fixture on the OnePlus.
The benchmark reversed the renderer order for the second run.

| Mode | Mean CPU ms/frame | Vello renders/frame | 120 Hz callback gaps | p99 callback interval |
|---|---:|---:|---:|---:|
| `layers` (whole scene fallback) | 5.73 | 1 | 94% | 16.7 ms |
| `mixed` | 6.14 | 2.12 | 86–89% | 16.8–16.9 ms |
| `single` | 4.26 | 1 | 97–99% | 16.6–16.7 ms |

All 447 measured slow-swipe frames in `single` reused fractional snapshots.
On the OnePlus, Gallery slow swipes took 6.23, 4.52 and 2.91 ms of CPU time per
frame in the three modes, respectively. All 465 `single` frames reused fractional
snapshots within one Vello render. The p99 callback interval dropped from
16.7–16.8 ms to 8.5–8.6 ms and 99.6–100% of callback gaps fit a single 120 Hz
interval.

On Linux, Gallery presentation took 1.76, 0.79 and 0.70 ms of CPU time per frame
for the same modes, respectively. Screenshots from `mixed` and `single` matched
pixel for pixel at all four tested device-pixel phases.
On the OnePlus the integer phase matched exactly. At the three fractional phases,
at most 0.49% of screenshot pixels differed, by at most two levels per 8-bit RGB
channel.
