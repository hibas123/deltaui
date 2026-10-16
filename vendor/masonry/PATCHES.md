# Patches to Masonry

This is Masonry from linebender/xilem at rev `271a27a` (Apache-2.0, see `LICENSE`), used through
`[patch]` in the workspace `Cargo.toml`. Everything marked `PATCH (deltaui)` is ours.

Why: Masonry's `TextArea` doesn't scroll to the caret, so long text in a `TextInput` was painted
outside of the input.

- `text_area.rs`: `caret_dirty` is set (and layout requested) whenever an event may have moved
  the caret; `caret_rect()` and `wraps_words()` are readable by the parent; `AllowRawMut`.
- `text_input.rs`: the text area gets its natural size (wrapped: the input's width and as much
  height as it needs; unwrapped: its natural width). The input shows a window onto it that
  follows the caret, always clips, scrolls with the mouse wheel when the text is taller, and
  has a real scroll bar (a `ScrollBar` child) that can be dragged, then.

To drop the patch: remove the `[patch]` entry and `vendor/masonry`, and bump the pinned rev once
upstream supports scrolling to the caret.

- `scroll_bar.rs`: the thumb takes its colors from the `ContentColor` and `BorderColor`
  properties (instead of fixed white), so themes can style all scroll bars.

## masonry_core (`vendor/masonry_core`)

A vendored copy of `masonry_core` (same rev), used through `[patch]` as well.

- `passes/mod.rs`, `passes/layout.rs`, `core/contexts.rs`: `Widget::short_type_name()` (a string
  split) was computed for every widget in every tree pass (`recurse_on_children`, the debug
  layout checks), only to be used in panic messages. It is computed when panicking now. This was
  over half of the time of a theme change (about 15 ms in release for the gallery) and speeds up
  every pass.

- `properties/text_size.rs`: a `TextSize` property (default 15 px). `Label` and `TextArea` read it
  in `measure`/`layout` unless a `FontSize` was set explicitly, so a theme can set the text size for
  all of them and change it at runtime.
- `app/render_root.rs`: `edit_widget_deferred` and `run_pending_passes`. `edit_widget` runs all
  rewrite passes (layout of the whole window, …) after every single edit; deltaui now applies a
  batch of queued edits and runs the passes once (`bridge::apply_ops`). A change touching fifty
  widgets did fifty layouts before.
- `app/render_root.rs`: `replace_theme_properties` (see above) and `update_property_stacks`: add and
  remove any number of property stacks with one walk over the tree and one pass (Masonry does both
  per single stack).
