# 08 Consumer project insights

State: 2026-11-14. Read fresh from the code of the five consumers (the existing
`docs/consumer-survey.md` was not used, as agreed). Nothing in the consumers was built or run in
this audit; "seen" means read in their source. Counts are `grep` counts over their Rust sources
without `target/`.

## The projects

| Project | Path | deltaui | Rust lines | Targets | Uses |
|---|---|---|---|---|---|
| AIThingy | `Projekte/AIThingy/crates` | 0.0.37 (`background`) | 15.0k (all crates; UI crate 4.2k) | desktop, web, Android | `ui!` (45), markdown, highlight, camera/QR, drawer, text areas |
| BuddyBox | `Projekte/BuddyBox/crates` | 0.0.37 (`background`, `icons`) | 47.7k (all crates; UI crate 12.9k) | web, Android | `ui!` (194), tables (74 call sites), forms, own router |
| FGraph frontend | `Projekte/FGraph/FGraph/frontend-deltaui` | 0.0.38 (`node-editor`, `schema-form`, `net`) | 5.8k | desktop, web | node editor, tree, table, schema form |
| Cyberpunk Launcher | `Projekte/AndroidLauncherCyberpunk` | 0.0.37 (`android-jni`, `bridge`, `permission`, `screen-geometry`) | 6.9k | Android | grouped list, canvas (6), JNI, Cybercore-style theme |
| rca-gui | `Arbeit/rca/crates/rca-gui` | 0.0.38 | 5.8k | desktop | `ui!` (29), large forms, dialogs, tree, table |

All five are within one release of the current version, so what follows are current workarounds,
not leftovers of old versions.

## What the consumers confirm works

- **The feedback loop.** FGraph's `DELTAUI_GAPS.md` lists about twenty requests that were all
  delivered (viewport control, in-place node updates, edge labels, `arrange_with`, `auto_fit`,
  `schema_form`, `max_height`, `tag_input_with`, `tree_async`, `monospace_font`, `Styled`), and
  both panics in `DELTAUI_BUGS.md` are gone. The launcher's `DELTAUI_LIMITS.md` items L29 to L36
  became library features (`geometry`, `android::calls`, `permission`, `bridge`, `fuzzy`), and
  the recent commit logs of all four projects are "use deltaui's X instead of own copies".
- **Low-level escape hatches are rarely needed.** `with_tree` appears 4 times in total (all in
  the launcher); `handlers_mut`, `Element::new`, `request_frame`, `focus_when_mounted`: 0. Custom
  drawing through `canvas` is used 8 times (launcher 6, FGraph 2).
- **Testing.** Every project has harness tests; AIThingy drives its UI against a real server
  (`crates/ui/tests/flow.rs`).
- **Cross-platform code is mostly free of `cfg`.** AIThingy's UI crate has 7 `cfg(target_…)`,
  FGraph 2, rca-gui 0. BuddyBox has 19, almost all in its own router (CON-03).

## Findings

Most consumer observations are evidence for findings in the other documents; the table maps them.
Findings that exist only because of the consumers have their own IDs below.

