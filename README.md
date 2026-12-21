# deltaui

A GUI library for Rust with **SolidJS-style fine-grained reactivity**, on its own node tree:
[Taffy](https://github.com/DioxusLabs/taffy) lays it out, [Parley](https://github.com/linebender/parley)
shapes and edits the text, [Vello](https://github.com/linebender/vello) draws it. Every node
caches its scene, and a signal writes straight into the node that reads it.

- **Components run once.** No virtual DOM, no diffing: when a signal changes, exactly the
  widgets that read it are updated.
- **Async built in.** Resources, actions, suspense, timers – all cancelled automatically
  when the component that started them goes away.
- **Typed styles, no CSS.** `.style(|s| s.padding(8.0).when_hovered(|s| …))`, themes with dark and
  light mode (and the neon Cybercore theme) that restyle every widget, switchable at runtime.
- **One codebase for Linux (Wayland), Android, the web and Windows** (see [Platforms](#platforms)).
  Every host draws on the GPU (Vello's sparse-strips renderer on wgpu; WebGPU or WebGL2 in the
  browser) and falls back to a CPU rasterizer.
- **Cheap to run.** Long lists and scroll areas are drawn from cached tiles, and a window that
  doesn't change costs no CPU ([performance](docs/performance.md)).
- **Testable.** A headless harness clicks, types and renders PNGs, without a window or a GPU.

| | | |
|---|---|---|
| ![Counter](docs/screenshots/counter.png) | ![Inputs](docs/screenshots/inputs.png) | ![To-dos](docs/screenshots/todos.png) |
| ![Dialog](docs/screenshots/dialog.png) | ![Layout](docs/screenshots/layout.png) | ![Light theme](docs/screenshots/light.png) |

## Quick start

```toml
[dependencies]
deltaui = "0.6"
```

A [cargo-generate](https://cargo-generate.github.io) template for desktop, web and Android: `templates/app`.

```rust
use deltaui::prelude::*;

fn counter() -> impl View {
    let count = signal(0);
    column((
        text(move || format!("Count: {}", count.get())).font_size(32.0).bold(),
        row((
            button("−").on_click(move || count.update(|c| *c -= 1)),
            button("+").on_click(move || count.update(|c| *c += 1)),
        )),
        show(move || count.get() >= 10, || text("That's a lot!")),
    ))
    .style(|s| s.padding(24.0).gap(12.0))
}

fn main() {
    App::new("Counter").size(400.0, 300.0).run(counter).unwrap();
}
```

The same view can be written declaratively with the [`ui!` macro](docs/book/src/ui-macro.md).

Run the gallery, which shows every feature. Dependencies are compiled with
optimizations even in dev builds (see the workspace `Cargo.toml`); without that, Vello and
Parley make debug builds very slow.

```sh
cargo run -p gallery                      # desktop (DELTAUI_FRAME_STATS=1 prints where each second went)
DELTAUI_PERF_OVERLAY=1 cargo run -p gallery  # live FPS, frame gaps and timings
cd crates/gallery && trunk serve --open   # browser
cd crates/gallery && trunk build --release --cargo-profile web   # size-optimized web build
```

The [performance overlay](docs/book/src/performance.md#live-frame-timings) works in any
DeltaUI app, including release builds. On the web, add `?perf-overlay` to the URL.

### Examples

Small, single-file programs, one per topic (`cargo run -p deltaui --example <name>`).
They are written with the `ui!` macro; the Quick start shows the same with builder functions.

| Example | Shows |
| --- | --- |
| `counter` | signals, buttons, reactive text |
| `todo` | stores, keyed lists, text input, filtering |
| `async_fetch` | `resource`, `action`, `suspense`, loading and error states |
| `multi_window` | opening, closing and controlling windows |
| `styling` | styles, hover/pressed variants, reactive styles, light/dark themes |
| `inputs` | slider, switch, radio group, select, number input, text area, checkbox |
| `layout` | grid with spans, `zstack`, rows with spacers, split pane, scrolling |
| `lists` | `for_each` (keyed, reorderable) and a 1,000,000-row `virtual_list` |
| `overlays` | modal dialog and anchored popover menu |
| `gestures` | drag, pinch (Ctrl+wheel), double tap and long press on a canvas |
| `drag_and_drop` | typed in-app drag and drop, dragging a file out, dropping files in |
| `shortcuts` | component-scoped keyboard shortcuts |
| `canvas` | custom drawing, `interval`, `tween` animation |
| `glass` | transparent window, background blur switch, opacity via the theme's alpha |
| `custom_widget` | a custom view built on a node of the tree: size, drawing, clicks |

## Documentation

- **[The book](docs/book/src/SUMMARY.md)** (`mdbook serve docs/book`): signals, views, the `ui!`
  macro, inputs, async, styling, layout, widgets, windows, platforms, testing, devtools, performance.
- [API reference](https://docs.rs/deltaui) and the gallery (`cargo run -p gallery`), which shows every widget.
- [`docs/theming.md`](docs/theming.md) themes and styles · [`docs/conventions.md`](docs/conventions.md) API conventions ·
  [`docs/performance.md`](docs/performance.md) measuring, and the comparison with HTML ·
  [`docs/forks.md`](docs/forks.md) the Vello fork and releases · [`docs/ci.md`](docs/ci.md) CI and the same checks locally.
- [`CHANGELOG.md`](CHANGELOG.md).

## Platforms

| | Linux (Wayland) | Android | Web | Windows | Linux (X11) | macOS |
|---|---|---|---|---|---|---|
| Status | ✅ main target | ✅ main target (arm64, x86_64) | ✅ main target | ◐ smoke-tested under Wine in CI | ✅ via Xwayland | untested |
| Renderer | GPU, CPU fallback | GPU (Vulkan) | WebGPU, WebGL2, CPU | GPU, CPU fallback | GPU, CPU fallback | – |
| Tests in CI | headless suite, clippy | clippy | clippy, headless Chromium smoke | clippy, Wine smoke | – | – |
| Soft keyboard / IME | ◐ | ✅ own `InputConnection` | ◐ hidden field | ◐ | ◐ | – |
| Screen reader | AT-SPI | TalkBack | ARIA mirror | ◐ | AT-SPI | ◐ |
| Several windows | ◐ | – | – | ◐ | ◐ | ◐ |

✅ used and checked, ◐ implemented, little checked. Clipboard, notifications, file drop and
drag-out, system theme and share intents differ per platform: the API docs say which, and
unsupported calls return `Error::Unsupported`. Setup per platform: the book's
[Platforms](docs/book/src/platforms.md) chapter.

### Wayland portal dialogs

An XDG portal backend can attach a dialog to a toplevel exported by another application.
For the main window, capture `use_window()` while building the view and call
`dialog.set_transient_parent(&parent_window, true)` in `deltaui::on_first_frame`.
The method also works later on a live native window. It synchronously checks the
`wayland:<handle>` import on winit's connection. A closed or unknown parent returns
`ParentWindowError::ParentUnavailable`, a missing xdg-foreign v2 protocol returns
`ProtocolUnavailable`, and `x11:` identifiers return `Unsupported` for the caller's X11 path.
With `modal = true` the dialog requests activation. The compositor controls focus and modality.

See the [portal dialog example](crates/deltaui/examples/portal_parent.rs). Run
`python3 scripts/wayland-parent-check.py` to check the relationship and both close orders
under virtual KWin with a GTK exporter.

## Known gaps

- Screen readers: no test with a real one (Orca, TalkBack, NVDA); text runs carry no per-character positions.
- Virtual lists have no list semantics for screen readers and no key-based identity or scroll anchor for prepending ([review](docs/review-2026-12-scroll-and-platforms.md)).
- Android: no predictive back, no touch-specific styling preset. Drag out of the app is missing on Windows and macOS.
- The web canvas cannot be transparent; blur on Windows and in the browser is not visually checked.
- The desktop GPU window is only tested by hand; automated tests use the headless harness.

## Workspace

| Crate | |
|---|---|
| `crates/reactive` | `deltaui_reactive`: signals, stores, executor. No GUI dependency. |
| `crates/macros` | `#[derive(Store)]` |
| `crates/deltaui` | Node tree, layout, text, views, styles, themes, hosts, test harness |
| `crates/gallery` | Showcase app (desktop, web, Android) |
| `crates/theme_studio` | `theme-studio`: a theme editor and an MCP server for making themes with an assistant (not published) |

`scripts/screenshots.sh` regenerates the screenshots above. Licensed under MIT or Apache-2.0.
