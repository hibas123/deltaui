# deltaui

A GUI library for Rust with **SolidJS-style fine-grained reactivity**, built on its own node tree.
[Taffy](https://github.com/DioxusLabs/taffy) lays it out, [Parley](https://github.com/linebender/parley)
shapes and edits the text, and [Vello](https://github.com/linebender/vello) draws it. Every node
caches its scene, and a signal writes straight into the node that reads it.

- **Components run once.** There is no virtual DOM and no diffing. When a signal changes, exactly the
  widgets that read it are updated.
- **Async built in.** Resources, actions, suspense and timers are cancelled automatically when the
  component that started them goes away.
- **Typed styles, no CSS.** `.style(|s| s.padding(8.0).when_hovered(|s| …))`, plus themes with dark and light
  mode that restyle every widget and can be switched at runtime.
- **One codebase for Linux (Wayland), Windows, the web and Android.** The desktop and Android hosts
  draw on the GPU (Vello's `vello_gpu` on wgpu) with a CPU rasterizer as fallback. The web host draws into a
  canvas with WebGPU, WebGL2 or the CPU rasterizer.
- **Testable.** With the `testing` feature, a headless harness clicks, types and renders PNGs, without
  a window or a GPU.

## Quick start

```toml
[dependencies]
deltaui = "0.6"
```

```rust
use deltaui::prelude::*;

fn counter() -> impl View {
    let count = signal(0);
    column((
        text(move || format!("Count: {}", count.get())).font_size(32.0).bold(),
        row((
            button("−").on_click(move || count.update(|c| *c -= 1)),
            button("+").on_click(move || count.update(|c| *c += 1)),
        ))
        .style(|s| s.gap(8.0)),
    ))
    .style(|s| s.padding(24.0).gap(16.0))
}

fn main() {
    App::new("Counter").size(400.0, 300.0).run(counter).unwrap();
}
```

`counter` runs once. Only the text node that reads `count` is updated when a button is clicked.

The same view can be written declaratively with the `ui!` macro:

```rust
ui! {
    column {
        style { padding: 24.0, gap: 16.0 },
        text("Count: {count}").font_size(32.0).bold(),
        row {
            button("−", on_click: move || count.update(|c| *c -= 1)),
            button("+", on_click: move || count.update(|c| *c += 1)),
        },
    }
}
```

## What is in the box

- **Reactivity:** `signal`, `memo`, `effect`, `batch`, context, and stores (`#[derive(Store)]`), re-exported
  from [`deltaui_reactive`](https://crates.io/crates/deltaui_reactive).
- **Widgets:** text, buttons, inputs (text field, text area, number input, slider, switch, checkbox, radio
  group, select), lists (keyed, and virtual for 100,000+ rows), grid, split pane, scroll views, tabs,
  dialogs, popovers, drawers, markdown, rich text, SVG and images.
- **Platform integration:** multiple windows, clipboard, file pickers, drag and drop, notifications,
  IME and soft keyboard, screen readers through AccessKit, system share and "open with" on Android.
- **Examples:** `cargo run -p deltaui --example counter` (and `todo`, `async_fetch`, `multi_window`,
  `styling`, `inputs`, `layout`, `lists`, `overlays`, `gestures`, `drag_and_drop`, `shortcuts`, `canvas`,
  `glass`, `custom_widget`) in the repository.

## Features

| Feature | Default | |
|---|---|---|
| `web-gpu` | yes | Draw on the GPU in the browser (WebGPU, with WebGL2 as fallback), CPU rasterizer as last resort. Only has an effect on wasm. |
| `web-webgl` | yes | WebGL2 where WebGPU is missing (needs `web-gpu`). |
| `web-bold-font` | yes | Bundle Roboto Bold in the browser build so `.bold()` works there. |
| `image-jpeg`, `image-webp`, `image-gif` | yes | `ImageSource::decode` reads these formats on top of PNG. |
| `android-jni` | no | `android::calls`: typed Java calls from Rust. |
| `bridge` | no | `bridge`: events from Java or other threads as a signal (implies `android-jni`). |
| `permission` | no | `permission`: check and request runtime permissions (implies `android-jni`). |
| `net` | no | `net`: HTTP on the UI executor without tokio (`ehttp`: threads natively, `fetch` on the web), streaming responses. |
| `background` | no | `background`: a shared tokio runtime for `reqwest` and other reactor-bound code (native only). |
| `highlight` | no | `highlight`: syntax highlighting for code (20 languages, tree-sitter); `markdown` code blocks use it. A few MB. |
| `icons` | no | `icons`: about 200 Lucide icons as SVG strings (`icons::TRASH_2`). |
| `qr` | no | `qr`: read QR codes from an image (pure Rust). |
| `camera` | no | `camera`: camera frames and `scan_code()`, a QR scanner modal (implies `qr`, `permission`). Android, web, Linux (v4l2), Windows (Media Foundation), macOS (AVFoundation). |
| `screen-geometry` | no | `geometry`: camera cutouts, rounded corners and the layout helpers (implies `android-jni`). |

Everything behind these features compiles to nothing on other platforms except `bridge`, `geometry` and `permission`, which keep working on the desktop (fake values, everything granted). An app that shrinks its release build with R8 needs deltaui's rules, `android/proguard-rules.pro` in this crate (the app template adds them; see the book's Platforms chapter).
| `chart` | no | Chart widgets. |
| `node-editor` | no | Node editor widget. |
| `schema-form` | no | Forms generated from a JSON schema. |
| `testing` | no | The headless test harness. |

Use `default-features = false` to leave the browser GPU path out (about 1 MB less to download).

## Platforms

| Platform | Status |
|---|---|
| Linux (Wayland) | supported |
| Windows | supported |
| Web (wasm32) | supported |
| Android | runs on real devices (arm64, GameActivity) |
| macOS | should work (winit), untested |

## More

The [repository](https://git.hibas.dev/hibas123/deltaui) has the full guide (concepts, styling and
themes, layout, async, platform notes) in its README, plus `docs/theming.md`.

Licensed under either of MIT or Apache-2.0, at your option.