| Seen in the consumers | Where | Evidence for |
|---|---|---|
| 382 `.into_any()` calls | all five; densest in rca-gui (143) and FGraph (84) | API-01 |
| 297 `get_untracked` calls, 23 `untrack(` | rca-gui 105, AIThingy 71, FGraph 58 | INC-04 (handlers have no context, so state is read by hand), API-05 |
| 1,438 `.clone()` in UI code | BuddyBox `crates/ui` 616, rca-gui 349, FGraph 224, AIThingy `crates/ui` 185 | CON-02 |
| `with_tree(|t| t.set_clip(id, true))`, `t.rect_of(id)` | `AndroidLauncherCyberpunk/src/drawer.rs:83,315`, `cutout.rs:306,336` | API-07 (no public clip modifier, no geometry query) |
| Layout widths computed from the window size | `AIThingy/crates/ui/src/chat.rs:361,572-573,810`, `attach.rs:94`; `BuddyBox/crates/ui/src/kit/layout.rs:11-23` | CON-01 |
| Own history router | `BuddyBox/crates/ui/src/router.rs` (364 lines) | CON-03 |
| Hand-built editable type/value table, checkbox grid, selector | `rca-gui/src/form.rs:1366-1533` | MIS-14 |
| Keyed wrapping list rebuilt through `dynamic` | `BuddyBox/crates/ui/src/kit/parts.rs:160-177` | MIS-14, API-01 |
| Money and date formatting and parsing | `BuddyBox/crates/ui/src/kit/format.rs:10-73` | MIS-14 |
| Action-result toasts, confirm-then-run | `BuddyBox/crates/ui/src/kit/parts.rs:115-158`; `AIThingy/crates/ui/src/kit.rs:35-46` | CON-04 |
| `Vec<AnyView>` built per message for streamed markdown | `AIThingy/crates/ui/src/chat.rs:408,647`, `rich.rs` | API-02 (`markdown(&str)` is not reactive) |
| Arrow and triangle glyphs avoided ("we use words and `›`") | `FGraph/frontend-deltaui/DELTAUI_GAPS.md` "Still open" | CON-05 |
| A Gradle project per Android app | `AIThingy/android`, `BuddyBox/android`, `AndroidLauncherCyberpunk/android` | MIS-16 |

### CON-01 Apps compute responsive layouts from the window width by hand

- **Category:** missing layout primitive
- **Severity:** medium
- **Evidence (seen):** AIThingy sizes its message column with
  `(use_window().size().width - if is_compact() { 32.0 } else { 340.0 }).clamp(240.0, 820.0)`
  (`chat.rs:361`, again at `:572-573` and `:810`, `attach.rs:94`), repeating the sidebar width and
  paddings as literals. BuddyBox does the same in one place with its own breakpoint constant
  (`kit/layout.rs:5-23`: `COMPACT_BELOW = 900`, `SIDEBAR_WIDTH = 248`, `width - SIDEBAR_WIDTH -
  64.0`) although `deltaui::is_compact()` exists, because the library's breakpoint is not theirs.
  Every such style closure subscribes to the window size and re-runs on each resize step.
- **Why they do it (read in the library):** `Style` has `max_width`/`min_width` in px and
  `width_ratio`, but no way to say "fill, minus the siblings, at most 820" inside a `zstack` or a
  scroll area, no height limits (MIS-08), no breakpoint value other than the built-in
  `is_compact()`, and no way for a view to react to its *own* width.
- **Impact:** G7, G4 (window-size effects everywhere), G6 (the literals drift from the real
  layout).
- **Proposed fix:** (1) `responsive(|width| view)` / `ViewExt::on_width(..)`: a container that
  rebuilds or restyles its content when its own laid-out width crosses given breakpoints
  (a layout hook already exists, `tree.rs:1680-1699`); (2) configurable breakpoints in the theme
  with `is_compact()` reading them; (3) the `Style` additions of MIS-08. Then the three AIThingy
  sites become `fill_width().max_width(820.0)`.
- **Effort:** M
- **Breaking change:** no

### CON-02 Sharing state with closures takes a clone per closure

- **Category:** ergonomics
- **Severity:** medium
- **Evidence (seen):** 1,438 `.clone()` calls in the consumers' UI code (616 in BuddyBox's
  12.9k-line UI crate, 349 in rca-gui's 5.8k lines). Signals are `Copy`, so these are the non-signal handles: `Rc` app contexts
  (`AppCtx`, `Ui`, API clients), `String` ids captured by several handlers of one row, and
  callbacks passed down two levels. Typical shape in rca-gui: `let uu = u.clone();` before each
  closure of a dialog (`rca-gui/src/dialogs/keys.rs:97-105`, `:161-175`).
