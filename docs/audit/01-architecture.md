# 01 Architecture: how deltaui works today

State: deltaui 0.0.38 (commit `0cd0cf2`), audited 2026-11-14. Everything here was read in the
source; line numbers refer to that commit.

## 1. Crates

| Crate | Path | Size | Role |
|---|---|---|---|
| `deltaui_reactive` | `crates/reactive` | 2.8k lines | Signals, memos, effects, owners, stores, a single-threaded executor, timers, resources. No GUI dependency. |
| `deltaui_macros` | `crates/macros` | 1.0k lines | `#[derive(Store)]` and the `ui!` macro. |
| `deltaui` | `crates/deltaui` | 53k lines (`src`), 59 test files | Node tree, layout, paint, input, text, theme, ~90 widgets, the three hosts. |
| `gallery` | `crates/gallery` | demo app | Every feature on one page each; also the benchmark target. |

External building blocks: Taffy 0.15 (layout), Parley 0.8 (shaping, line breaking, `PlainEditor`),
`imaging` 0.0.1 (a recording `Scene` and `Painter`), Vello sparse strips (CPU and "Hybrid" GPU
rasterizers, forked), wgpu 28, winit 0.30 (forked), AccessKit 0.24, resvg 0.47 (SVG).

## 2. The big picture

```mermaid
flowchart TD
    subgraph App["Application code (runs once)"]
        C["component fn → impl View"]
    end
    subgraph Reactive["deltaui_reactive (thread-local arena)"]
        S["Signal"] --> M["Memo"] --> E["Effect"]
        S --> E
        O["Owner tree: disposal, context"]
        X["Executor + timers"]
    end
    subgraph Tree["deltaui::tree (thread-local Tree)"]
        N["Node: style, handlers, state, cached Scene"]
        T["TaffyTree&lt;Ctx&gt;: layout, Text/Custom leaf context"]
    end
    subgraph Host["Host (one of three)"]
        D["desktop.rs: winit, also Android"]
        W["web.rs: canvas + hidden textarea"]
        H["testing.rs: Harness"]
    end
    C -- "View::build() creates nodes" --> N
    C -- "bind(): Effect writes into one node" --> E
    E -- "set_text / set_style / insert_child …" --> N
    N --- T
    Host -- "pointer, key, IME, wheel" --> I["input.rs: hit test, routing"]
    I -- "collected closures run outside the tree borrow" --> S
    Host -- "if tree.dirty: settle() + frame()" --> P["paint.rs: append cached node scenes"]
    P --> R["gpu.rs / web_gpu.rs: Vello Hybrid on wgpu, or Vello CPU"]
    N -- "a11y.rs: full AccessKit tree" --> AK["accesskit adapters / ARIA mirror"]
```

There is no virtual DOM and no re-render. A component function runs once and creates nodes; the
dynamic parts are effects that hold a node id and write one property when a signal changes.

## 3. Reactivity (`crates/reactive`)

- **Arena.** All signals, memos, effects and owners are `Node`s in one thread-local
  `SlotMap` (`runtime.rs:51-66`, `:100-110`). Handles (`Signal<T>`, `Memo<T>`, `Effect`, `Owner`)
  are `Copy` ids. A node carries three `IndexSet`s (sources, subscribers, children), a
  `HashMap` of contexts and a `Vec` of cleanups; measured cost is about 470 B per signal
  (`scratch/logs/bench.txt`, case `reactive`).
- **Propagation.** Push-pull "coloring" as in Reactively/Leptos: a write marks direct subscribers
  `Dirty` and everything downstream `Check` (`runtime.rs:200-230`); effects are queued and brought
  up to date lazily, re-running only if a source really changed (`:233-257`). A memo chain of
  50,000 runs without a stack problem on an 8 MB stack (measured).
- **Batching.** Writes inside a running computation or `batch()` are flushed once at the end
  (`:323-348`). An effect that writes a signal it reads is re-queued and warns once in debug builds
  (`:285-298`).
- **Ownership.** Every computation owns what it creates; a re-run disposes the previous children
  and runs cleanups in reverse order (`:364-415`). Context (`provide_context`/`use_context`)
  walks the owner chain (`:419-440`).
- **Async.** `executor.rs` is a local executor; the host installs a wake handler that posts one
  event to its loop (`desktop.rs:120-124`, `web.rs:177`). `spawn_local` tasks belong to the current
  owner and are cancelled with it. Timers run on a `deltaui-timers` thread natively and on
  `setTimeout` in the browser (`time.rs`). `resource`, `action`, `suspense` build on that.
- **Stores.** `#[derive(Store)]` generates one signal per field; `StoreVec` keeps list items as
  stores (`store.rs`).

## 4. The node tree (`tree.rs`)

One thread-local `Tree` holds all windows (`tree.rs:282-304`). It pairs a `TaffyTree<Ctx>` with a
`Vec<Option<Node>>` indexed by the low 32 bits of the Taffy id (`:311-314`).

