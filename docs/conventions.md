# API conventions

How a widget's API is shaped, so that one can be guessed from its neighbours.
`crates/deltaui/tests/conventions.rs` checks the parts that can be checked mechanically.

1. **A constructor returns a builder view of its own type** (`slider(..) -> SliderView`), never
   a finished `Element`, even when it has no options yet, so options can be added without a
   breaking change.
2. **Variants are options**, not suffixed functions: `icon(i).size(24.0)`,
   `tag_input(t).suggestions(f)`, `markdown(src).selectable(&group)`.
3. **Modifiers keep the type** (`style`, `flex`, `disabled`, `tooltip`, …), so the order of
   method calls doesn't matter.
4. **Text is `impl IntoText`**: a string, a translation (`t("key")`) or a closure. Rich text
   spans are data and take `impl Into<String>`.
5. **Values an input edits are `impl Into<Binding<T>>`**: a `Signal<T>`, a lens
   (`signal.lens(get, set)`) or a getter and setter (`Binding::new`).
6. **Values a widget only reads are `impl IntoReactive<T>`**: a plain value, a signal or memo,
   or a closure. Lists of options and other structured data take a closure or a collection.
7. **Callbacks are `impl FnMut(..) + 'static`**, named `on_<event>`. Every input has
   `on_change(value)`, called after the user changed the bound value (not for changes made
   from code).
8. **State a widget keeps for the app** (which tab is open, the selection of a table) is a
   `Signal<T>` the app passes in.
