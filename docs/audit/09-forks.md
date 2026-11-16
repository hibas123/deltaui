# 09 Forks

State: 2026-11-14. Read from `/home/fabian/Dokumente/Projekte/deltaui-forks` (git history, the
`PATCHES.md` files, diffs against the upstream base) and from deltaui's `Cargo.lock`. The
existing `docs/forks.md` was not used as a source; where it disagrees with the lock file, that is
noted. No fork was built or tested on its own in this audit.

Your scoping answer for forks was "own the stack", to the depth "replace thin layers too": vendor
the patched crates, write own replacements where a dependency is thin or a poor fit, keep tracking
upstream for the big ones (winit, Vello, wgpu). The recommendations follow that.

## Overview

| Fork directory | Published as (version in `Cargo.lock`) | Based on | Upstream now | Own changes | Used by deltaui 0.0.38 | Recommendation |
|---|---|---|---|---|---|---|
| `winit` | `deltaui_winit` 0.30.16 | winit `v0.30.13` (2026-03-01) | 0.30.13 is the newest 0.30 tag in the clone; 0.31 in beta | 4 Android patches, 248 lines in 5 files | yes (desktop, Android) | keep as a fork, shrink by upstreaming; plan the 0.31 move (FORK-01) |
| `vello` | `deltaui_vello_common` 0.0.8, `deltaui_vello_cpu` 0.0.8, `deltaui_vello_hybrid` 0.0.9 | linebender/vello `6a8d981c`, sparse strips 0.0.7 (2026-03-24) | sparse strips 0.3.0 (2026-10-02), 329 commits ahead | 3 performance patches, 844 lines in 10 files | yes (GPU path) | keep as a fork, rebase, upstream the caches (FORK-02) |
| `imaging` | `deltaui_imaging_vello_hybrid` 0.0.5 | forest-rs/imaging `imaging_vello_hybrid` 0.0.1 (2026-05-22) | 0.0.2, 19 commits ahead | 1,317 lines in 8 files: scene reuse, glyph image cache, image registry, lazy clips, atlas options | yes (GPU path) | own it: move into the deltaui workspace as the renderer backend (FORK-03) |
| `ui-events` | `deltaui_ui_events_winit` 0.3.0 | endoli/ui-events `v0.3.0` | same | none (7 lines of `Cargo.toml` to depend on `deltaui_winit`) | yes (`desktop.rs:10`) | replace with own event translation (FORK-04) |
| `accesskit-android` | `deltaui_accesskit_android` 0.7.5 | `accesskit_android` 0.7.5 (2026-07-14) | 0.9.0 (2026-09-25) | 1 patch, about 100 lines | yes (Android) | upstream the patch, then drop (FORK-05) |
| `accesskit` (branch `publish-winit`) | `deltaui_accesskit_winit` 0.32.2 | `accesskit_winit` 0.32.2 | newer | none (dependency renames only) | yes (Windows, macOS, Android) | replace with direct adapter wiring, as already done on Linux (FORK-05) |
| `xilem` | `deltaui_masonry*` 0.4.3, `deltaui_tree_arena`, `deltaui_include_doc_path` | linebender/xilem `271a27a` | n/a | large (styling properties, passes) | **no**: `Cargo.lock` has no `deltaui_masonry*` or `deltaui_tree_arena` entry | archive (FORK-06) |

Every crate that names winit in its types has to be a fork so that there is one winit in the
graph; that is why two of the forks (`ui-events`, `accesskit_winit`) contain no change of their
own.

---

## FORK-01 winit: four Android patches on an old release line

- **Category:** fork
- **Severity:** medium
- **Purpose and patch summary (read: `winit/PATCHES.md`, `git log v0.30.13..publish`):**
  1. Soft-keyboard text with `android-game-activity`: `InputEvent::TextEvent` becomes
     `WindowEvent::Ime` (preedit for the composing region, commit for growth, synthetic Backspace
     for shrinking, by diffing against what was already reported), plus
     `platform::android::set_ime_context` to give the keyboard the text before the caret.
  2. The keyboard's editor action (`TextAction`) becomes an Enter key press (0.30.14).
  3. `MainEvent::Destroy` exits the loop, and a new activity may create a new loop (0.30.15);
     without it a destroyed background activity hung every later start.
  4. `last_touch_time()`: the `MotionEvent` time of the touch being delivered, for fling
     velocity (0.30.16).