A `Node` (`:154-209`) stores:

- structure: `parent`, `children`, the "base" Taffy style (direction, alignment), a `Spec` (flex,
  grid cell, alignment in a stack);
- look: a typed `Style` (624 B) plus `style_layers` (the widget's own look and the user's
  `.style(..)` are merged layer by layer, `:551-570`);
- interaction: `Handlers` (click, pointer, wheel, key, text, preedit, focus, hover, observe,
  pinch), `focusable`, `tab_stop`, `cursor`, `block`, `keep_focus`, `disabled`;
- state: `hot`, `active`, `focus_within`, `own_focus`, `scroll`;
- accessibility: `role`, `label`, `a11y`, `labelled_by`;
- the cached drawing: `scene: Option<(Scene, size)>`.

Leaves carry a context in Taffy: `Ctx::Text(TextLeaf)` or `Ctx::Custom { measure, draw }`
(`:36-49`). Every widget is built from boxes plus these two leaf kinds; the text editor, charts,
icons and the node editor are `Custom` leaves.

`compose()` (`:641-863`) derives the Taffy style of a node from base + style + spec + what the
parent is. This is where the library's layout defaults live: a container in a column stretches to
the column's width ("block" behaviour), leaves keep their content width, a `fill_width` child of a
row grows, a box never exceeds its column.

Every mutation goes through `node_mut()`, which sets `tree.dirty` (`:344-347`). Setters
invalidate as little as they can: `set_text` drops the shaped layout and the node's scene and
marks Taffy dirty; `set_text_color` only drops the scene; opacity and transforms keep the scene
and are applied at composition time (`:573-604`, `:1107-1144`).

## 5. Views (`view.rs`, `control.rs`, `widgets/`)

`trait View { fn build(self) -> Element }` (`view.rs:90-121`). `Element` is a `Copy` wrapper
around a node id. Builder structs (`TextView`, `ButtonView`, `StackView<C>`, …) collect options
and create nodes in `build`. `bind(compute, update)` (`view.rs:14-30`) is the single bridge to
reactivity: it runs `compute` in an effect, returns the first value for node creation and passes
later values to `update`.

Control flow:

- `dynamic(source, render)` renders into a child owner and swaps the node when the memoized
  source changes (`control.rs:146-219`). `show` is `dynamic` over a bool (`:224-261`).
- `for_each(items, key, view)` keeps `(key, Owner, NodeId)` rows and applies remove/swap/insert
  operations (`:364-452`).
- These are **fragments**: inside a row or column their nodes become direct children after a hidden
  anchor node; elsewhere they get a wrapper that mirrors the child's size wishes (`:35-119`).
- `virtual_list` builds only visible rows through a layout hook (`tree.rs:1680-1718`,
  `widgets/virtual_scroll.rs`).

Overlays (dialogs, menus, popovers, tooltips, toasts) are **layers**: extra roots per window with
a position and a `LayerBehavior` (dismiss on outside press, Escape handler, grouped submenus)
(`tree.rs:244-265`, `:1334-1391`).

## 6. Layout

`Tree::layout(win)` calls `compute_layout_with_measure` on the window root and on each layer root
that Taffy reports dirty (`tree.rs:1396-1465`). Text leaves measure through `TextLeaf::measure`,
which shapes once and re-breaks lines only for a new width (`text.rs:411-424`). `settle(win)`
repeats layout and the registered layout hooks up to eight times until nothing changes
(`tree.rs:1702-1718`).

## 7. Painting (`paint.rs`, `gpu.rs`)

```mermaid
flowchart LR
    A["tree.dirty?"] -- yes --> B["settle(win)"]
    B --> C["frame(win): new window Scene"]
    C --> D["paint(node): walk the whole tree"]
    D --> E{"node visible in clip?"}
    E -- yes --> F["ensure_scene: rebuild if None or size changed"]
    F --> G["append node scene with translation"]
    E -- no --> H["culled; children still visited unless the node clips"]
    G --> I["Vello Hybrid (wgpu) → intermediate texture → blit → present"]
    G --> J["Vello CPU → softbuffer / canvas ImageData"]
```

- A node's own drawing (shadow, background, border, accent bar, text or custom draw) is recorded
  once into its `Scene` and reused until it is invalidated (`paint.rs:244-373`).
- Each frame builds a fresh window scene by walking all nodes and appending the cached scenes
  (`paint.rs:94-211`). Opacity becomes a group, transforms are applied on append.
- Desktop and Android render with Vello Hybrid into an `Rgba8Unorm` texture and blit it to the
  surface; if no GPU backend comes up, Vello CPU draws into a softbuffer (`gpu.rs:342-417`,
  `:475-493`). The web host draws with Vello CPU into a 2D canvas and switches to a second,
  GPU-backed canvas once WebGPU/WebGL2 is up (`web.rs:292-457`, `:571-651`).
