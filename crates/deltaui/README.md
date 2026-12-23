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
- **One codebase for Linux (Wayland), Windows, the web and Android.** Every host draws on the GPU
  (Vello's `vello_gpu` on wgpu; WebGPU or WebGL2 in the browser) with a CPU rasterizer as fallback.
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
| `web-gpu`, `web-webgl` | yes | Draw on the GPU in the browser (WebGPU; WebGL2 where it is missing), CPU rasterizer as last resort. Only on wasm. `web-webgl` costs about 1.6 MB. |
| `web-bold-font` | yes | Bundle Roboto Bold in the browser build so `.bold()` works there. |
| `image-jpeg`, `image-webp`, `image-gif` | yes | `ImageSource::decode` reads these formats on top of PNG. |
| `testing` | no | The headless test harness. |
| `debug-overlay`, `devtools` | no | F12 overlay with node boxes and redraw flashes; an inspector (Ctrl+Shift+I) with the widget tree and the reactive graph. |
| `chart`, `node-editor`, `schema-form` | no | Chart widgets, a node editor, forms generated from a JSON schema. |
| `net` | no | HTTP on the UI executor without tokio (`ehttp`: threads natively, `fetch` on the web). |
| `background` | no | A shared tokio runtime for `reqwest` and other reactor-bound code (native only). |
| `highlight` | no | Syntax highlighting (20 languages, tree-sitter), also used by `markdown` code blocks. A few MB. |
| `markdown-editor` | no | `markdown_editor`: Markdown with live preview, task boxes, `[[links]]`, `#tags` and suggestions. |
| `icons` | no | About 200 Lucide icons as SVG strings (`icons::TRASH_2`). |
| `qr`, `camera` | no | Read QR codes from an image; camera frames and `scan_code()` (Android, web, Linux, Windows, macOS). |
| `video` | no | `video()` and `video::Video` (play, pause, seek). |
| `android-jni`, `bridge`, `permission`, `screen-geometry` | no | Typed Java calls, events from Java or other threads as a signal, runtime permissions, camera cutouts and rounded corners. Compile to nothing off Android, except `bridge`, `permission` and `geometry`, which keep working on the desktop (fake values, everything granted). |

An app that shrinks its Android release build with R8 needs `android/proguard-rules.pro` from this
crate (the app template adds it). `default-features = false` leaves the browser GPU path out
(about 1 MB less to download).

## Platforms

Linux (Wayland, X11 through Xwayland), Android (arm64, x86_64), the web (wasm32) and Windows run;
macOS should work (winit) but is untested.

## More

The [repository](https://github.com/hibas123/deltaui) has the book (concepts, styling, layout,
async, platforms, testing, performance), `docs/theming.md` and the gallery.

Licensed under either of MIT or Apache-2.0, at your option.
