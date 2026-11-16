# 04 Performance and reactivity

State: deltaui 0.0.38 (`0cd0cf2`). Paths are relative to `crates/deltaui/src`.

## How this was measured

- **Headless counters and timings:** `docs/audit/scratch/bench` (its own Cargo workspace, release
  build, a counting global allocator, the library's own `Stats`). A "frame" there is what the
  desktop host does before rasterizing: `Harness::pump()` (tasks, layout, hooks) plus
  `Tree::frame()` (window scene). Output: `scratch/logs/bench.txt`. Machine: Ryzen 9 7950X.
  Reproduce with `cargo run --release -- <case>` in that directory.
- **Desktop:** the release gallery on Hyprland workspace 7 under `/usr/bin/time`
  (`scratch/logs/desk-*.log`).
- **Android:** OnePlus 9 Pro (LE2123), Android 14, release APK of this commit: `am start -W`,
  `dumpsys meminfo`, `scripts/android-fps.py`, `/proc/<pid>/stat`, `simpleperf`.
- **Sizes:** release builds of the gallery for each target.
- The repository's own baselines in `perf/baselines/*.json` (2026-10-31) are quoted where they
  add context; they were not re-run.

## What is good (verified)

| Property | Measurement |
|---|---|
| Idle means idle on the desktop | Gallery, Counter page, 12 s without input: 0.13 s CPU, no frames drawn (`desk-idle-counter.log`) |
| One write updates one thing | One reactive text among 100 rows: 0.05 ms for write + frame, 1 scene rebuilt, 60 scenes re-appended (`bench.txt`, case `write`) |
| Writing an equal value costs nothing visible | `set()` to the same text: no layout, no scene build |
| No leak when pages are swapped | A `dynamic` page of 800 nodes swapped 3200 times: node count and heap constant (case `growth`) |
| Virtual list | 100,000 rows scroll at 116.9 fps on the phone, p50 8.4 ms, 0 of 125 frames over 20 ms (`android-fps.txt`) |
| Start-up | Phone: 252, 261, 271 ms cold start (`am start -W`). Desktop: about 0.34 s from process start to exit around a 1 s benchmark run |
| Reactive core | 100,000 effects on one signal re-run in 19.7 ms; a memo chain of 50,000 does not overflow the stack |
| Wrapped text | 500 wrapped paragraphs relaid out for a new width in 1.3 ms |
| HiDPI scene copy | The extra `append_transformed` for scale ≠ 1 (`desktop.rs:511-517`) costs 0.009 ms on a full 1920×1080 page: checked and not a problem |

The project also has its own measurement tooling (`scripts/perf.py`, per-target baselines and
result history under `perf/`), which is more than most libraries at this stage have.

---

## PERF-01 A text area's cost grows with the whole text, not with what is visible

- **Category:** performance (text editing)
- **Severity:** high
- **Evidence (measured, cases `textarea` and `blink`):**

  | Lines in the text area | One repaint (what a caret blink triggers) | Type one character | Arrow left |
  |---|---|---|---|
  | 200 | 4.5 ms, 4.6 MB allocated | 20.7 ms, 21 MB | 8.5 ms |
  | 1,000 | 24 ms, 24 MB | not measured | not measured |
  | 5,000 | 139 ms, 150 MB allocated | 656 ms, 694 MB | 269 ms |

  The caret blinks every 530 ms while the field has the focus (`widgets/editor.rs:547-559`), so a
  focused 5,000-line text area uses about a quarter of a core and allocates 150 MB twice a second
  while the user does nothing.
- **Cause (read):** the editor is one `Custom` leaf. Each repaint re-records the whole Parley
  layout into the node's scene, every glyph run of every line, although the node clips to its
  box (`widgets/editor.rs:426-430`); the caret and the selection are part of that same scene, so
  a blink invalidates all of it (`:553-557`). Each keystroke re-lays out the full text in
  `PlainEditor`, copies the text out (`Ed::text`, `:177-183`), compares and writes it to the
  signal (`:581-588`), and runs the value effect, which copies it again (`:526-534`). The theme
  is cloned per draw (`:372`) and an empty field re-shapes its placeholder per draw (`:392`).
- **Impact:** G5, G4, G3. Even at 200 lines a keystroke takes longer than a 60 Hz frame on a
  desktop CPU; a phone is several times slower. Log views, notes, code and chat composers are
  normal application content. (`terminal` and `markdown` are separate widgets and were not
  measured.)
- **Proposed fix:** in steps: (1) draw the caret and the selection as their own nodes (or at
  composition time, like opacity) so a blink re-records nothing; (2) record only the lines that
  intersect the visible range; (3) keep the text in the editor and hand the signal an `Rc<str>`
  or a change notification instead of cloning the whole `String` three times per key;
  (4) for multi-line text, lay out per paragraph so an edit re-shapes one paragraph.
- **Effort:** L (steps 1 to 3: M)
- **Breaking change:** no for 1, 2 and 4; step 3 changes `Signal<String>` binding semantics only
  if the type is changed

## PERF-02 Every frame and every layout pass walks all nodes of the window

- **Category:** performance, reactivity
- **Severity:** high
- **Evidence (measured, cases `mount` and `write`):**

  | Tree | Frame with nothing changed | Allocated per such frame | One text changed + frame |
  |---|---|---|---|
  | 1,000 rows (4,002 nodes), 58 visible | 0.15 to 0.17 ms | 245 KB | not measured |
  | 100 rows + 1 label | not measured | 87 KB | 0.05 ms |
  | 10,000 rows (40,002 nodes), 58 visible | 4.0 to 4.6 ms | 2.6 MB | 10.9 ms |

  Only 58 node scenes are appended in both cases; the cost difference is the walk.
- **Cause (read):**
  - `Tree::layout` collects `window_nodes(win)` into a new `Vec` on every call to look for
    `follow_end` scroll areas, before it checks whether anything is dirty (`tree.rs:1406-1414`,
    `:1611-1618`).
  - `paint` descends into the children of a culled node unless that node clips
    (`paint.rs:153-158`), because children may overflow; in a scroll area with 10,000 rows all
    40,000 nodes are visited and counted as culled.
  - A changed leaf dirties its ancestors up to the root; Taffy then revisits the 10,000 children
    of the list (cache hits, but one visit each) and its rounding pass
    (`tree.rs:322-323`, `enable_rounding`) walks the whole tree. That is the 6 ms between "frame"
    and "one text changed".
  - `rect_of`, `window_of`, `is_disabled`, `inherited_color` walk to the root per call
    (`tree.rs:1324-1332`, `:1499-1530`, `:1049-1060`, `paint.rs:62-91`).
- **Impact:** G4 ("no relayout, redraw or reallocation without a cause"), G5. With a few thousand
  nodes this is invisible on a desktop and noticeable on a phone; apps avoid it today with the
  virtualized widgets (`virtual_list` and `table` in BuddyBox and FGraph, `grouped_list` in the
  launcher).
- **Proposed fix:** keep a small list of `follow_end` nodes instead of scanning; store a
  per-node "subtree may overflow its box" bit (set when a descendant has a shadow, a transform or
  visible overflow) so culled subtrees are skipped; make scroll areas and window roots layout
  boundaries (relayout from the nearest fixed-size ancestor, and round only the dirty subtree);
  cache the window id and absolute origin per node per frame.
- **Effort:** L
- **Breaking change:** no

## PERF-03 Memory per node and per widget is high

- **Category:** performance (memory)
- **Severity:** medium
- **Evidence (measured, case `mem`, 2,000 items each; live heap after mount):**

  | Item | Nodes | Live heap per item | Build time per item |
  |---|---|---|---|
  | `container(empty())` | 2 | 6.6 KB | 3.1 µs |
  | `text("row n")` | 1 | 3.8 KB | 35 µs |
  | `button("ok")` | 2 | 10.6 KB | 10 µs |
  | `checkbox` | 3 | 10.7 KB | 10 µs |
  | `text_input` | 6 | 39.5 KB | 42 µs |
  | `card(text)` | 2 | 5.5 KB | 21 µs |
  | a bare custom leaf (`slider`) | 1 | 0.7 KB | 1.6 µs |

  Whole apps: 10,000 rows of text + button hold 339 MB (8.7 KB per node); the gallery's Counter
  page has a maximum RSS of 111 MB with the GPU renderer and 64 MB with the CPU renderer on Linux;
  on the phone the To-dos page has 234 MB PSS, of which 151 MB are graphics memory and 57 MB native
  heap (the stored baseline of 2026-10-31 says 174 MB).
- **Cause (measured sizes, then read):** `size_of::<Style>()` is 624 B, `taffy::Style` 560 B. A
  node stores the Taffy style twice (its `base`, `tree.rs:165`, and Taffy's own copy), its merged
  `Style` and one `Style` per style layer (`tree.rs:167,208`), plus 192 B of handlers. A text
  leaf keeps its shaped Parley layout. A reactive node is about 470 B (three `IndexSet`s, a
  `HashMap`, `runtime.rs:51-66`), and every styled widget has at least one effect for its base
  style (`view.rs:124-142`). The GPU side holds a full-window intermediate texture next to the
  swap chain (`gpu.rs:25-44`) and the image atlas (`gpu.rs:157-166`).
- **Impact:** G5 (memory is named in the goal). Lists that are not virtualized, and phones.
- **Proposed fix:** box the rarely set parts of `Style` (shadow, accent bar, corner marks,
  transforms, variants) so an empty style is a few words; keep style layers only for nodes that
  have more than one; do not keep `base` when it equals Taffy's copy; allocate the reactive
  node's sets lazily (`Option<Box<…>>`); look at whether the intermediate texture can be dropped
  when the surface format is one Vello Hybrid can target.
- **Effort:** M
- **Breaking change:** no

## PERF-04 Android reads the window insets through reflection-style JNI on every loop iteration

- **Category:** performance (Android)
- **Severity:** medium (it is also half of INC-01)
- **Evidence (verified by profile):** in the `simpleperf` sample quoted in INC-01,
  `deltaui::android::system_insets` and the JNI lookups under it (`GetMethodID` 40%, `FindClass`,
  `GetFieldID`, `GetStaticMethodID`, descriptor parsing in `jni::signature`) dominate each
  iteration of the event loop. The call sits in `about_to_wait` (`desktop.rs:700`), which runs
  after every batch of events, so also for every touch move and every frame while scrolling.
- **Impact:** G5 on a tier-1 platform: main-thread time during scrolling and typing.
- **Proposed fix:** cache `jmethodID`s once; read insets on the events that can change them
  (resize, focus, configuration, IME show/hide) or register an `OnApplyWindowInsetsListener` in
  `DeltauiActivity` that pushes changes through the existing bridge.
- **Effort:** S
- **Breaking change:** no

## PERF-05 The binary carries several rasterizers and duplicate dependency versions

- **Category:** performance (binary size, build time)
- **Severity:** medium
- **Evidence (measured sizes; `cargo tree`):**

  | Artifact (gallery, release, all default features) | Size |
  |---|---|
  | wasm (`trunk build --release --cargo-profile web`) | 7.78 MB; 3.02 MB gzip -9; 2.25 MB brotli |
  | Android APK (arm64) | 16.5 MB (`libgallery.so` 15.8 MB) |
  | Linux x86_64 | 27.3 MB, 23.0 MB stripped |
  | Windows x86_64 (MinGW) | 20.4 MB |

  The dependency graph has 424 crates on Linux and 246 for wasm. `imaging_vello_cpu 0.0.1` pulls
  the upstream `vello_cpu 0.0.7` and `vello_common 0.0.7`, while the GPU path uses the forks
  `deltaui_vello_cpu 0.0.8`, `deltaui_vello_common 0.0.8` and `deltaui_vello_hybrid 0.0.9`
  (`cargo tree -i vello_cpu`): two copies of the sparse-strips rasterizer. `resvg` adds
  `tiny-skia`, which is present in two versions (0.11.4 and 0.12.0). Also duplicated: `calloop`,
  `smithay-client-toolkit`, `rustix` (three versions), `hashbrown` (three), `thiserror`, `syn`.
- **Not measured:** how many bytes each copy costs. To measure: `twiggy top` on the wasm with
  debug names, or `cargo bloat --crates` on the Linux build.
- **Impact:** G5 (binary size, start-up on the web), build times (71 s web, 110 s Windows, 131 s
  Linux, 146 s Android for release builds here).
- **Proposed fix:** make the CPU path use the same Vello fork as the GPU path (fork or own
  `imaging_vello_cpu`, see `09`); pick one `tiny-skia` (update whichever dependency lags), or
  draw SVGs through Vello (`widgets/svg.rs` already converts gradients); put `resvg` and
  `pulldown-cmark` behind features like `highlight` and `chart`; add size numbers per feature to
  `scripts/wasm-size.py`.
- **Effort:** M
- **Breaking change:** yes if `svg`/`markdown` become optional features (a default feature keeps
  it source-compatible)

---

## Low-severity findings

| ID | Title | Category | Evidence | Impact | Proposed fix | Effort | Breaking |
|---|---|---|---|---|---|---|---|
| PERF-06 | `for_each` reorders in quadratic time | list diff | Moving the last of 5,000 items to the front: 23.4 ms; 1,000 items: 1.2 ms (5× the items, 19× the time); reverse 12.6 ms. `rows[i..].iter().position` per item (`control.rs:411`) and `Vec::retain` plus Taffy remove/insert per move (`tree.rs:501-522`) | G5 | Key → index map; a longest-increasing-subsequence diff as in Solid/Leptos; one `set_children` | M | no |
| PERF-07 | A hover change rebuilds the scenes of the whole ancestor chain | unnecessary redraw | Moving between buttons in cards: 8 scene rebuilds per change, of which 4 are the rows and cards around them, which have no hover style (`bench.txt`, case `hoverb`). `state_changed` clears the scene unconditionally (`input.rs:109-121`) for every node entering or leaving the chain (`:129-141`) | G4 | Clear only when the node has a variant for that state, a custom draw that reads the state, or an inheriting child | S | no |
| PERF-08 | With a screen reader active the whole accessibility tree is rebuilt after every frame | accessibility cost | 1.8 ms and 30,000 allocations for 2,000 rows (6,003 AccessKit nodes), case `a11y`; called from `desktop.rs:565-568` and `web.rs:576-596`; `rect_of` walks to the root per node (`a11y.rs:91`) | G5 for assistive-technology users | Track changed nodes (the setters already know) and send incremental `TreeUpdate`s | M | no |
| PERF-09 | Reactive nodes are large and effect runs allocate | reactive core | 469 B per signal including arena slack; 3 allocations per effect re-run (`bench.txt`, case `reactive`): `mark` builds a `Vec` per subscriber (`runtime.rs:211-212`), `clean` takes and re-grows the source set (`:364-391`) | G5 | Reuse the stacks; keep sources as a small vector with a clear-and-refill cycle | M | no |
| PERF-10 | Building views allocates heavily | mount cost | A row of text + button: 42 µs, 73 allocations and 89 KB allocated in total (29 KB retained); 10,000 rows mount in 424 ms (case `mount`) | G5 (start-up of large screens) | Follows from PERF-03; also share one shaped layout for equal static strings (button labels) | M | no |
