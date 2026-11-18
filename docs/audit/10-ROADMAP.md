# 10 Roadmap

Built from the 85 findings in documents 02 to 09 (deltaui 0.0.38, `0cd0cf2`, audited
2026-11-14). Every finding appears in exactly one phase; the check list at the end confirms it.

## How the order was chosen

Your answers from the scoping phase decide the order:

| Answer | Consequence for the roadmap |
|---|---|
| Maturity bar: public 0.x for early adopters | Correctness and trust on the supported platforms come before breadth; documentation is a deliverable, not an afterthought. |
| Tier 1: Linux Wayland, Android, Web; Windows tier 2; X11 and macOS aspirational | Android and web bugs are scheduled first; Windows gets a smoke test; X11/macOS get one verification pass and nothing else. |
| When goals conflict, ease of use wins | The API consolidation (phase 2) comes before performance work at scale (phase 4) and before new features. |
| Breaking changes are fully free | All breaking changes are collected into one release (phase 2), early, while five consumers of about 35k UI lines are the whole migration cost. |
| Forks: own the stack, replace thin layers too | Phase 4 removes three of seven forks and moves the renderer adapter into the workspace. |
| Deep dives: text/IME, reactivity cost, API consistency | Text gets its own phase (3); reactivity cost is phase 4; API consistency is phase 2. |
| Capacity: you plus AI agents, in spare time | Effort sizes mean: **S** one agent session with review (an evening); **M** two to four sessions (a week of evenings); **L** two to three weeks; **XL** more than a month. Phases are sized so that each ends in a release. |

Severity decides the order inside a phase. Dependencies are listed per phase; the important chains
are:

```mermaid
flowchart LR
    INC04["INC-04 owner in handlers"] --> CON02["CON-02 less cloning"]
    INC04 --> API05["API-05 Binding"]
    API03["API-03 style on builders"] --> API02["API-02 one constructor shape"]
    API02 --> API08["API-08 docs/book"]
    API07["API-07 low_level module"] --> PERF02["PERF-02 tree walks"]
    API07 --> PERF03["PERF-03 node memory"]
    INC09["INC-09 keep caret"] --> MIS01["MIS-01 undo"]
    PERF01["PERF-01 text area"] --> MIS01
    MIS02["MIS-02 IME caret rect"] --> MIS03["MIS-03 input kinds, web input element"]
    FORK03["FORK-03 own render adapter"] --> PERF05["PERF-05 one rasterizer"]
    FORK03 --> VIS01["VIS-01 shadow images"]
    FORK03 --> VIS02["VIS-02 device-pixel text"]
    FORK02["FORK-02 vello rebase"] --> FORK03
    MIS09["MIS-09 transitions"] --> VIS03["VIS-03 default motion"]
    PLAT01["PLAT-01 CI on real hosts"] --> ALL["everything after phase 1 is verified per platform"]
```

---

## Phase 0: Quick wins (release 0.0.39)

**Theme:** fix what is cheap and certain, without API changes.
**Exit criteria:** the phone idles below 2% CPU in the bench build; the verify cases
`setvalue`, `dupkeys` and `editing` (caret) in `docs/audit/scratch/bench` report the corrected
behaviour and are turned into regular tests; a release build with default features has no
warnings; `docs/forks.md` and the README platform table match reality.

| # | Finding | What | Effort |
|---|---|---|---|
| 1 | INC-01 | Android: correct the `WaitUntil` handling; confirm the cause with logging first | S |
| 2 | PERF-04 | Android: insets only on events that change them, cached method ids | S |
| 3 | INC-05 | `SetValue` replaces the text | S |
| 4 | INC-03 | Report the maximized state | S |
| 5 | INC-09 | Keep caret and scroll when the value signal is written | S |
| 6 | INC-06 | Detect duplicate keys in `for_each` | S |
| 7 | API-06 | `on_unimplemented` message (or a single-view impl) for `ViewSeq` | S |
| 8 | INC-11 | CI: lint default features; `-D warnings` on the wasm and Windows checks | S |
| 9 | INC-10, FORK-06 | Remove Masonry leftovers and dead code; archive the xilem fork; fix `docs/forks.md` | S |
| 10 | INC-12, VIS-06 | Scroll-bar tokens in the theme, one scroll-bar implementation, theme gap in list containers | S |
| 11 | INC-13 | Honest frame-stats line | S |
| 12 | INC-14 | `ui!` modifier list derived from `ViewExt` | S |
| 13 | INC-16 | Dirty flag per window | S |
| 14 | INC-17 | Errors instead of panics; location in the disposed-signal message | S |
| 15 | PERF-07 | Hover invalidates only nodes that can look different | S |
| 16 | MIS-12 | Ellipsis at cluster boundaries | S |
| 17 | MIS-17 | `ResizeObserver` on the canvas | S |
| 18 | VIS-07, VIS-08, VIS-09, VIS-10 | Touch focus ring, leftover selection pill (verify first), preedit underline, toolbar separator (verify first) | S each |
| 19 | API-11 | `App::renderer(..)`, `App::vsync(..)` | S |
| 20 | PLAT-02 | README platform table replaced by the matrix of document 05 | S |
| 21 | CON-05 | Verify symbol glyphs; register the symbol fonts as last fallback everywhere | S |
| 22 | PLAT-03 | One manual run each on X11 and macOS; record the result | S |