- Vello Hybrid cannot blur, so box shadows and text shadows are approximated on the GPU path
  (`gpu.rs:484-491`, `paint.rs:300-341`).

## 8. Input (`input.rs`)

Pointer events are hit-tested recursively from the top layer down (`:40-95`). Routing collects
handler closures while the tree is borrowed and runs them afterwards (`:22-26`, `:419-744`), so
handlers can freely mutate the tree. Features: capture by the node that took the press, observers
for gestures, scroll-bar thumb dragging, touch scrolling with flick velocity, layer dismissal,
focus on press (with `keep_focus`), hidden focus ring after touch.

Keys go to the focused node and its ancestors, then to layer Escape handlers, global shortcuts,
Tab traversal (restricted to the top layer, which gives modal focus trapping) and Enter/Space
activation (`:946-1035`). IME commits and preedits go to the focused node's `text`/`preedit`
handlers (`:1130-1175`).

## 9. Text (`text.rs`, `widgets/editor.rs`)

One thread-local `Fonts` holds Parley's `FontContext` and `LayoutContext` (`text.rs:20-46`).
Registered fonts (`&'static [u8]`) become fallbacks for 13 scripts (`:14-17`, `:247-252`); the
default and monospace families can be swapped at runtime (`:75-88`). Text is shaped at scale 1
with advance quantization on and drawn without hinting; the window scene is scaled afterwards.

Text fields wrap Parley's `PlainEditor` in a `Custom` leaf (`widgets/editor.rs:72-143`): keyboard
handling (`:733-878`), mouse and touch selection with handles and a toolbar (`:880-1031`),
IME preedit (`:1103-1120`), a caret blink timer (`:547-559`). The on-screen keyboard is managed
through `ime.rs` (Android only); the web host proxies a hidden `<textarea>` (`web.rs:154-169`,
`:936-1020`).

## 10. Hosts

| Host | File | Loop | Notes |
|---|---|---|---|
| Desktop (Linux, Windows, macOS) and Android | `desktop.rs` | winit `ApplicationHandler`, `ControlFlow::Wait` | Redraw only when `tree.dirty` or `request_frame()` (`:443-476`). Android adds insets, Back→Escape, a refresh-rate governor (`refresh.rs`), GPU prewarm, a cover for the first frame. |
| Web | `web.rs` | `requestAnimationFrame` when dirty, `setTimeout(0)` tick for tasks | Hidden textarea for keyboard/IME/paste; ARIA mirror for screen readers (`web_a11y.rs`). |
| Headless | `testing.rs` | `Harness::pump()` | Drives the same tree; CPU renders PNGs; used by all 59 test files and by every consumer. |

Platform services sit beside the hosts: clipboard (`clipboard.rs`), file dialogs (`dialog.rs`,
`file_picker.rs`), Wayland drag and drop (`wayland_dnd.rs`), persistence (`persist.rs`), router
(`router.rs`), i18n (`i18n.rs`), camera (`camera/`), Android JNI helpers (`android/calls.rs`,
`bridge.rs`, `permission.rs`, `geometry.rs`).

## 11. Theme (`theme.rs`, `docs/theming.md`)

`Theme` is a plain struct of tokens (colors, radius, font size, spacing, shape, shadows,
per-component overrides) in one global signal (`theme.rs:31-105`, `:744-860`). Widget base styles
are closures that read it, so `set_theme` re-runs them and restyles every widget. Three built-in
themes: dark, light, Cybercore.

## 12. Accessibility (`a11y.rs`, `access.rs`, `web_a11y.rs`)

When a screen reader is active the host builds the whole AccessKit tree from the node tree after
each frame (`a11y.rs:171-205`, `desktop.rs:565-568`) and hands it to `accesskit_unix` (Linux),
`accesskit_winit` (Windows, macOS, Android) or the ARIA mirror (web). Roles and names come from
`interact` and from text content; actions supported are Click, Focus, ScrollIntoView,
ScrollUp/Down and SetValue (`a11y.rs:208-246`).

## 13. What is good about this design

- The data flow is short and inspectable: signal → effect → one setter → one invalidated scene.
  Measured: one text change among 100 rows costs 0.05 ms and rebuilds exactly one scene.
- Handlers never run under the tree borrow, which removes a whole class of re-entrancy panics
  (the consumers hit several of those in the Masonry-based versions, see `08`).
- One code path for desktop, Android, web and tests: the headless harness exercises the real tree,
  layout, input routing and painter.
- Idle is idle: 0.13 s of CPU in 12 s for the gallery on Linux (`scratch/logs/desk-idle-counter.log`).

The structural limits that follow from it (work proportional to the total node count, memory per
node, text fields that scale with the whole text) are in `04-performance-and-reactivity.md`.
