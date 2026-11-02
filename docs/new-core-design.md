# Replacing Masonry: design notes (done: see CHANGELOG)

Status: exploration on branch `spike/taffy-layout`. Nothing here is decided until the vertical
slice (below) has run on the gallery's Benchmark page and on the phone.

## Decisions so far

- **Layout: Taffy** (flex, grid, block; CSS semantics). Spike results: `crates/taffy_spike`.
- **Widget shape: smaller, aligned with Taffy** (see below). Porting the 25 custom widgets is small
  either way; an adapter that fakes Masonry's `measure(LenReq, ..)` contract on top of Taffy would
  only keep the thing we are leaving.
- **Signals write straight into nodes.** No op queue, no `bridge::apply_ops`.
- **Per-node scene caching stays** (and paint culling, which was a big win on the phone).
- **Text: Parley's editor**, with the Masonry patches ported (caret scrolling, touch selection and
  handles, `ImeContext`, `FocusChanged`, `with_selectable`, clipboard and long-press hooks).
- **Accessibility: AccessKit, rough edges accepted at first.**
- Host stays as is for now: `masonry_winit`'s event loop logic moves into a deltaui host layer; the
  `winit`, `accesskit_*`, `ui-events`, `vello` and `imaging` forks are unaffected.

## Layout findings (Taffy 0.15.1 vs Masonry, same UI, same font)

Match to the pixel once the defaults are mirrored: flex rows and columns, flex-grow cards, grid
(3 columns, spans via grid lines), scroll with fill-width content, scroll with a max height,
ZStack as a one-cell grid, wrapping text next to a fixed icon at two widths, percent widths,
custom leaves whose height follows their width, and a measure-then-decide row (two passes, 0.7 ms
for 10 items).

Differences to map in the deltaui style layer (not engine gaps):

| Masonry / deltaui | Taffy |
|---|---|
| `column` aligns children to the start, `row` centers them, both have an 8 px default gap | defaults are stretch and no gap: set them in the style layer |
| `container(..)` stretches its child | `align-items: stretch` on the container node |
| `ZStack` fills the space it is offered | grid with `flex-grow: 1` and `align-self: stretch` |
| `Portal` takes all the room and clips | `overflow: scroll` on the viewport node, `min-height: 0`; the offset is ours; content size is `scrollable_overflow_rect` |
| text height rounded up | round up in the measure function, or lines drift by 1 px |
| `width` and padding | check box-sizing per widget (an unexplained 8 px in the sidebar test, probably the same default gap) |
| absolute children | need `position: relative` on the ancestor (Taffy follows CSS; `static` is the default) |
| flex `min-width: auto` | scroll viewports and shrinkable text need an explicit `min-size: 0` |

Cost (release, 1,300 to 5,200 nodes, unique widths so no cache can answer):

- relayout after a resize: Taffy 2 to 2.8x faster than Masonry
- one text change deep in the tree: Taffy about 3.5x slower (67 vs 19 us at 1,300 nodes, 244 vs 64 us
  at 5,200). Linear in the number of siblings of the dirty chain: the flex pass re-visits every child
  of every dirty ancestor. Shaping (8 us) and line breaking (1 us) are not the cost.
- known remedy if it matters: do not dirty ancestors when the leaf's size did not change.

## Node model (proposal)

```
Node { style: taffy::Style, visual: Visual, kind: Leaf(measure) | Container | Custom(layout),
       children, dirty: {layout, paint, a11y}, scene_cache: Option<Scene> }
```

- An effect holds a `NodeId` and calls e.g. `tree.set_text(id, ..)` or `tree.set_color(id, ..)`.
  The setter compares with the old value, marks only what the change affects:
  paint-only (colors, shadows) marks the node's scene; layout-affecting (size, padding, text) marks
  Taffy dirty up the chain, and skips that when a leaf's measured size comes out the same.
- Theme/style stacks: keep the property-stack idea (`theme.rs`), but resolve a node's visual once and
  cache it; a theme change walks the tree once.
- Custom widgets: a leaf with a measure callback (text, images, charts), or a `Custom` node that
  gets its resolved box and places its children itself (`VirtualScroll`, the node editor,
  `OverflowRow`). No Masonry-style `measure`/`layout` contexts.
- Paint: each node paints into its cached scene; the parent appends it transformed. Culling as in
  `passes/paint.rs`: skip nodes outside the clips, children tested on their own.
- Events: hit testing from the resolved boxes, pointer capture, focus, `preserves_focus`, touch
  scroll with fling, the same `ui-events` input. Carry over the Masonry behaviors that were patched.
- Accessibility: AccessKit nodes from role + label on the node; start with roles, names, focus,
  actions, live regions; text selection details later.

## Plan

1. Layout risk spike: done (above).
2. Vertical slice: new crate with node tree + Taffy + scene cache + hit test + button + label,
   rendering one gallery page (Layout or Forms) through the existing host. Measure the Benchmark
   page on desktop and phone.
3. Decide go/no-go on the slice.
4. Then, in this order: events/focus, scroll (with touch), simple widgets, text editor (Parley),
   overlays, accessibility, port the 25 custom widgets, retire the `xilem` fork.

## Open questions

- Can the theme/selector system (hover, pressed, `hovered-within`, classes) be simplified when
  nodes hold resolved visuals directly?
- How much of the Masonry test suite behaviour (`crates/deltaui/tests`, 50 files) can run against
  both implementations during the migration? A harness trait over "the tree" would let us run
  them on both and compare.
- Multi-window and layers (`add_layer`): one tree per window, as now.
