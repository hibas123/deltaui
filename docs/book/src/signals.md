# Components and signals

A component is a plain function that returns `impl View`. It runs **once**. The parts of the
view that change are closures that read signals; deltaui runs such a closure again when a signal
it read changes, and writes the result into the one widget that showed it.

```rust,no_run
# use deltaui::prelude::*;
fn greeting(name: Signal<String>) -> impl View {
    text(move || format!("Hello, {}!", name.get()))   // runs again when `name` changes
}
# fn main() {}
```

| Primitive | |
|---|---|
| `signal(v)` | A reactive value. `Copy`, so it moves into as many closures as needed. |
| `memo(f)` | A cached derived value; notifies its readers only when the result changes. |
| `effect(f)` | A side effect that runs again when what it read changes. |
| `batch(f)` | Several writes, then one update. |
| `untrack(f)` | Reads without subscribing. |
| `on_cleanup(f)` | Runs when the component that registered it is removed. |
| `provide_context` / `use_context` / `expect_context` | Values handed down the component tree. |
| `StoredValue::new(v)` | A non-reactive value with a `Copy` handle. |

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let price = signal(12.5);
let quantity = signal(2);
let total = memo(move || price.get() * quantity.get() as f64);
effect(move || println!("total: {}", total.get()));
batch(move || {
    price.set(10.0);
    quantity.set(3);   // the effect runs once, with both changes
});
# }
```

## Sharing app state

Signals are `Copy`. Other handles (an API client, settings, an `Rc` of anything) don't need a
`.clone()` per closure either: put app-wide handles in the context at the top of the app and
fetch them where they are used. That works in event handlers and tasks too, not only in the
component body.

```rust,no_run
# use deltaui::prelude::*;
# use std::rc::Rc;
#[derive(Clone)]
struct Api {
    base: Rc<str>,
}

impl Api {
    async fn sync(&self) {}
}

fn app() -> impl View {
    provide_context(Api { base: "https://example.org".into() });
    settings_page()
}

fn settings_page() -> impl View {
    button("Sync").on_click(|| {
        let api = expect_context::<Api>();
        spawn_local(async move { api.sync().await });
    })
}
# fn main() {}
```

A non-`Copy` value that several closures of one component need goes into a `StoredValue`,
which is `Copy`:

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let names = StoredValue::new(vec![String::from("Ada"), String::from("Grace")]);
let first = button("First").on_click(move || names.with_value(|n| println!("{}", n[0])));
let count = text(move || names.with_value(|n| n.len().to_string()));
# }
```

## Stores

`#[derive(Store)]` turns a struct into one signal per field. Nested stores and lists of stores
keep updates fine-grained: toggling one to-do updates one row.

```rust,no_run
# use deltaui::prelude::*;
#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Open,
}

#[derive(Store, Clone)]
struct Todo {
    title: String,
    done: bool,
}

#[derive(Store, Clone)]
struct State {
    filter: Filter,
    #[store(nested)]
    todos: Vec<Todo>,
}

fn todos() -> impl View {
    let state = store(State { filter: Filter::All, todos: vec![] });
    state.todos.push(Todo { title: "Write docs".into(), done: false });
    column(for_each(
        move || state.todos.items(),
        |t| *t,
        |todo: TodoStore| checkbox(todo.done, move || todo.title.get()),
    ))
}
# fn main() {}
```

## Saving state

`persisted` is a signal that starts with the value it had when the app last ran; `persist` does
the same for an existing signal. Values are saved shortly after they change and when the app goes
to the background or exits.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let name = persisted("name", String::from("Ada"));
let tab = signal(0_usize);
persist("tab", tab);
# }
```

Your own types implement `Persist` (`encode` to text and `decode` back). The values are stored
in a file named after the app in the platform's state directory, in the app's storage on
Android and in `localStorage` on the web.