- **Assessment:** all four fix real defects of winit 0.30 on Android and are small. Patch 1 is
  the fragile one: it reconstructs edits from buffer diffs and the keyboard never learns the
  selection, only the preceding text. It worked on the phone in this audit (typing, autocorrect
  "teh" → "the", Backspace; `scratch/shots/android-3.png` to `android-6.png`), but cursor moves
  made by the keyboard (space-bar swipe) and mid-text corrections were not tested. The fork is
  also where INC-01's zero-timeout polling lives (`winit/src/platform_impl/android/mod.rs:699-714`,
  unchanged upstream code).
- **Upstream or own:** patches 2, 3 and 4 are upstream material (small, self-contained).
  Patch 1 depends on `android-activity`'s text-input state, where `PATCHES.md` records a bug
  (a slice from a null pointer for an empty buffer), so part of it belongs there.
- **Impact:** G2 (Android is tier 1 and cannot work without this fork), maintenance: winit 0.31
  changes the application and IME APIs, so the patches have to be redone at that point anyway.
- **Recommendation:** keep the fork (winit is a "big one" to keep tracking). Open upstream PRs
  for 2 to 4 now. For text input, decide with roadmap decision D-1 whether Android gets its own
  thin host on `android-activity` (the library already talks JNI for everything else, and the
  Android path in `desktop.rs` is a growing set of `cfg` blocks): that would remove the hardest
  patch from winit and allow a real `InputConnection` with selection.
- **Effort:** S (PRs), L (own Android host)
- **Breaking change:** no

## FORK-02 vello: three caches on a base that is eight months behind upstream

- **Category:** fork
- **Severity:** medium
- **Purpose and patch summary (read: `vello/PATCHES.md`, `git log 6a8d981c..publish`):**
  1. `ClipContext` remembers the strips of clip paths (keyed by path, transform, fill rule,
     size and the clip below): the encode phase of the benchmark page on a phone went from 7.7 to
     4.2 ms.
  2. A cache of path operations in the strip generator for operations seen in two consecutive
     frames (48 MB cap, 120-frame expiry): encode 3.0 → 0.7 ms on an unchanged 1080p page.
  3. `Renderer::new_with_pipeline_cache` so compiled pipelines survive between runs: renderer
     creation 165 → 15 ms on the phone.
- **Assessment:** these are the patches that make the GPU path fast enough on a phone, and they
  are the reason an unchanged-but-redrawn frame is cheap. They are generic and upstreamable.
  Risk: the base is sparse strips 0.0.7 (2026-03-24); upstream has released 0.3.0 (2026-10-02)
  and is 329 commits ahead, in a part of Vello that changes quickly. Each month makes the rebase
  harder, and upstream fixes (and possibly blur support, which VIS-01 works around) are missed.
  The fork also causes PERF-05: the CPU path uses upstream `vello_cpu` 0.0.7 through
  `imaging_vello_cpu` 0.0.1 while the GPU path uses the fork, so two copies are linked.
- **Recommendation:** keep as a fork and rebase onto upstream 0.3.x as its own roadmap item;
  offer patch 3 upstream first (smallest, no behaviour change), then 1 and 2 with their tests.
  Point the CPU path at the same fork (through FORK-03) to end the duplication. Do not vendor
  Vello into the workspace: it is too large and too active.
- **Effort:** L (rebase), S each (PRs)
- **Breaking change:** no

## FORK-03 imaging_vello_hybrid: the fork is now most of the crate

- **Category:** fork
- **Severity:** medium
- **Purpose and patch summary (read: `imaging/imaging_vello_hybrid/PATCHES.md`):** the adapter
  between the recorded `imaging` scene and `vello_hybrid`. Changes: the native scene and its
  glyph caches are kept between frames; a cache of rasterized glyph images keyed by font, glyph,
  size and quarter-pixel position (text was half the CPU time of a scrolling list on a phone);
  the image registry became a hash map with LRU eviction; clips are applied lazily per draw
  (a fifth of the CPU time of a text list); configurable atlas size, and images larger than the
  atlas are shrunk instead of panicking; pipeline-cache constructor.
- **Assessment:** 1,317 inserted lines against a crate whose upstream is at 0.0.2 with 19 commits
  since the base. The upstream (forest-rs/imaging, versions 0.0.x) is young, and deltaui depends on
  three more of its crates unforked (`imaging`, `imaging_vello_cpu`, `imaging_wgpu`, all 0.0.1).
  This is exactly a "thin layer that is a poor fit": the performance-critical logic (glyph cache,
  lazy clips, scene reuse) is deltaui's, and it is also where VIS-01 (shadow images) and VIS-02
  (device-pixel text) would be implemented.
- **Recommendation:** own it. Move the crate into the deltaui workspace as `deltaui_render` (or a
  module), together with a small CPU counterpart replacing `imaging_vello_cpu`, so both paths use
  the same Vello fork and the same glyph and shadow caches. Keep `imaging`'s recording `Scene`
  and `Painter` as the public drawing API for now (it is in every `canvas` and custom widget
  signature); whether to own that too is decision D-2. Offer the generic parts (LRU registry,
  oversize-image handling) upstream as a courtesy.
