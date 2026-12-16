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

## Looking at it

- `DELTAUI_FRAME_STATS=1` prints once per second how many redraws, wheel events and pointer
  moves were handled and how long they took. Lag with few redraws means slow event handlers; lag
  with many redraws means building or drawing the scene is slow.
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
