# deltaui in use: survey of the projects that depend on it

Stand: 2026-11-14, deltaui 0.0.34. Breaking changes are allowed for everything below.

Sources: the projects' own notes (`DELTAUI_*.md`, `PLAN.md`), commit history, and a code search
for comments, helper modules and duplicated code. Nothing here was run on a device; "found" means
read in the code.

## 1. The projects

| Project | Path | deltaui | Size | Targets | What it is |
|---|---|---|---|---|---|
| Cyberpunk Launcher | `Projekte/AndroidLauncherCyberpunk` | 0.0.34 | 7.6k lines Rust + Java | Android | Home-screen app, heavy Android integration |
| AIThingy | `Projekte/AIThingy` | 0.0.30 | `crates/ui` 5k lines | desktop, web, Android | Chat client with E2E-encrypted sync, markdown, MCP |
| BuddyBox | `Projekte/BuddyBox` | **0.0.23** | `crates/ui` 9k lines | web, Android | Inventory app with ~25 screens, forms, tables, router |
| FGraph (frontend-deltaui) | `Projekte/FGraph/FGraph/frontend-deltaui` | **0.0.14** | 6.6k lines | desktop, web | Forensic case browser: node editor, tree, list, forms |
| rca-gui | `Arbeit/rca/crates/rca-gui` | **0.0.14** (pinned `=0.0.14`) | 4.5k lines | desktop | Certificate authority GUI (XCA replacement) |
| "LLMRouter" | not found | | | | There is no project of that name under `Projekte` or `Dokumente`, and none of the other `Cargo.lock` files mention deltaui. `rca-gui` is the fifth consumer instead. If LLMRouter lives somewhere else, tell me the path. |

**Consequence of the old pins.** Three of five projects are 10 to 20 releases behind. Several
things they work around or file as "missing" were already delivered later (see section 3). That
is a finding in itself: nothing tells a consumer what changed or what it can now delete.

## 2. What worked well

- The documented request loop from FGraph works: FGraph's `DELTAUI_GAPS.md` lists about 20
  requests since 0.0.12 (viewport control, in-place node updates, edge labels, `arrange_with`,
  `auto_fit`, `schema_form`, `max_height`, `tag_input_with`, `tree_async`, `monospace_font`,
  `Styled`, `Harness::double_click_at`) that were all delivered.
- The headless `Harness` is used by every project for UI tests (AIThingy drives the UI against a
  real server; FGraph writes screenshots).
- `ui!`, `persisted`, `i18n::t`, `resource`/`action`, `confirm(..).danger().await`, `toast`,
  `modal` are used everywhere and nobody reimplemented them.