- **Effort:** M
- **Breaking change:** no (internal), unless `deltaui::imaging` is replaced (D-2)

## FORK-04 ui-events-winit: a fork without changes

- **Category:** fork
- **Severity:** low
- **Purpose:** only to make `ui-events-winit` depend on `deltaui_winit`
  (`git diff v0.3.0 publish`: 1 file, 7 insertions, 4 deletions).
- **What deltaui uses of it (read):** `WindowEventReducer::reduce` in `desktop.rs:876`, which
  turns winit window events into `ui_events` keyboard and pointer events; deltaui then converts
  those again into its own `PointerEvent` and `Mods` (`desktop.rs:881-966`). Touch time, pinch,
  scroll units and Back are already handled around it by hand.
- **Recommendation:** replace it with a direct translation from winit events in `desktop.rs`
  (about 200 lines), keeping `ui_events::keyboard` types in the public API or re-exporting
  `keyboard-types`. One fork and one published crate fewer, and one conversion layer fewer.
- **Effort:** S
- **Breaking change:** no

## FORK-05 accesskit: one real patch, one re-point, and three adapter generations in one graph

- **Category:** fork
- **Severity:** low
- **Purpose and patch summary (read: `accesskit-android/platforms/android/PATCHES.md`):**
  `accesskit_android` 0.7.5: raising queued events catches panics and clears the pending Java
  exception, and skips the event when no accessibility service is connected; before, a screen
  reader or `uiautomator` disconnecting aborted the app. `accesskit_winit` 0.32.2: no change of
  its own, only dependencies on `deltaui_winit` and `deltaui_accesskit_android`.
- **Assessment:** the Android patch is a plain bug fix that upstream would take. The base is two
  minor versions behind (0.9.0 exists). On Linux deltaui already bypasses `accesskit_winit` and
  drives `accesskit_unix` 0.22 itself (`access.rs`, `crates/deltaui/Cargo.toml` comment: the
  adapter in 0.32 waits for a property that at-spi2-core 2.60 dropped). As a result the lock file
  contains `accesskit` 0.24, `accesskit_unix`, `accesskit_macos`, `accesskit_windows` and two
  versions of `accesskit_consumer`.
- **Recommendation:** upstream the Android patch and update to the release that contains it.
  Extend the Linux approach to all platforms: call `accesskit_windows`, `accesskit_macos` and
  `accesskit_android` directly from `access.rs` (the winit glue is a few hundred lines) and drop
  `deltaui_accesskit_winit`. Both forks disappear.
- **Effort:** M
- **Breaking change:** no

## FORK-06 xilem (Masonry): no longer a dependency, still documented as one

- **Category:** fork, stale documentation
- **Severity:** low
- **Evidence (verified):** `grep -c "deltaui_masonry\|deltaui_tree_arena" Cargo.lock` is 0;
  `crates/deltaui/src/lib.rs:1-2` says "Replaces the Masonry-based `deltaui`"; the layout and
  property types were copied into `layout/`, `properties/`, `paint_util.rs`. `docs/forks.md` still
  lists seven Masonry-derived crates, their publishing order and a rebase procedure.
- **Recommendation:** archive the fork repository, yank nothing (old deltaui versions still
  resolve them), delete the Masonry rows and steps from `docs/forks.md`, and clean the copied
  files of their Masonry-era TODOs (`properties/`, `layout/`, `paint_util.rs`: 9 TODO comments).
- **Effort:** S
- **Breaking change:** no

## Related dependency risk (not forks)

| ID | Title | Category | Severity | Evidence | Impact | Proposed fix | Effort | Breaking |
|---|---|---|---|---|---|---|---|---|
| FORK-07 | Core dependencies at 0.0.x from young projects | supply risk | low | `imaging` 0.0.1, `imaging_vello_cpu` 0.0.1, `imaging_wgpu` 0.0.1 (forest-rs), Vello sparse strips 0.0.7; all on the frame path and in public signatures (`pub use imaging`, `lib.rs:105`) | G2/G5: an upstream redesign forces a port; public API exposes them | FORK-03 narrows it to the recording API; decide D-2 | M | depends on D-2 |
| FORK-08 | Publishing eleven crates in dependency order by hand | process | low | `docs/forks.md` "Publishing order" (six steps); versions of forks are bumped in several repositories per change | slows every fix that touches a fork | After FORK-03 to FORK-06 four published fork crates remain (`deltaui_winit`, three `deltaui_vello_*`); script the order | S | no |
