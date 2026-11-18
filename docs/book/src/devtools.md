# Devtools

The feature `devtools` adds an inspector to the app: the widget tree and the reactive graph,
live, built with deltaui itself.

```toml
[dependencies]
deltaui = { version = "0.4", features = ["devtools"] }
```

Turn it on for development builds only, for example through a feature of your own app that
passes it on (`devtools = ["deltaui/devtools"]`), as the gallery does.

## Opening it

Press **Ctrl+Shift+I**, or call `deltaui::devtools::toggle()` (also `open()` and `close()`). On
the desktop the inspector is a window of its own. On the web and on Android, where there are no
OS windows, it is a panel docked at the bottom of the app's window; the app stays usable while it
is open.

The inspector refreshes twice a second. **Pause** keeps one moment still; **Refresh** takes a
new look while paused.

## Elements

The widget tree of every window, layers (menus, dialogs, popovers) included. A node shows its
kind (the widget's tag, its accessibility role, `text`, `row`, `column` or `box`), its name (the
accessible label, or the caption of a button), its size, and when selected:

- its box in the window and its state (hovered, pressed, focused, focusable, disabled, hidden,
  clips its content),
- its layout (flex and its direction, grid or block, absolute position, padding, border, margin,
  scroll offset),
- its style layers, with the properties each sets and those of its state variants.

The selected node is outlined in orange in the app. **Pick** selects the node you click next in
the app instead of clicking it: the node under the pointer is outlined in blue on the way.
Escape cancels.

## Reactive

Every owner, signal, memo and effect, nested by owner: where it was created (file and line),
what a memo or effect read in its last run, which memos and effects read it, how often it ran
and whether it waits to run again. The filter finds nodes by name, kind or file; the details of a
node link to what it reads, to what reads it and to its owner.

Values show for nodes that have a name. Name signals and memos with `named` (the value is shown
with `Debug`):

```rust,ignore
let count = signal(0).named("count");
let doubled = memo(move || count.get() * 2).named("doubled");
```

The fields of a `#[derive(Store)]` type are named `Type.field` by themselves, with their values
when the field's type is `Debug`. Without the feature, `named` costs nothing, so the names can
stay in release builds.

The inspector leaves itself out of both tabs.

## The data behind it

`deltaui::devtools::elements()` and `deltaui::reactive::inspect::snapshot()` return what the two
tabs show, as plain data, for tests or tools of your own. `devtools::select(Some(id))` outlines a
node from `elements()` in its window.