All 22 rows are independent of each other and can be given to agents in parallel. None is
breaking.

## Phase 1: Trust on the tier-1 platforms (0.0.40 to 0.0.4x)

**Theme:** what is claimed to work is tested where it runs, and the library fails softly.
**Exit criteria:** CI runs the headless suite, a web smoke test in Chromium with both renderers,
and a Windows smoke test under Wine on every push; a nightly device job reports start time, idle
CPU and scroll frame rate against the stored baseline; `window()` shows a panel on web and
Android; a handler can call `use_window()`; building 1,000 unmounted views leaves the node count
unchanged; the gallery starts with the CPU renderer when pipeline creation fails.

| # | Finding | What | Effort | Depends on |
|---|---|---|---|---|
| 1 | PLAT-01 | Pipelines running; web smoke job; Wine job; nightly phone job; a first set of harness tests against the real web host | L | phase 0 #8 |
| 2 | INC-04 | Handlers run inside the owner they were attached in | M | – |
| 3 | INC-02 | `window()` as a floating panel on web and Android | M | – |
| 4 | INC-08 | Renderer creation in an error scope, fallback to CPU, redraw after reconfigure, no `expect` on window creation | M | – |
| 5 | INC-07 | Unmounted nodes are freed with their owner | M | #2 helps (one owner per node) |
| 6 | INC-15 | Pointer state per pointer id (after verifying the two-finger case) | M | – |
| 7 | INC-18 | Virtual clock for the harness | M | – |
| 8 | FORK-01 | Upstream PRs for the three small winit patches | S | – |
| 9 | FORK-05 | Upstream the `accesskit_android` patch; direct adapter wiring on all platforms; drop both accesskit forks | M | #1 (needs the platform jobs to verify) |
| 10 | FORK-04 | Own winit → event translation; drop the `ui-events-winit` fork | S | – |

## Phase 2: One API (release 0.1.0, the breaking release)

