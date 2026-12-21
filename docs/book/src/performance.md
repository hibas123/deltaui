# Performance

An unchanged window costs no CPU: frames are drawn only when something changed, and every node
keeps its drawn scene until a signal it reads fires. Layout runs only for subtrees whose size
inputs changed. Big scroll areas (lists, tables, long pages) are drawn from cached tiles while
they scroll (`DELTAUI_SCROLL_LAYER=0` turns this off; the web page takes `?layers=off`).

## Build profiles

Vello and Parley are far too slow without optimizations. Put this in your app's `Cargo.toml`:

```toml
# Dev builds: dependencies optimized, your own crate stays debuggable.
[profile.dev.package."*"]
opt-level = 2
debug = false

# Release builds (an Android APK is one): whole-program optimization.
[profile.release]
lto = "fat"
codegen-units = 1
# Keep panic = "unwind" (the default): the Android glue catches panics instead of aborting.
```

For the browser use a size-optimized profile (`crates/gallery` builds with
`trunk build --release --cargo-profile web`, see the workspace `Cargo.toml`) and WebAssembly
SIMD (`-C target-feature=+simd128`). Leaving out `web-webgl` saves about 1.6 MB, leaving out
`web-gpu` about 2 MB; `scripts/wasm-size.py` shows where the rest goes.

## Live frame timings

Start any native app with `DELTAUI_PERF_OVERLAY=1` to show a read-only panel in the top left
of each window. It works without a Cargo feature. Unset the variable or set it to `0` to turn
it off. In the browser, add `?perf-overlay` (or `&perf-overlay`) to the URL.

```sh
DELTAUI_PERF_OVERLAY=1 cargo run -p gallery

# Android gallery, debug or profile build. Restart so the activity reads the extra.
adb shell am start -S -n dev.hibas.deltaui.gallery/.MainActivity --es env_DELTAUI_PERF_OVERLAY 1
```

Android release builds ignore these intent extras by default. Keep the environment override
restricted to development builds.

- **FPS** counts frames the app submits per second. The compositor may display fewer.
  **CPU** or **GPU** identifies the renderer. **Peak** is the longest gap between submissions
  in the sample.
- **Scene** and **Render** are average milliseconds per frame. Scene includes preparation,
  layout and painting. Render measures the host call, including uploads, surface waits and
  submission. GPU work can continue after that call returns.
- Each bar shows one of the last 64 gaps, newest on the right. The guides mark 8.33 ms
  (120 Hz) and 16.67 ms (60 Hz). Orange bars exceed the 33.33 ms chart range.

The first two submissions establish the rate. The panel then refreshes about every 250 ms
on the next normal redraw. It stays still when the app is idle and starts a fresh sample
after a gap of at least one second. The panel itself costs a little to draw, so leave it off
when collecting benchmark numbers.

## Looking at it

- `DELTAUI_FRAME_STATS=1` logs frame counts, scene and render times, gaps and work
  percentiles once per second while drawing. It works independently of the overlay.
- `deltaui::frames_painted()` counts drawn frames; sampled at a fixed rate it gives the frame rate.
- The debug overlay and the inspector ([Devtools](devtools.md)) show which nodes are drawn anew
  and how often effects run.
- `scripts/perf.py run headless|desktop|web|android` measures and compares over time;
  `perf.py run parity` compares the gallery with the same pages in HTML. See
  `docs/performance.md` in the repository.

## Habits

- Do the expensive part of a drag once per frame: keep the latest position in the pointer
  handler and apply it in `on_anim_frame`. Mice send hundreds of moves per second.
- A style with state variants (`hovered { … }`) lives in a shared property stack. A style that
  changes on every update (a color while dragging) is cheaper without variants.
- Long lists: `virtual_list` mounts only the visible rows.
