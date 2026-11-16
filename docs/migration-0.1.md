# Migrating to 0.1

0.1.0 makes the API predictable in one breaking release (phase 2 of the audit roadmap). This
page lists every change an app may need, in the order of the roadmap, each with what to search
for and what to write instead.

`scripts/migrate-0.1.py PATH...` (in the deltaui repository) makes the mechanical changes below:
the style states, the variant functions, `on_toggle`, `Styled`, and the paths that moved to
`deltaui::low_level`. It prints a hint with file and line for what it can't decide (`notify` used
as a `bool`, functions declared `-> Element`, `&str` parameters of `on_change`). Run it on a clean
working tree and look at the diff; `--dry-run` only lists the files.

## Modifiers keep the widget's type (API-03)

`.style(..)`, `.flex(..)`, `.flex_equal(..)`, `.keep_focus()`, `.disabled(..)`,
`.align_self(..)`, `.accessible_name(..)`, `.tooltip(..)`, `.tooltip_view(..)` and
`.context_menu(..)` no longer wrap the library's widgets in another type.

- Return types: `Styled<TextView>` becomes `TextView`; `Flexed<ButtonView>` becomes
  `ButtonView`, and so on. `Styled<V>` is still accepted (a deprecated alias of `Modified<V>`),
  but only views that don't have the modifiers themselves (a component returning `impl View`,
  `show`, `for_each`) produce it.
- Calls that failed to compile because a modifier came first now work:
  `slider(v, 0.0..=1.0).style(..).step(0.1)`. Nothing to change.
- Custom views implemented `View::base_style` / `View::build_unstyled`: these are gone. Apply
  the look in `build` (`element.style(..)` works on an `Element`).

## Fewer `.into_any()` (API-01, optional)

Nothing has to change, but most `.into_any()` calls can go:

- Two branches of different types: `Either::Left(a)` / `Either::Right(b)`.
- `Vec<AnyView>` built with `push(x.into_any())`: `Children::new()` and `push(x)`;
  `iter.map(..).collect::<Children>()`.
- "Nothing" (`empty().into_any()`): `None` in an `Option<V>`, or `x.then(|| view)`.
- Closures passed to `code_block`, `cell`, `content`, `fallback`, `dynamic`, `show` and the
  other widgets are generic: a single type needs no `.into_any()`.
- A function returning one widget can return `impl View` (or the widget type) instead of
  `AnyView`.
- Inside `ui!`, the arms of `if` and `match` are erased already.

## Inputs take a `Binding<T>` (API-05)

Passing a `Signal<T>` works as before. Code that kept a second signal in step with a struct or
a parsed value can drop it:

```rust,no_run
# use deltaui::prelude::*;
# #[derive(Clone)]
# struct Item { name: String }
# fn main() {
# let item = signal(Item { name: String::new() });
// Before: a signal per field, and an effect that copies back.
let name = signal(item.get_untracked().name);
effect(move || { let n = name.get(); item.update(|i| i.name = n) });
let before = text_input(name);

// After
let after = text_input(item.lens(|i| i.name.clone(), |i, n| i.name = n));
# }
```

A custom component that forwarded a `Signal<T>` to an input can take
`impl Into<Binding<T>>` too.

## One callback convention (API-04)

- `text_input(..).on_change(|t: &str| ..)` and the same on `text_area`: the closure gets a
  `String` now. Usually nothing to change; a closure with an explicit `&str` parameter takes
  `String` (or `t: String` and `&t`).
- `checkbox(..).on_toggle(f)` is `on_change(f)` (the old name still works, deprecated).
- All callbacks are `FnMut`: closures that compiled still compile; they may now keep state of
  their own (`let mut count = 0; move || { count += 1; .. }`).
- New: `on_change` on `switch`, `slider`, `range_slider` (with `(low, high)`), `radio_group`,
  `segmented`, `dropdown`, `combobox`, `search_field`, `number_input`, `calendar`,
  `date_picker` and `color_picker`, so an effect that watched the signal to react to user edits
  can go.

## Every widget returns a builder (API-02)