- Both Android apps dropped their workarounds on upgrade (BuddyBox commit "Update deltaui to
  0.0.3 and drop the Android workarounds").

## 3. Findings

Each finding has an ID (`C` = consumer survey) that the plan refers to. "Evidence" says where it
was seen.

### 3.1 The same helper layer is written again in every app (largest finding)

**C1. Button variants, pills, section cards, dialog card, empty/loading/error states.**
AIThingy `crates/ui/src/kit.rs` (213 lines) and BuddyBox `crates/ui/src/kit/*` (about 1,000 lines)
define almost the same functions with the same bodies: `muted`, `caption`, `heading`,
`primary_button`, `secondary_button`, `danger_button`, `icon_button`, `section`, `status_pill`,
`loading_row`, `dialog_card`, `compact()`, `error_toast`, `copy_button`. The launcher and FGraph
have smaller versions. A "primary button" is `button(..).style(|s| s.background(theme().accent)
.color(theme().on_accent).border_color(..).hovered(..).pressed(..))` at every call site that
wants one. deltaui has `theme().accent` but no `button(..).primary()`, `.danger()`, `.ghost()`.
Evidence: AIThingy `kit.rs:33-92`, BuddyBox `kit/parts.rs:39-150`.

**C2. Dialog box sizing.** `dialog_card` is written three times (AIThingy, BuddyBox, rca with a
fixed `BODY_WIDTH = 740`). All compute `(window.width - 32).clamp(280, 460|520)`, wrap the body in
`scroll(..).max_height(window.height * 0.5)` and put a button row at the bottom. `modal(open,
content)` gives the overlay but not the box. AIThingy moves the buttons next to the title on
phones so the soft keyboard cannot cover them, which every dialog on a phone needs.
Evidence: AIThingy `kit.rs:131-165`, BuddyBox `kit/parts.rs:282`, rca `form.rs:15`.

**C3. Responsive width.** `use_window().size().width < 760.0` as `compact()` exists twice;
`(use_window().size().width - N).clamp(a, b)` appears about 25 times across the apps. There is
no breakpoint API and no "max width, shrink to the window" style property. Evidence: AIThingy 10
hits, BuddyBox 10, launcher 5.

**C4. `fill_width` everywhere.** `fill_width` appears 112 times in AIThingy's UI, 229 in
BuddyBox, 104 in FGraph, 68 in rca, 61 in the launcher. In nearly every case it is on a column,
row, card, or text that should simply stretch. Containers default to shrink-to-content, so the
common case needs the long form, and forgetting it produces a narrow column that is hard to
diagnose. This is an ergonomics problem of the defaults, not of any single call site.

**C5. "Show if Some".** `maybe(source, build)` is defined in AIThingy, plus six places that write
`dynamic(.., |v| match v { Some(..) => .., None => spacer().style(|s| s.size(0.0, 0.0)).into_any() })`.
`show(when, then)` exists, but only for `bool`. Evidence: AIThingy `kit.rs:201`, `share.rs:149`,
`chat.rs:750,800`, `settings.rs:569`.

**C6. Language choice.** AIThingy `i18n.rs` and BuddyBox `i18n.rs` are the same 30 lines:
register the `en` and `de` catalogs, `persisted("..language", "auto")`, an effect mapping `auto`
to `system_locale()` (reduced to `de`/`en`), `set_locale`. deltaui has the parts but not the
whole.

**C7. Feedback for async actions.** BuddyBox `feedback(action, success_key, on_ok)` (success toast
on `Ok`, localized error toast on `Err`) and `confirm_then(title, detail, label, then)`.
AIThingy has `error_toast`. `action` has no built-in toast hook.

**C8. Markdown with code fences and syntax highlighting.** AIThingy splits message text at
fences itself (`rich.rs split`), draws code blocks, adds a copy button and a switch to the source
for SVG, and uses `arborium` for highlighting (`ts.rs`, 123 lines). `selectable_markdown` exists
but has no code-block or highlighter hook, so the app cannot place its own widget inside the
flow. Streaming (an unclosed fence at the end) is handled by hand.

**C9. Icons as SVG string constants.** BuddyBox `icons.rs` and AIThingy `icons.rs` paste Lucide
`<svg>` strings into `const`s. `Icon::svg(&'static str)` works, but there is no icon set, so
every project copies path data.

### 3.2 Platform and runtime

**C10. No async I/O story: every app builds its own network runtime.**
deltaui's executor has no reactor, so `reqwest` panics ("there is no reactor running"). AIThingy
`rt.rs` starts a 2-thread tokio runtime with `bg` and `bg_stream`, BuddyBox `session.rs` starts a
one-thread runtime plus a job queue and has a regression test for exactly that panic, FGraph
`transport.rs` uses `ehttp` (ureq on native, `fetch` on web), and AIThingy's Android sign-in had
to be fixed with "exchange the code on the network runtime" (commit 223e1e0). rca uses
`std::thread` plus `mpsc` plus a 40 ms polling loop in `spawn_local` to bring results back into
the UI. FGraph also records timing-sensitive panics that came from this order (see 3.3).
Evidence: AIThingy `rt.rs`, BuddyBox `session.rs:72-110`, rca `lib.rs:133-145`.

**C11. Android: app data dir.** AIThingy `app.rs` and BuddyBox `lib.rs` both contain about 25
lines of raw JNI (`getFilesDir().getPath()`) before `deltaui::android::init`, to find the app's
private directory. They also use it as `BUDDYBOX_DATA_DIR` via `set_var`. The new `android-jni`
feature can do the call, but there is no `app_data_dir()` that works the same on every platform
(and the apps need it before `init`).

**C12. `open_url` on Android.** `deltaui::open_url` shells out to `xdg-open`/`open::that`, which
does not exist on Android; AIThingy wrote its own `open_in_browser` over an intent (commit
1f6f1c3). The function silently logs a warning instead.

**C13. Camera/QR scanning.** BuddyBox has a 148-line `scanner.rs` using web `BarcodeDetector`
through `wasm-bindgen` plus a DOM overlay; AIThingy lists "QR scanning (camera)" as open on
Android and shows QR codes via SVG (`qr.rs`). No camera widget exists; every app that scans will
write a platform-specific path.

**C14. Glyph coverage (FGraph D3).** `◀ ▶ ▸ ▾ ← →` rendered as boxes in 0.0.12 and was never
re-checked. FGraph uses words and `›` instead. Not verified against 0.0.34.

**C15. Incoming links on Android.** Handled in 0.0.26 (own-scheme links arrive as urls); nothing
to do except confirm the docs say so.

### 3.3 Reactive runtime and widget panics

**C16. Two panics, both fixed in 0.0.14** (FGraph `DELTAUI_BUGS.md`): `RefCell already borrowed`
when an effect writes a signal it reads, and `remove_child: child not found` when one widget is
edited twice in one pass. FGraph removed its workarounds. What remains: a residual
`Flex … cannot find child … children_ids()` panic about 1 in 4 runs with the old workarounds
still in. It is unexplained and has no minimal repro. The first bug also showed that the failure
message was a bare `RefCell` panic with no hint of the cause.

**C17. Effects that write signals.** rca and FGraph both have `effect(move || open.set(dlg.get()
!= Dlg::None))` patterns for mirroring one signal into another (rca `lib.rs:122-128`). That is
what a derived signal/memo is for; rca does not use one, which suggests the API for it is not
obvious or `Signal` cannot express it.

### 3.4 Upgrades and docs

**C18. Stale knowledge in the apps' own docs.** BuddyBox `PLAN.md` still says "deltaui has no
router" and implements one (`router.rs`, 364 lines), though deltaui has `router.rs` (history,
`Route` trait, hash mode). BuddyBox is pinned at 0.0.23. rca pins `=0.0.14`.

