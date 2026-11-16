# The `ui!` macro

`ui!` writes a view tree declaratively. It is sugar over the builder functions, so every widget
and every component works in it, and both styles mix.

```rust,no_run
# use deltaui::prelude::*;
fn counter(initial: i32) -> impl View {
    let count = signal(initial);
    let is_big = memo(move || count.get().abs() >= 10);

    ui! {
        column(align: Align::Center) {
            // A reactive style: the border turns red once the count is big.
            style {
                padding: 24.0,
                gap: 16.0,
                radius: 12.0,
                border: (2.0, if is_big.get() { rgb(239, 68, 68) } else { rgb(63, 63, 70) }),
            },
            text("Count: {count}").font_size(32.0).bold(),
            row {
                style { gap: 8.0 },
                button("−", on_click: move || count.update(|c| *c -= 1)),
                button("+", on_click: move || count.update(|c| *c += 1)),
                button("Reset", on_click: move || count.set(initial),
                    disabled: move || count.get() == initial),
            },
            if is_big.get() { text("That's a big number!") },
        }
    }
}
# fn main() {}
```

- `head(args) { children }`: positional arguments go to the function, `name: value` calls
  `.name(value)`, and the children (comma separated) are passed as the last argument.
- `style { padding: 8.0, hovered { .. }, when(cond) { .. } }` is a typed, reactive style; the
  state blocks are `hovered`, `focused`, `pressed` and `disabled`.
- `"{expr}"` in a string is interpolated and follows the signals it reads.
- `if` / `else if` / `else`, `for x in items, key = x.id { .. }` and `match` stand for `show`,
  `for_each` and `dynamic`. `{ expr }` and `..views` embed views built in Rust.
- A component takes `Children` to hold the views written inside it:

```rust,no_run
# use deltaui::prelude::*;
fn panel(title: &'static str, content: Children) -> impl View {
    ui! {
        column {
            style { gap: 8.0, padding: 12.0 },
            text(title).bold(),
            ..content,
        }
    }
}

fn settings() -> impl View {
    ui! {
        panel("Network") {
            text("Proxy"),
            text("Timeouts"),
        }
    }
}
# fn main() {}
```

<details>
<summary>Without the macro</summary>

```rust,no_run
# use deltaui::prelude::*;
fn panel(title: &'static str, content: Children) -> impl View {
    let children = Children::new().view(text(title).bold()).seq(content);
    column(children).style(|s| s.gap(8.0).padding(12.0))
}

fn settings() -> impl View {
    let mut content = Children::new();
    content.push(text("Proxy"));
    content.push(text("Timeouts"));
    panel("Network", content)
}
# fn main() {}
```

</details>

rustfmt doesn't format inside `ui! { .. }`, so keep blocks small and split them into
components.
