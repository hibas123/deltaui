# Views, modifiers and control flow

A view is anything that builds a node of the tree: the widgets, your components (functions
returning `impl View`), and `Option<V>` (nothing for `None`). Every widget constructor returns a
builder of its own type (`slider(..)` returns `SliderView`) with the widget's options as
methods.

## Modifiers

`style`, `flex`, `disabled`, `tooltip`, `context_menu`, `clip`, `accessible_name` and the other
modifiers work on every view. On the library's widgets they keep the widget's type, so the
widget's own options still work after them, in any order:

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let volume = signal(0.5);
let busy = signal(false);
let s = slider(volume, 0.0..=1.0)
    .style(|s| s.width(200.0))
    .disabled(busy)          // a value, a signal or a closure
    .step(0.1)
    .tooltip("Volume");
# }
```

On other views (a component returning `impl View`) they return `Modified<V>`.

Values a widget only reads (whether it is disabled, a progress fraction, a page count) take a
plain value, a signal, a memo or a closure: `.disabled(true)`, `.disabled(busy)` and
`.disabled(move || !form_valid.get())` all work. Text takes a string, a translation (`t("key")`)
or a closure.

## Control flow

| View | |
|---|---|
| `show(cond, view).fallback(other)` | Shown while `cond` is true |
| `dynamic(source, render)` | Built again when `source` changes |
| `for_each(items, key, view)` | Keyed list: rows keep their state when the list is reordered |
| `switcher(index, (a, b, c))` | All children stay alive, one is visible |
| `suspense(fallback, content)` | The fallback until the resources inside have loaded |
| `virtual_list(len, item)` | Builds only the visible rows (100,000 and more) |

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let logged_in = signal(false);
let names = signal(vec![String::from("Ada"), String::from("Grace")]);
let page = column((
    show(move || logged_in.get(), || text("Welcome back")).fallback(|| button("Log in")),
    for_each(move || names.get(), |n| n.clone(), |n| text(n)),
));
# }
```

In a `row` or `column`, `show`, `dynamic` and `for_each` don't add a node of their own: what
they build becomes children of the row or column, so its `gap` applies between list items and a
hidden `show` takes no space.

## Views of different types

Branches that build different widgets don't need `.into_any()` in most cases. Two types are an
`Either`, and `Children` holds a list of any views:

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let busy = signal(true);
let status = dynamic(move || busy.get(), |busy| {
    if busy { Either::Left(spinner()) } else { Either::Right(text("Done")) }
});

let error: Option<String> = None;
let mut parts = Children::new();
parts.push(text("Report").bold());
parts.push(error.map(|e| banner(BannerKind::Error, e)));   // `None` builds nothing
let report = column(parts);
# }
```

`.into_any()` erases the type for the remaining cases (three or more types, a function that
returns one of several). `ui!`'s `if` and `match` erase the branches themselves.