**C19. No migration notes.** `CHANGELOG.md` lists additions, but there is nothing that says
"if you wrote X yourself, you can now delete it" and nothing for breaking changes (none were
needed until now, so none were written).

**C20. The three open launcher items** from `DELTAUI_LIMITS.md` are (L34/L35/L40) deliberately
kept in the launcher. They need no action.

### 3.5 Smaller things

- **C21. Missing auto-scroll** to the newest message (AIThingy "Still open"): needs a "stick to
  bottom while content grows" mode on `scroll`.
- **C22. Dialog buttons and the keyboard on phones** (see C2).
- **C23. `Signal<Option<T>>` forms.** BuddyBox needed `required`, `money_ok`, `date_required`
  validators as closures returning `Validation`; those three are generic enough that deltaui's
  `form` could take them as built-ins (`required`, `number`, `date`). Not verified whether the
  current `form` already has them.
- **C24. Table/list state.** FGraph wrote its own paged, sortable, resizable list view over
  `table` (`listview.rs`, 210 lines plus `SearchModel`); BuddyBox's lists are 500+ lines each.
  Paging, sorting by header and column resizing are things a data app always needs.
- **C25. Dependency form.** All three tools that use features (`node-editor`, `schema-form`,
  `testing`) enable them separately per crate (`workspace = true` plus features), which works but
  is easy to get wrong (this bit us in clippy for `node_editor_api` earlier).

## 4. Plan

Order is by how many projects benefit and how much code it deletes. Version bumps are 0.0.x
breaking where needed; each step ends with the apps' helper code deleted, not just deltaui
gaining an API.

### Phase 0: upgrade the consumers first (no deltaui change)

1. Bump FGraph, rca (0.0.14), BuddyBox (0.0.23), AIThingy (0.0.30) to 0.0.34. Fix what breaks.
   This shows which workarounds are already dead (BuddyBox router, FGraph D3, AIThingy
   `maybe`/`files_dir` candidates) and gives an honest baseline for the rest of the plan.
2. Update the apps' notes (BuddyBox `PLAN.md` router line, FGraph request lists).

### Phase 1: a component layer in deltaui ("kit")  (C1, C2, C5, C9, C22)

Goal: delete `kit.rs` in AIThingy and most of BuddyBox's `kit/parts.rs`.

- Button variants: `button(..).primary()`, `.danger()`, `.ghost()` (borderless icon variant),
  plus `icon_button(Icon, label)` and `round_button`. Variants read the theme at paint time, so
  theme switches work.
- `dialog(title).body(..).footer(..)`: the box with the width clamp, the `max_height` scroll
  body, and the footer-next-to-title layout on compact windows. `modal(open, ..)` stays as the
  low-level form. Breaking: `confirm(..)` is rebuilt on top of it.