**Theme:** make the API predictable and remove the boilerplate the consumers show, in one
release with a migration guide.
**Exit criteria:** the five consumers build on 0.1.0; `.into_any()` occurrences in them drop by
at least two thirds (382 today); every widget constructor follows the written convention
(checked by a test that lists the public constructors); the doc examples compile
(`ignore` only where a platform is needed); the book exists with a migration chapter.
**Breaking changes, grouped for this one release:** API-02, API-03, API-04, API-07, API-09,
API-10, API-12 (with MIS-04's font types), VIS-05 (default), and the renames they imply.
Additive in the same release: API-01, API-05, CON-02, CON-04.

| # | Finding | What | Effort | Depends on |
|---|---|---|---|---|
| 1 | API-03 | `style` as a method of every builder; remove `forward!` | M | – |
| 2 | API-01 | `Either`, erasing control-flow closures, `From<V> for AnyView`; `ui!` generates it | M | – |
| 3 | API-05 | `Binding<T>` for all inputs | M | phase 1 #2 |
| 4 | API-04 | One callback convention; shared text-field options | M | #3 (`on_change` semantics) |
| 5 | API-02 | One constructor shape: `IntoText` everywhere, builder return types, variants as methods, merge `select` into `dropdown` | L | #1, #3 |
| 6 | API-07 | `deltaui::low_level`; `clip()` and a geometry query for views; generation check in `node()` | M | – |
| 7 | API-09, API-10, API-12, MIS-04 | `disabled` naming, an error enum, non-`'static` fonts and families, text alignment and `max_lines` | M | #5 |
| 8 | VIS-05 | `wrap` aligns to the start | S | – |
| 9 | CON-02, CON-04 | Context pattern documented and supported in handlers; action helpers (`toast_on`, `button.action`) | S | phase 1 #2 |
| 10 | API-08, API-13 | Compiled doc examples; the book (concepts, widgets, platforms, testing, migration); screenshot script fixed | L | #1 to #7 (document the final API) |
| 11 | – | Codemod or script for the renames; port the five consumers as the acceptance test | M | all above |

## Phase 3: Text input that feels native (0.1.x)

**Theme:** the deep-dive area. Editing, IME, mobile keyboards, long texts.
**Exit criteria:** Ctrl+Z/Ctrl+Y work in every field; with fcitx5 on Wayland and a CJK IME in
Chrome the candidate window follows the caret; `number_input` opens the numeric keyboard on
Android and in mobile browsers; a browser password manager can fill a login form; typing in a
5,000-line text area costs less than 8 ms per key and a caret blink less than 1 ms in
`scratch/bench` (656 ms and 139 ms today); right-click in a field opens a menu.

| # | Finding | What | Effort | Depends on |
|---|---|---|---|---|
| 1 | PERF-01 | Caret and selection outside the cached text scene; record visible lines only; no full-text copies per key | L | – |
| 2 | MIS-01 | Undo/redo | M | #1 (edit records), phase 0 #5 |
| 3 | MIS-02 | Caret rectangle to the IME on desktop; positioned input element on the web | M | – |
| 4 | MIS-03 | Input kinds, capitalisation, autofill; verify Backspace in Android Chrome | M | #3 |
| 5 | MIS-05 | Context menu, missing keys, primary selection, per-platform key tables | M | #2 (menu has undo) |
| 6 | VIS-02 | Shape at the window scale, snap baselines, hint at integer scales | M | better after phase 4 #2, can start here on the CPU path |
| 7 | MIS-13 | Fallback scripts from font coverage (after verifying) | S | – |

## Phase 4: Scale and stack (0.2.0)

**Theme:** reactivity and performance with many nodes; own the renderer adapter; fewer forks.
**Exit criteria:** in `scratch/bench`, an unchanged frame with 40,000 nodes costs less than
0.5 ms (4.6 ms today) and allocates less than 50 KB (2.6 MB); one text change among 10,000 rows
less than 2 ms (10.9 ms); a `container` costs less than 1.5 KB per node (3.3 KB); the wasm of the
gallery is below 6 MB (7.78 MB) with one copy of each rasterizer; the published fork crates are
`deltaui_winit` and three `deltaui_vello_*`; shadows are pixel-identical between CPU and GPU in a
harness test.

| # | Finding | What | Effort | Depends on |
|---|---|---|---|---|
| 1 | FORK-02 | Rebase the Vello fork onto upstream 0.3.x; PRs for the three caches | L | phase 1 #1 (device job to catch regressions) |
| 2 | FORK-03, FORK-07 | Render adapter in the workspace for GPU and CPU on the same Vello fork | M | #1 |
| 3 | PERF-05 | One rasterizer, one `tiny-skia` or none, `svg`/`markdown` as features, size numbers per feature | M | #2 |
| 4 | VIS-01 | Blurred shadows and glows as cached images on both paths | M | #2 |
| 5 | PERF-02 | No per-frame scans; skip culled subtrees; layout boundaries; cached origins | L | phase 2 #6 |
| 6 | PERF-03, PERF-10 | Smaller `Style` and node; lazy reactive sets; shared layouts for equal static text | M | phase 2 #6 |
| 7 | PERF-06 | Keyed diff with LIS and a key map | M | – |
| 8 | PERF-08 | Incremental accessibility updates | M | #5 (change tracking) |
| 9 | PERF-09 | Fewer allocations per effect run | M | – |
| 10 | FORK-08 | Scripted publishing of the remaining forks | S | #2, phase 1 #9, #10 |

## Phase 5: Complete for applications (0.2.x → 0.3.0)

**Theme:** the features that make it an application toolkit rather than a widget set, and polish.
**Exit criteria:** the gallery has pages for window control, motion and accessibility; every
built-in widget has a default transition that is off under "reduce motion"; a slider and a text
field pass a per-widget accessibility test (role, name, value, actions); BuddyBox runs on
`deltaui::router`; AIThingy's three width computations are gone.

| # | Finding | What | Effort | Depends on |
|---|---|---|---|---|
| 1 | MIS-06 | Fullscreen, decorations, icon, level, parent/modal, drag, monitors, quit policy | M | – |
| 2 | MIS-09, VIS-03, VIS-11 | `Style::transition`, default motion, enter/exit, tokens, reduce-motion | L | – |
| 3 | MIS-08 | Gradients, margins, height limits, aspect ratio, absolute placement | M | – |
| 4 | CON-01 | `responsive(..)`, theme breakpoints | M | #3 |
| 5 | MIS-10 | Numeric values and actions, text field accessibility, live regions, per-widget tests | M | phase 4 #8 |
| 6 | MIS-07 | Desktop and web notifications; settings portal (theme, accent, text scale); clipboard images; drag-out on Windows/X11; later tray, single instance | L | – |
| 7 | MIS-11 | Scoped theme; high-contrast theme; RTL per decision D-6 | L | – |
| 8 | MIS-14 | Editable key/value table, keyed `wrap`, currency formatting | M | phase 2 |
| 9 | CON-03 | Port BuddyBox to the library router; fill the gaps found | M | – |
| 10 | VIS-04 | Control-height token, label alignment in form rows | S | – |
| 11 | MIS-16 | Templates for desktop, web and Android | M | phase 2 (stable API) |
| 12 | MIS-15 | Debug overlay | L | phase 4 #5 |

## After the roadmap

Added after the audit; comes after phase 5 and is not part of its exit criteria. Deferred on
purpose: the upstream PRs of FORK-01 (winit patches 2 to 4) and FORK-02 (Vello caches) wait until
the patches have been reviewed by hand.

### Own Android host (decision D-1, option b; see `11-android-host.md`)

Taken up after 0.3.0. **Goal:** Android runs on `android-activity` directly with an own
`InputConnection`; winit is used on the desktop only, upstream and unpatched, so the forks
`deltaui_winit` and `deltaui_accesskit_winit` and their Android patches (FORK-01, FORK-05) go
away. **Exit criteria:** the gallery and the consumer apps run on the phone without winit; the
keyboard sees the field's selection and composing region (select all, cursor keys and suggestions
in the middle of a word work); switching between fields of different kinds doesn't flicker the
keyboard; floating keyboards get the caret position; rotation, split screen, the back gesture and
an external keyboard work; the desktop builds on crates.io's `winit` and `accesskit_winit`.

