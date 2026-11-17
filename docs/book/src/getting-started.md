# Getting started

Add deltaui to your `Cargo.toml`:

```toml
[dependencies]
deltaui = "0.3"
```

Vello and Parley are far too slow without optimizations. Compile the dependencies optimized also
in debug builds (your own crate stays debuggable), and use whole-program optimization for
releases:

```toml
[profile.dev.package."*"]
opt-level = 2
debug = false

[profile.release]
lto = "fat"
codegen-units = 1
# Keep panic = "unwind" (the default): the Android glue catches panics instead of aborting.
```

## Starting from the template

`templates/app` in the repository is a [cargo-generate](https://cargo-generate.github.io)
template for an app that runs on the desktop, the web (Trunk) and Android (a Gradle project and a
build script), with these settings already made:

```sh
cargo install cargo-generate
cargo generate --git https://git.hibas.dev/hibas123/deltaui templates/app --name my-app
cd my-app
cargo run                    # desktop
trunk serve --open           # web
android/build.sh --install   # Android (its README lists what the SDK needs)
```

It asks for the app's name and its Android application id.

## A counter

```rust,no_run
use deltaui::prelude::*;

fn counter() -> impl View {
    let count = signal(0);
    ui! {
        column(align: Align::Center) {
            style { padding: 24.0, gap: 12.0 },
            text("Count: {count}").font_size(32.0).bold(),
            row {
                button("−", on_click: move || count.update(|c| *c -= 1)),
                button("+", on_click: move || count.update(|c| *c += 1)),
            },
            if count.get() >= 10 { text("That's a lot!") },
        }
    }
}

fn main() {
    App::new("Counter").size(400.0, 300.0).run(counter).unwrap();
}
```

<details>
<summary>Without the macro</summary>

```rust,no_run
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
    .align(Align::Center)
    .style(|s| s.padding(24.0).gap(12.0))
}

fn main() {
    App::new("Counter").size(400.0, 300.0).run(counter).unwrap();
}
```

</details>

`counter` runs once. `count` is a signal: the label reads it, so the label is updated when a
button changes it, and nothing else is.

## The gallery and the examples

The repository has a gallery that shows every widget, and small examples, one per topic:

```sh
cargo run -p gallery                                   # desktop
cd crates/gallery && trunk serve --open                # browser
cargo run -p deltaui --example todo                    # stores, keyed lists, text input
```

| Example | Shows |
| --- | --- |
| `counter` | signals, buttons, reactive text |
| `todo` | stores, keyed lists, text input, filtering |
| `async_fetch` | `resource`, `action`, `suspense`, loading and error states |
| `multi_window` | opening, closing and controlling windows |
| `styling` | styles, state variants, reactive styles, light and dark themes |
| `inputs` | slider, switch, radio group, dropdown, number input, text area, checkbox |
| `layout` | grid with spans, `zstack`, rows with spacers, split pane, scrolling |
| `lists` | `for_each` (keyed, reorderable) and a 1,000,000-row `virtual_list` |
| `overlays` | modal dialog and anchored popover menu |
| `gestures` | drag, pinch, double tap and long press on a canvas |
| `drag_and_drop` | typed drag and drop in the app, dragging a file out, dropping files in |
| `shortcuts` | keyboard shortcuts that belong to a component |
| `canvas` | custom drawing, `interval`, `tween` animation |
| `glass` | transparent window, background blur |
| `custom_widget` | a custom view on a node of the tree: size, drawing, clicks |
