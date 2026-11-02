# deltaui change requests from the FGraph port

For whoever implements these in deltaui (tested against **deltaui 0.0.13**,
`git.hibas.dev/hibas123/deltaui`). Every item says what we need, why, what we do today and how
to tell it's done.

Panics we hit are written up in [`DELTAUI_BUGS.md`](DELTAUI_BUGS.md).

This list only holds what is **still missing**. Everything asked for so far has been delivered and
removed from here: in 0.0.12 viewport control, in-place node update, edge labels, node styling,
measured sizes, fan-in ports, `spawn_in`, `Harness::double_click_at`; in 0.0.13 the tree layout
(`arrange_with`, now `Graph::relayout`), `auto_fit`, labels that stay between the nodes,
`schema_form` (replaced our `schema_form.rs`), `ScrollView::max_height` (dialogs),
`tag_input_with`, `tree_async`, `monospace_font` (hex dump) and the exported `Styled` type.

Priorities: **P2** clear improvement; **P3** nice to have. (Nothing blocks us.)

---

## D. Fonts and rendering

### D3 (P3) Glyph coverage

`◀ ▶ ▸ ▾ ← →` (U+25C0, 25B6, 25B8, 25BE, 2190, 2192) rendered as boxes in the bundled font in
0.0.12 (`› …` worked). Not re-checked in 0.0.13. Bundle a font that has the common arrows and
triangles, or document the supported set. We use plain words and `›` instead.

**Done when:** a `text("▸ ▾ ← →")` renders glyphs, not boxes, in the headless harness and a window.

---

## What we will delete once it lands

- D3 → the word buttons and `›` separators in `src/viewer.rs` / `src/treeview.rs`.