| # | What | Effort | Depends on |
|---|---|---|---|
| 1 | Scroll the focused field above the keyboard (independent of the host). **Done.** | S | – |
| 2 | Host skeleton on `android-activity`: lifecycle and surface, touch and keys, frame pacing from `Choreographer`, back gesture. **Done** (`android_host.rs`; TalkBack's AccessKit adapter came along, the soft keyboard still goes through GameActivity's text state). | L | – |
| 3 | Own `InputConnection` in `DeltauiActivity`: text, selection and composing region both ways, `restartInput` per field, `CursorAnchorInfo`, context-menu actions. **Done** (`DeltauiEditor.java`; the composing word isn't underlined in the field yet). | L | #2 |
| 4 | AccessKit wired directly on Android; desktop on upstream winit and `accesskit_winit`; both forks dropped; device pass (rotation, split screen, Gboard, SwiftKey, external keyboard). **Done** (2026-11-18, OnePlus with Android 14 and Gboard: rotation both ways with the keyboard up, floating window resized and back to full screen, Back, multi-line Enter, hardware keys with arrows, Shift selection and Ctrl+A. Not covered: SwiftKey (not installed), split screen with a second app (ColorOS's picker doesn't take adb taps), the system's back gesture itself (adb injects the edge swipe as a touch), cut, copy and paste from the keyboard (would touch the real clipboard).) | M | #2, #3 |

### Devtools

| # | Finding | What | Effort | Depends on |
|---|---|---|---|---|
| 1 | MIS-18 | Devtools, step 1: inspector window in the app (widget tree, properties, reactive graph, values of named signals and stores, selection highlighted by the overlay). **Done** (feature `devtools`, Ctrl+Shift+I: a window on the desktop, a docked panel on the web and Android; Elements and Reactive tabs, Pick, `.named`, store fields; see the book's Devtools page). | L | phase 5 #12 |
| 2 | MIS-18 | Devtools, step 2: separate app over a WebSocket protocol, for the web and Android | L | #1 |

---

## Quick wins (again, as one list)

Everything of effort S that does not depend on another item, by value:
INC-01, PERF-04, INC-05, INC-09, INC-03, INC-06, API-06, INC-11, PERF-07, INC-10 + FORK-06,
INC-12 + VIS-06, INC-16, INC-17, INC-13, INC-14, MIS-12, MIS-17, API-11, PLAT-02, VIS-07, VIS-09,
VIS-08 and VIS-10 (after verifying), CON-05, PLAT-03, FORK-04, FORK-01 (the three PRs), VIS-05
(held for 0.1.0 because the default changes), VIS-04.

## Decisions needed from you

| ID | Decision | Options | Recommendation |
|---|---|---|---|
| D-1 | Android host | (a) stay on the winit fork and keep diffing keyboard text; (b) an own thin Android host on `android-activity` with a real `InputConnection` (selection, composing region, input types), winit only on the desktop | (a) through phase 3, with the three small patches upstreamed. Decide (b) when MIS-03 is implemented: if input types and selection cannot be done cleanly through winit 0.30/0.31, switch. The Android path already bypasses winit for insets, IME visibility, clipboard, intents and the refresh rate. **After phase 3: deferred, stay on (a); see `11-android-host.md`.** |
| D-2 | Drawing API in public signatures | (a) keep `imaging::Painter` and `Scene` (0.0.1, forest-rs) public as today; (b) an own `deltaui::draw` facade over it; (c) own recording scene | (b) in phase 2: re-export under own names with a thin wrapper, so that FORK-03 and a later (c) are not breaking for `canvas` users. **Done after 0.3.0: (b), `deltaui::draw`; `Scene` stays in `low_level` and `testing`.** |
| D-3 | Primary authoring style in the documentation | (a) builders first, `ui!` as sugar; (b) `ui!` first, builders as the reference | (b) for the guide, (a) for the API reference: the three form-heavy consumers chose `ui!` (268 uses), it hides ordering and erasure issues, and it is the shorter thing to teach. Keep both working. |
| D-4 | Shape of the breaking release | (a) one 0.1.0 with a codemod and the five ports as acceptance; (b) several smaller breaking 0.0.x releases | (a). The consumers are all within one version today; five ports once is cheaper than five ports four times, and the book can describe one API. |
| D-5 | How far to take PERF-02 | (a) only the cheap parts (no per-frame scans, skip culled subtrees) and steer large lists to virtualized widgets; (b) also layout boundaries and partial rounding in Taffy | (a) first and measure on the phone; (b) only if a consumer screen needs more than about 5,000 live nodes. |
| D-6 | Right-to-left layout | (a) implement mirroring in phase 5; (b) declare it out of scope for 0.x and document it | (b) unless you have a concrete user: it touches every widget, and no consumer needs it. Scoped themes and high contrast are worth doing either way. |
| D-7 | Verification of Windows (tier 2) | (a) Wine job with the CPU renderer only; (b) plus a real Windows runner or a manual pass per release | (a) in CI, (b) as a manual pass before 0.1.0 and 0.2.0; the DX12 path cannot be judged under Wine (INC-08). |
| D-8 | Device CI | (a) nightly job on a self-hosted runner with the phone attached; (b) a manual script before each release | (a) if the phone can stay attached; otherwise (b) with the same script. INC-01 would have been caught by either. |
| D-9 | Value type of text fields | (a) keep `Signal<String>`; (b) a text handle (`Rc<str>` or a rope) for `text_area` | (a) for `text_input`; for `text_area`, keep `Signal<String>` in the API and avoid the copies internally (PERF-01 step 3). Revisit only if a consumer edits megabyte texts. |

## Check list: every finding and its phase

| Phase | Findings |
|---|---|
| 0 | INC-01, INC-03, INC-05, INC-06, INC-09, INC-10, INC-11, INC-12, INC-13, INC-14, INC-16, INC-17, PERF-04, PERF-07, MIS-12, MIS-17, API-06, API-11, VIS-06, VIS-07, VIS-08, VIS-09, VIS-10, PLAT-02, PLAT-03, CON-05, FORK-06 |
| 1 | PLAT-01, INC-02, INC-04, INC-07, INC-08, INC-15, INC-18, FORK-01, FORK-04, FORK-05 |
| 2 | API-01, API-02, API-03, API-04, API-05, API-07, API-08, API-09, API-10, API-12, API-13, MIS-04, VIS-05, CON-02, CON-04 |
| 3 | PERF-01, MIS-01, MIS-02, MIS-03, MIS-05, MIS-13, VIS-02 |
| 4 | FORK-02, FORK-03, FORK-07, FORK-08, PERF-02, PERF-03, PERF-05, PERF-06, PERF-08, PERF-09, PERF-10, VIS-01 |
| 5 | MIS-06, MIS-07, MIS-08, MIS-09, MIS-10, MIS-11, MIS-14, MIS-15, MIS-16, VIS-03, VIS-04, VIS-11, CON-01, CON-03 |
| after | MIS-18 |

27 + 10 + 15 + 7 + 12 + 14 = 85 findings from the audit, plus MIS-18 added later.