- `section(title, actions, body)`, `status_pill(label, color)`, `empty_state(icon, title, hint,
  action)`, `loading_row(label)`: small, theme-driven.
- Typography helpers as a `Text` extension: `.muted()`, `.caption()`, `.heading()`, `.title()`.
- `show_some(source, build)` (Option-aware `show`) and an `else` branch for `show`.
- A bundled icon set (a Lucide subset as an `Icon::lucide("name")` or a typed enum behind a
  feature) so apps stop pasting path data.

### Phase 2: layout defaults and responsiveness  (C3, C4)

This is the one breaking change that matters most; decide it deliberately.

- Decide the default width of block containers: **`column`, `card`, `text(.wrap())` stretch in a
  column unless told `.shrink()`**, like CSS blocks. Today the opposite is true and 600+ call
  sites say `fill_width`. Needs a migration pass over the gallery and tests; keep `fill_width()`
  as a no-op alias for one release.
- `use_window().breakpoint()` / `is_compact()` (single threshold, themable, reactive), and a
  `max_width(n)` style that shrinks to the window (replaces the `.clamp()` blocks).

### Phase 3: async and platform  (C10, C11, C12, C13, C14)

- **`net` feature**: a tiny HTTP client on `ehttp` (ureq native, fetch web) with `get/post`,
  streaming (SSE, chunked) and cancellation, returning futures that work on deltaui's executor
  with no reactor. For apps that need a full `reqwest`/tokio: `deltaui::runtime::background()`
  that owns one shared runtime and offers `bg(fut)` and `bg_stream`. One of the two replaces
  `rt.rs`, `session.rs`, `transport.rs` and the polling loop in rca.
- `unblock`/channel bridge for plain threads: `ui_channel::<T>()` returns a `Sender` for
  worker threads and wakes the UI, replacing rca's 40 ms poll.
- `deltaui::dirs::{data, cache, config}()` working on every platform, available before
  `android::init` (uses the activity path directly).
- `open_url` on Android through an intent (the `android-jni` layer is there now); `share_text`
  and `share_file` while at it.
- Camera: `android-camera`/`web-camera` behind one `scan_code()` future (QR, Code128), using
  CameraX on Android and `BarcodeDetector` on the web, with the zxing fallback BuddyBox
  already needs. Large, so after the rest.
- Verify glyph coverage on 0.0.34 and either bundle arrows/triangles or document the set.

### Phase 4: text and data widgets  (C8, C21, C23, C24)

- `markdown` with hooks: `.code_block(|lang, code| view)` for the app's own block widget, and an
  optional `highlight` feature (tree-sitter via `arborium`, which AIThingy proved builds for wasm
  and Android). Streaming-safe: an unclosed fence at the end renders as code.
- `scroll(..).stick_to_bottom()`: keep the end in view while content grows, release when the
  user scrolls up.
- `table` gains optional paging, sort-by-header and column resize built in (FGraph's
  `listview.rs` as the model).
- Form validators `required`, `number`, `date`, `email` returning `Validation`, if not already
  present.

### Phase 5: reactive ergonomics and robustness  (C16, C17, C18, C19)

- `memo(|| ..)`/derived signals documented with the "mirror one signal into another" case, since
  two apps use `effect` + `set`. Debug builds log "effect writes a signal it also reads" instead
  of a bare panic.
- Find and fix the residual `Flex … children_ids()` panic: add the stress test FGraph suggested
  (alternate tree-root changes with selection changes, queue two edits of one `dynamic` in a
  frame) to `crates/deltaui/tests`.
- Language helper: `i18n::init_with_user_choice(&[("en", EN), ("de", DE)], "app.language")`
  returning the `Signal<String>`; replaces both `i18n.rs` copies.
- `action(..).toast(success_key)` hook so errors and successes show a toast without a wrapper.

### Phase 6: process

- `MIGRATION.md`: for each release, "breaking" and "you can now delete: ..." sections. Start
  with 0.0.14 to 0.0.34, written from this survey.
- A `deltaui = { features = [...] }` snippet per app type in the README (desktop app, web app,
  Android app), so the dependency form (C25) is copied, not rediscovered.
- Each consumer keeps its request list; deltaui's CHANGELOG names the file/project that asked.

## 5. Suggested order and size