`container`, `center`, `modal`, `badge`, `progress`, `divider`, `spacer`, `window`,
`suspense`, `reorderable_list` and the other constructors that returned an `Element` return a type of their own (`ContainerView`,
`ModalView`, …). Where an `Element` is needed (a function declared `-> Element`, reading
`.id()`), call `.build()`; better, declare the function `-> impl View`.

## Variants are options (API-02)

The old functions still work and warn with the replacement:

| Before | After |
|---|---|
| `icon_sized(i, 24.0)` | `icon(i).size(24.0)` |
| `icon_dynamic(f)` | `icon(f)` |
| `svg_dynamic(f)` | `svg(f)` |
| `tag_input_with(tags, f)` | `tag_input(tags).suggestions(f)` |
| `dropdown_dynamic(v, f)` | `dropdown(v, f)` |
| `select(i, labels)` | `dropdown(i, DropdownOption::indexed(labels))` |
| `selectable_markdown(&g, src)` | `markdown(src).selectable(&g)` |
| `selectable_rich_text(&g, spans)` | `rich_text(spans).selectable(&g)` |


`markdown(&text)` still works; a streaming text can be `markdown(move || answer.get())` instead
of a `dynamic` around it. `confirm`, `alert`, `prompt`, `avatar` and `link` take a translation
(`t("key")`) or a closure as well as a string.

## The tree moved to `deltaui::low_level`

`with_tree`, `Tree`, `Custom`, `Handlers`, `Spec`, `TextStyle`, `shape`, `Fonts`, `pointer`,
`key`, `wheel`, `commit_text`, `preedit` and the rest of the plumbing are no longer at the crate
root. Import them from `deltaui::low_level`:

```rust
use deltaui::low_level::{Custom, with_tree};
```

What apps reached into the tree for has a modifier now:

| 0.0 | 0.1 |
|---|---|
| `with_tree(\|t\| t.set_clip(el.id(), true))` | `view.clip()` |
| `with_tree(\|t\| t.rect_of(id))` | `r.rect()` with `view.node_ref(&r)`, or `rect_of(id)` (an `Option`) |
| `text(s).clip()` | unchanged (now the general `clip()`) |
| `harness` + `with_tree(\|t\| t.rect_of(id))` | `harness.rect_of(id)` |

## Style states

| 0.0 | 0.1 |
|---|---|
| `s.hovered(\|s\| ..)` | `s.when_hovered(\|s\| ..)` |
| `s.focused(..)`, `s.pressed(..)`, `s.disabled(..)` | `s.when_focused(..)`, `s.when_pressed(..)`, `s.when_disabled(..)` |
| `.disabled(\|\| true)` | `.disabled(true)` |

Inside `ui!` style blocks nothing changes: `style: { hovered { background: .. } }`.

## Errors

`deltaui::Error` is an enum. `notify(n)` returns `Result<(), Error>`: `if notify(n) { .. }` becomes
`if notify(n).is_ok() { .. }`. `net::send` fails with `Error::Network(String)`: where the `String`
was used, write `e.to_string()`.

## Fonts

`App::font(include_bytes!(..))` and the other font functions are unchanged for static bytes; they
also take a `Vec<u8>` now, so `Box::leak` around a font read from a file can go. Pass clones of
one `FontData` when the same font is marked and registered. For `Theme::font_family` from a
setting, write `Some(deltaui::family_name(&name))`. `registered_fonts()` gives `FontData`; use
`.bytes()` for the slice.

## `wrap` alignment

Items of different heights in a `wrap` now start at the top of their line. Add
`.center_items()` where a row of mixed controls should stay centered.

## Tests: the harness has its own clock

`Harness::animate` and `pump_until` move a clock of their own instead of sleeping, so tests
run in a fraction of the time. Timers, `sleep`, `tween` and `deltaui_reactive::Instant` follow
that clock. Code that measures time with `std::time::Instant` doesn't: an animation that loops
until `start.elapsed()` reaches its length never ends in a test. Use
`deltaui::reactive::Instant::now()` there; it is the real time outside tests.

## `dropdown` options from an iterator

`dropdown(value, options)` takes an array, a `Vec` or a closure. An iterator
(`xs.iter().map(..)`) needs `.collect::<Vec<_>>()`; the codemod adds it.
