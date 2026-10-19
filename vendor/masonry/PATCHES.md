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
- `properties/text_size.rs`, `widgets/label.rs`, `widgets/text_area.rs`: a `TextSize` property
  (default 15 px). `Label` and `TextArea` read it in `measure` and `layout` unless a `FontSize`
  was set explicitly, so a theme can set the text size for all of them and change it at runtime.
- `widgets/checkbox.rs`: an `indeterminate` flag (`with_indeterminate`, `set_indeterminate`): the
  checkbox draws a filled box instead of the checkmark and reports `Toggled::Mixed` to
  accessibility. It only changes what is shown; clicking still asks to toggle `checked`.

- `widgets/portal.rs`: scrolling by dragging a finger (touch pointers only): a touch that moves
  past a slop becomes a scroll drag, takes the pointer from the pressed child (which then doesn't
  click) and flings on release (friction, stops below a minimum speed). Needs
  `EventCtx::capture_pointer_override` from `masonry_core`.

- `widgets/text_area.rs`: selecting text by touch. A long press (500 ms without moving) or a double
  tap selects the word; the area reports the ends of the selection in window coordinates with
  `TextAction::TouchSelection` (and `None` to hide) so the host can show handles and a toolbar.
  A finger moving over the text no longer selects it (it scrolls the parent). `WidgetMut` methods
  for the host: `touch_begin_handle_drag`, `touch_drag_handle`, `touch_select_all`, `touch_copy`,
  `touch_cut`, `touch_paste`, `touch_dismiss`. A tap into an editable area shows the caret handle
  (`TouchSelection::menu` is false until it is tapped: `touch_toggle_menu`); a long press or double
  tap over empty space or whitespace only places the caret. `TextAction::FocusChanged` tells the host when the area gains
  or loses focus (deltaui switches the on-screen keyboard between single and multi-line with it).
  `TextArea::with_selectable` lets a read-only area take focus so its text can be selected and copied. `TextAction::ImeContext` reports the text before the caret (up to 256 characters) when the area
  gains focus and whenever it changes (for the on-screen keyboard's predictions). Cut and copy
  shortcuts also work on Android.

- `widgets/progress_bar.rs`: the minimum width is the label's, not the 400px preferred width, so a
  progress bar in a narrow container shrinks instead of widening it.
- `widgets/portal.rs`: `Portal::with_pull_to_refresh` / `Portal::set_refreshing`: pulling the content
  down with a finger at the top rubber-bands it, shows a spinner and calls the refresh callback
  past 72px; the content rests while the refresh runs.
- `widgets/button.rs`: `Button::with_label`: the name for screen readers of a button that shows only an
  icon (its text children otherwise name it).

## masonry_core (`vendor/masonry_core`)

A vendored copy of `masonry_core` (same rev), used through `[patch]` as well. All patches are about
speed; the numbers are for the gallery (about 1,500 widgets, release build).

- `passes/mod.rs`, `passes/layout.rs`, `core/contexts.rs`: `Widget::short_type_name()` (a string
  split) was computed for every widget in every tree pass (`recurse_on_children`, the debug
  layout checks), only to be used in panic messages. It is computed when panicking now. This was
  over half of the time of a theme change (15 ms) and speeds up every pass.
- `app/render_root.rs`: `edit_widget_deferred` and `run_pending_passes`. `edit_widget` runs all
  rewrite passes (layout of the whole window, …) after every single edit; deltaui applies a batch
  of queued edits and runs the passes once (`bridge::apply_ops`). A change touching fifty widgets
  did fifty layouts before (a mouse move in the theme editor: 1.85 → 0.47 ms).
- `app/render_root.rs`: `replace_theme_properties`: the default properties and all style stacks
  of a theme change with one walk over the tree (34 walks before).
- `app/render_root.rs`: `update_property_stacks`: adds and removes any number of property stacks
  with one walk and one pass (Masonry does both per single stack). Stacks created together, for
  example while building the first frame, are added together (startup 12.9 → 7.6 ms). Removing
  stacks is not batched: a removal that runs before the edit that moves the last widgets off the
  stack breaks Masonry's measurement cache (see `theme::release_stack`).
- `core/contexts.rs`: `EventCtx::capture_pointer_override`: takes the pointer capture during a `Move`
  and from a descendant that captured it on `Down` (upstream only allows capturing on `Down`).
- `core/contexts.rs`: `set_clipboard_hook`: a callback for the text a widget cuts or copies, in addition
  to the `ClipboardStore` signal, for hosts whose windowing layer has no clipboard (Android).
- `core/widget.rs` + `passes/event.rs`: `Widget::preserves_focus`: pressing such a widget (or one of
  its descendants) doesn't clear the focus. Upstream clears the focus on every press outside of the
  focused widget, which would close the keyboard and the selection when a toolbar acting on a text
  field is pressed.
- `core/contexts.rs` + `passes/accessibility.rs`: `set_labelled_by(widget, label)`: a label widget names any
  other widget for screen readers (AccessKit `labelled_by`), without that widget type knowing
  about it. Used by `field()` to name the focusable control inside it.
- `core/contexts.rs`: `set_long_press_hook` / `long_press_feedback`: the host gets told when a text
  area recognises a long press (haptic feedback on Android).
- `properties/box_shadow.rs`: `set_blurred_shapes_supported(false)` makes box shadows draw 16 stacked
  rounded rectangles following the Gaussian edge profile instead of a blurred rounded rectangle, for
  renderers that lack the primitive (Vello Hybrid).
- `widgets/slider.rs`: the slider marks the pointer events of its drag as handled, so a scrolling container
  around it doesn't pan (and take the pointer capture) when the finger drifts up or down.

