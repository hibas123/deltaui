# deltaui_macros

Procedural macros for [deltaui](https://crates.io/crates/deltaui). Use them through `deltaui`, which
re-exports them; this crate is not meant to be used on its own.

## `#[derive(Store)]`

Turns a struct into a store with one signal per field, so updates stay fine-grained. Mark nested
structs and lists with `#[store(nested)]`.

```rust
use deltaui::prelude::*;

#[derive(Store, Clone)]
struct Todo { title: String, done: bool }

#[derive(Store, Clone)]
struct State {
    filter: String,
    #[store(nested)]
    todos: Vec<Todo>,
}

let state = store(State { filter: "all".into(), todos: vec![] });
state.todos.push(Todo { title: "Write docs".into(), done: false });
```

## `ui!`

Writes view trees declaratively. It is sugar over the builder functions, so every widget and
component works in it and both styles can be mixed.

```rust
use deltaui::prelude::*;

fn counter() -> impl View {
    let count = signal(0);
    ui! {
        column {
            style { padding: 24.0, gap: 16.0 },
            text("Count: {count}").font_size(32.0),      // interpolated and reactive
            button("+", on_click: move || count.update(|c| *c += 1)),
            if count.get() >= 10 { text("That's a big number!") },
        }
    }
}
```

- `head(args) { children }`: positional arguments go to the function, `name: value` calls
  `.name(value)`, the children are passed as the last argument.
- `style { … }` is a typed, reactive style; `"{expr}"` in a string is interpolated and follows the
  signals it reads.
- `if`, `for x in items, key = … { … }` and `match` replace `show`, `for_each` and `dynamic`.

The full syntax is described in the [deltaui book](https://git.hibas.dev/hibas123/deltaui/src/branch/main/docs/book/src/ui-macro.md).

Licensed under either of MIT or Apache-2.0, at your option.
