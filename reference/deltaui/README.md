# deltaui

A GUI library for Rust with **SolidJS-style fine-grained reactivity**, built on
[Masonry](https://github.com/linebender/xilem/tree/main/masonry) (Linebender's widget toolkit:
Vello rendering, Parley text, AccessKit).

- **Components run once.** No virtual DOM, no diffing: when a signal changes, exactly the
  widgets that read it are updated.
- **Async built in.** Resources, actions, suspense, timers, all cancelled automatically when the
  component that started them goes away.
- **Typed styles, no CSS.** Themes with dark and light mode that restyle every widget, switchable
  at runtime.
- **One codebase for Linux (Wayland), Windows, the web and Android.**
- **Testable.** A headless harness (`testing` feature) clicks, types and renders PNGs without a
  window or a GPU.

```toml
[dependencies]
deltaui = "0.0.1"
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
        )),
    ))
    .style(|s| s.padding(24.0).gap(12.0))
}

fn main() {
    App::new("Counter").size(400.0, 300.0).run(counter).unwrap();
}
```

The repository has a gallery that shows every widget, screenshots, and the documentation of the
design: <https://git.hibas.dev/hibas123/deltaui>.

## Forks

deltaui needs changes to Masonry, winit, AccessKit and imaging that are not upstream yet. They are
published as `deltaui_masonry`, `deltaui_winit`, and so on (the libraries keep their original
names, so the code says `masonry::…`). If your own project uses `winit` or `accesskit_winit`
directly next to deltaui, use the `deltaui_` versions of them, or you get two copies.

## Status

Version 0.0.x: the API changes without notice.

Licensed under either of MIT or Apache-2.0, at your option.