| Step | Effect | Size |
|---|---|---|
| Phase 0 (bumps) | Baseline, find dead workarounds | small, 4 apps |
| Phase 1 (kit) | Deletes about 1,200 lines of app helpers | medium |
| Phase 3 net/runtime | Removes 3 hand-built runtimes, fixes a class of Android sign-in bugs | medium |
| Phase 2 layout default | Removes about 600 `fill_width`, highest risk | medium, breaking |
| Phase 5 reactive | Fewer opaque panics | small to medium |
| Phase 4 text/data | Markdown/table, mostly for AIThingy and FGraph | medium to large |
| Phase 3 camera | One cross-platform scanner | large |

Recommended start: Phase 0, then Phase 1 and the runtime part of Phase 3. Phase 2 is the biggest
decision (changing a default); I would take it before 0.1 so that migration is paid once.

## 6. Status (2026-11-14)

Done in deltaui (unreleased, commit `23d92c0`), with tests (477 pass):
- Phase 1: button variants, `icon_button`, `muted`/`caption`/`heading`/`title`, `section`, `status_pill`, `loading_row`, `empty_state`, `dialog_card`, `show_some` (C1, C2, C5, C22). Not done: a bundled icon set (C9), `Styled` typography methods.
- Phase 2: `max_width`/`min_width`, `is_compact` (C3). **Not done: the default width of containers (C4).** It changes the layout of every app and needs a decision, see section 4.
- Phase 3: `ui_channel`, `dirs`, `open_url` on Android, features `net` and `background` (C10, C11, C12). **Not done: camera/QR scanning (C13)**; glyph coverage (C14) was not re-checked.

Apps moved to the new API (with a temporary `[patch.crates-io]` path to this repository, until the release): AIThingy (0.0.30), BuddyBox (0.0.23), FGraph (0.0.14), rca-gui (0.0.14). The launcher needed no change. Each app lost its copy of the helpers it had (`kit`, the HTTP/tokio bridges, the raw JNI for the data directory and the browser). Checked: native build, clippy of the changed crates, tests that run without a server, wasm build (AIThingy, BuddyBox, FGraph), Android build (AIThingy, BuddyBox). Not checked: FGraph's `tests/screens.rs` (needs a running engine), Android on a device.

Update (2026-11-14, after 0.0.35):
- Released as deltaui 0.0.35, including the container default width (C4): containers in a column are as wide as the column, `shrink_width()` opts out. Apps moved to the published 0.0.35.
- Redundant `fill_width` calls removed where it is provably safe. Method: with feature `testing`, `DELTAUI_FILL_REPORT=<file>` records for each `fill_width` call site (via `#[track_caller]`) whether the new default already applied at layout time; only sites that were seen redundant and never needed are removed. `DELTAUI_SHOT_DIR=<dir>` saves the last frame of each harness as PNG, to compare before and after.
- Result: AIThingy 52 (plus 3 static), BuddyBox about 10, launcher 26, rca-gui 11, gallery and deltaui 7 + 25. Screenshots before and after are pixel-identical, except the launcher (3 images differ by 2-4 px strips that also differ between two identical runs, from animations) and two deltaui scrollbar-fade images (same). FGraph: nothing removed, its screens need a running engine, so no call site was observed.
- Sites no test renders stay as they are (about 60% of the calls).
- Phase 5 (C16-C18, unreleased): `memo` docs, debug hint for effects that write what they read, `i18n::init_with_user_choice`, `action(..).toast(..)`, stress test (the residual `children_ids()` panic did not reproduce; the test stays as a guard). C19 (`MIGRATION.md`) belongs to phase 6.
- C13 (unreleased): features `qr` and `camera` (`camera::scan_code()`); Android (NDK Camera2) tried on a device, web compiled only, desktop not yet.
- C9 (unreleased): feature `icons`, about 200 Lucide icons (`deltaui::icons`); the apps still use their own copies.
- Phase 4 (unreleased): `markdown(..).code_block(..)` and feature `highlight` (arborium, as AIThingy uses it), `table(..).page_size(..)`, `stick_to_bottom`, `validate::{number, integer, range, date}`. The survey was out of date in two places: `follow_end` (now also `stick_to_bottom`), sorting by header and column resizing existed already.
- Unreleased after 0.0.37: C14 (the web build bundles the missing arrows, triangles and check marks; the other platforms use system fonts), `text(..).muted()/caption()/heading()/title()/danger()/success()/warning()`, the camera on Linux (v4l2; not tried with hardware), and `scripts/remove-redundant-fill.py`, the fill_width cleanup as a tool for the apps.

