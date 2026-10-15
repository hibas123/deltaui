# Patches to Masonry

This is Masonry from linebender/xilem at rev `271a27a` (Apache-2.0, see `LICENSE`), used through
`[patch]` in the workspace `Cargo.toml`. Everything marked `PATCH (nativegui)` is ours.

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