- **Why (read in the library):** all callbacks are `'static` closures, context lookup does not
  work inside handlers (INC-04), and there is no cheap handle type for app state other than
  `Signal`/`StoredValue`. `provide_context`/`expect_context` would remove most of the passing, but
  only in component bodies.
- **Impact:** G7.
- **Proposed fix:** INC-04 first (context inside handlers), then document the pattern "put the
  app context in `provide_context`, store non-`Copy` handles in `StoredValue` (which is `Copy`)",
  and add `StoredValue::with`-style helpers to the prelude examples. A `callback!`/`clone!`
  macro is the fallback, not the first choice.
- **Effort:** S (after INC-04)
- **Breaking change:** no

### CON-03 The largest consumer does not use the library's router

- **Category:** adoption gap
- **Severity:** low
- **Evidence (seen):** BuddyBox keeps `crates/ui/src/router.rs` (364 lines, 12 `cfg` blocks for
  wasm/native) with `route()`, `navigate`, `replace`, `back_or`, path parsing and a `popstate`
  listener. Its `PLAN.md` (§13.3) says: "deltaui has its own `router` (history and hash mode, a
  `Route` trait); this app keeps its own `router.rs` because it predates it."
- **Not established:** whether `deltaui::router` covers BuddyBox's needs (`replace`, `back_or`
  with a fallback, query parameters such as `/loans/new?item=id`, deep links after login). That
  needs a port, which was out of scope.
- **Impact:** G1/G7: the router is only proven by small apps.
- **Proposed fix:** port BuddyBox as the acceptance test for the router; whatever is missing
  becomes a library item.
- **Effort:** M
- **Breaking change:** no

### CON-04 Every app writes the same async-action glue

- **Category:** missing convenience
- **Severity:** low
- **Evidence (seen):** BuddyBox's `feedback(action, success, on_ok)` shows a toast for every
  finished run of an `action` and `confirm_then(..)` asks before running one
  (`kit/parts.rs:115-158`); AIThingy has `error_toast(e)` and a copy button that confirms with a
  toast (`kit.rs:35-46`); BuddyBox maps server error strings to translations in 438 lines
  (`kit/errors.rs`).
- **Impact:** G7.
- **Proposed fix:** `Action::on_result`/`.toast_on(..)`, `confirm(..).then(action)`, and
  `button(..).action(action)` that disables itself and shows a spinner while the action runs.
- **Effort:** S
- **Breaking change:** no

### CON-05 Open item from a consumer that could not be re-checked: symbol glyphs

- **Category:** unverified
- **Severity:** low
- **Evidence:** FGraph's only open request (D3, written against 0.0.12/0.0.13): `◀ ▶ ▸ ▾ ← →`
  rendered as boxes, so FGraph uses words and `›`. Since then the web build registers two symbol
  subset fonts (`text.rs:97-104`, `web.rs:189`; changelog 0.0.38 "symbol fonts on the web"). On
  the desktop the harness uses system fonts, so the result depends on the machine.
- **How to verify:** render `text("◀ ▶ ▸ ▾ ← →")` in the harness with system fonts disabled and
  in the web build.
- **Proposed fix:** if it passes, tell FGraph; register the symbol fonts on every platform as the
  last fallback so the result does not depend on installed fonts (5 KB).
- **Effort:** S
- **Breaking change:** no

## Process observations (no finding IDs)

- The consumers' notes files are stale relative to the code: FGraph's three `DELTAUI_*.md` files
  describe 0.0.12 to 0.0.14 and the launcher's limits file 0.0.24, while both projects are on
  0.0.37/0.0.38. The files were the input channel; nothing closes the loop after a release
  (API-08 proposes migration notes).
- 38 releases in about four weeks, each adopted by hand in five repositories ("Update deltaui to
  0.0.35", "… 0.0.37"). The planned breaking releases (roadmap phase 3) should come with a
  script or codemod per rename; the `fill_width` clean-up shows that this was already done once.
