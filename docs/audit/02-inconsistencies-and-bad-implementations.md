# 02 Inconsistencies and bad implementations

State: deltaui 0.0.38 (`0cd0cf2`). Paths are relative to `crates/deltaui/src` unless they start
with another directory. "Verified" means reproduced or measured in this audit (logs in
`docs/audit/scratch/logs`); "read" means established from the source only; "hypothesis" is
labelled as such with a way to check it.

Goals referenced: G1 feature-complete, G2 cross-platform, G3 built for applications, G4 reactive,
G5 performant, G6 beautiful, G7 easy to use.

---

## INC-01 The Android event loop can spin at 100% CPU, and reads the insets through JNI on every iteration

- **Category:** bug, platform (Android)
- **Severity:** high
- **Evidence (verified on a OnePlus 9 Pro, Android 14):**
  - The 0.0.38 gallery built with `android/build.sh --release --bench` uses 100% of one core on
    the `android_main` thread from a fresh start, untouched, on the Counter page, while only about
    2 frames per second are presented (`/proc/<pid>/stat` over 5 s; `dumpsys SurfaceFlinger
    --latency`: 6 frames in 3 s).
  - A `simpleperf` sample of that process (profile build) shows 98.7% in `android_main` →
    `winit … poll_events_with_timeout` → the `run_app` closure, with about 90% of the time inside
    `deltaui::android::system_insets` (JNI `GetMethodID`, `FindClass`, `GetFieldID`, signature
    parsing). `ALooper_pollOnce` returns immediately.
  - The same commit built **without** `--bench` idles at 0 to 1% (4% with a blinking caret). Two
    attempts to trigger the spin there (a swipe, fast typing, then only the caret blinking) did
    not reproduce it.
- **Cause, part 1 (read):** `report_android_insets(self)` runs in every `about_to_wait`
  (`desktop.rs:700`), and `system_insets` does about ten reflective JNI calls with string lookups
  each time (`android.rs:84-150`). This is paid on every loop iteration, also during scrolling.
- **Cause, part 2 (hypothesis from reading, consistent with the measurements):** the refresh-rate
  logic in `desktop.rs:707-721` only ever moves `WaitUntil` *earlier* (`until > deadline`). While
  the high refresh rate is on, each new frame moves the deadline *later* (`refresh.rs:56-58`), so
  the stored instant becomes one in the past and winit polls with a zero timeout
  (`deltaui-forks/winit/src/platform_impl/android/mod.rs:706-714`). `RefreshGovernor::idle` only
  ends this when no frame came for 600 ms (`refresh.rs:44-53`); anything that redraws more often
  than that after a burst (the bench build's page does) keeps the loop spinning for good.
  To confirm: log `event_loop.control_flow()` and the governor state in `about_to_wait` in the
  bench build.
- **Impact:** G5, G2. Battery drain and heat on a tier-1 platform; the existing baseline already
  shows 87 to 113% CPU load while swiping (`perf/baselines/android.json`).
- **Proposed fix:** set `WaitUntil(deadline)` whenever the deadline differs (not only when it is
  earlier), and drop to `Wait` as soon as the governor is not high. Read the insets only on
  `Resized`, `Focused`, configuration changes and IME visibility changes, and cache the JNI
  method ids. Add an Android idle-CPU gate to `scripts/perf.py`.
- **Effort:** S
- **Breaking change:** no

## INC-02 `window()` does nothing on the web and on Android, while its documentation promises a floating panel

- **Category:** regression, platform
- **Severity:** medium
- **Evidence (read):** `window.rs:664-675`: the `wasm32`/`android` version of `window()` discards
  its arguments (`let _ = (open, options, content);`) and returns `empty()`, with the comment
  "Needs the modal; ported with the overlays." The doc comment above says the window "is shown as
  a floating panel with a title bar and a close button". README lists `multi_window` without a
  platform note.
- **Impact:** G2, G1. An app that opens a settings or detail window works on the desktop and shows
  nothing on two tier-1 platforms, without an error.
- **Proposed fix:** implement the panel on top of `modal`/layers (title bar, close button, Back
  closes it), or until then log a warning once and document the gap.
- **Effort:** M
- **Breaking change:** no

## INC-03 `WindowHandle::is_maximized()` is never updated on a real window

- **Category:** bug
- **Severity:** medium
- **Evidence (verified by the compiler, then read):** a release build without the `testing`
  feature warns `method report_maximized is never used` (`window.rs:437`,
  `scratch/logs/win-build.log`). The only caller is the test harness (`testing.rs:205`);
  `desktop.rs` handles `Resized`, `Moved`, `Focused` but never reports the maximized state.
- **Impact:** G3. Apps that persist window state or show a restore button read a stale value.
- **Proposed fix:** call `report_maximized(window.is_maximized())` on `Resized` in `desktop.rs`.
- **Effort:** S
- **Breaking change:** no

## INC-04 Event handlers run without an owner: `use_window()` panics inside `on_click`

- **Category:** fragile design, API trap
- **Severity:** medium
- **Evidence (verified):** `scratch/bench/src/bin/verify.rs`, case `handler`: a button whose
  `on_click` calls `use_window().size()` panics with "use_window() must be called inside a
  window's component tree" (`scratch/logs/verify.txt`). Handlers are run from `input::run`
  (`input.rs:22-26`, `:922-933`) with no owner set, so `use_context` finds nothing
  (`window.rs:448-452`). The library itself works around it in three places with a "best guess"
  (`window.rs:499-508`, `:579-589`, `input.rs:1061-1067`); `DISPATCHING` is set for pointer events
  only, not for keys or the wheel (`input.rs:930-932` vs `:946-1035`).
- **Impact:** G7, G3. `use_window`, `use_context`, `expect_context`, `provide_context`,
  `on_cleanup`, `spawn_local` behave differently in a handler than in the component body; the
  failure is a panic at click time. Consumers capture everything up front (71 to 105
  `get_untracked` and many captured handles per project, see `08`).
- **Proposed fix:** remember the owner that was current when a handler was attached (one `Owner`
  per node, set in `interact`/`on_click`) and run the handler inside it. That makes context,
  cleanup and task ownership work the same everywhere and removes the three workarounds.
- **Effort:** M
- **Breaking change:** no (behaviour becomes more permissive)

## INC-05 A screen reader's "set value" appends to a text field instead of replacing its text

- **Category:** bug, accessibility
- **Severity:** medium
- **Evidence (verified):** `verify.rs`, case `setvalue`: `Action::SetValue("xyz")` on a field
  holding "abc" leaves "abcxyz". `a11y.rs:237-242` focuses the node and calls
  `input::commit_text`, which inserts at the caret.
- **Impact:** G3 (accessibility). Dictation, password managers and UI automation that set a value
  corrupt the field.
- **Proposed fix:** select all, then insert (or give the editor a `set_text` handler and call it).
- **Effort:** S
- **Breaking change:** no

## INC-06 `for_each` with duplicate keys silently shows stale rows

- **Category:** bug, missing diagnostics
- **Severity:** medium
- **Evidence (verified):** `verify.rs`, case `dupkeys`: a list `[1, 1, 2]` updated to `[1]` still
  shows two "item 1" rows. The diff keeps rows by a `HashSet` of keys (`control.rs:397-406`), so
  every row with a kept key survives. The doc says "Keys must be unique" (`control.rs:268`), but
  nothing checks it.
- **Impact:** G7. A wrong key function (an index that repeats, a non-unique name) produces a UI
  that is silently out of sync with the data.
- **Proposed fix:** in debug builds, detect duplicates while building `new_keys` and panic or log
  with the caller's location (`#[track_caller]` on `for_each`); in release, fall back to
  positional matching for duplicates.
- **Effort:** S
- **Breaking change:** no

## INC-07 Nodes that are built but never mounted are never freed

- **Category:** resource leak, fragile design
- **Severity:** medium
- **Evidence (verified):** `scratch/bench`, case `leaks`: building 1000 small views and dropping
  the `Element`s grows the tree from 803 to 4803 nodes; 4000 remain after the window is closed.
  `Element` is a `Copy` id without ownership (`view.rs:34-37`); nodes die only through
  `remove_subtree` on a mounted parent (`tree.rs:525-536`). Swapping a mounted `dynamic` page 3200
  times does **not** leak (nodes and heap stay constant, case `growth`).
- **Where it can happen inside the library (read):** `dynamic`'s update returns early when the
  anchor is gone, after the new element was built (`control.rs:197-198`); a `Fragment` that is
  never inserted; any widget that builds a child and then decides not to use it.
- **Impact:** G5, G3. Long-running apps can accumulate nodes, with their styles (about 3 KB each)
  and effects.
- **Proposed fix:** register `on_cleanup(remove_subtree(id))` for a node's root when it is created
  under an owner, or (cheaper) sweep parentless non-root nodes when their creating owner is
  disposed. Add a debug counter of detached nodes to `Stats`.
- **Effort:** M
- **Breaking change:** no

## INC-08 Renderer failures abort or go unnoticed instead of falling back

- **Category:** robustness
- **Severity:** medium
- **Evidence:**
  - Verified (Wine only): the Windows gallery panics during startup inside
    `Device::create_render_pipeline` ("Filter Pipeline … FXC D3DCompile error")
    (`scratch/logs/wine.log`). With `DELTAUI_RENDERER=cpu` or `WGPU_BACKEND=vulkan` the same binary
    runs (`wine-cpu.log`, `wine-vk.log`). The CPU fallback in `Backend::new` (`gpu.rs:483-492`) is
    only taken when `Gpu::new` returns `None`; an error raised by wgpu while the renderer creates
    its pipelines (`gpu.rs:80-85`) is a panic.
  - Read: a failed frame only prints `deltaui: render failed` every frame (`desktop.rs:526-528`);
    there is no switch to the CPU renderer. A surface error drops the frame and reconfigures
    without requesting another redraw (`gpu.rs:353-358`), so the window can stay stale until the
    next event (hypothesis; check by forcing `Outdated` with a resize storm).
  - Read: `event_loop.create_window(attrs).expect("window")` (`desktop.rs:1013`).
- **Impact:** G2, G3. On machines with old or virtual GPUs the app does not start although a
  working renderer is compiled in.
- **Proposed fix:** create the renderer inside a wgpu error scope (`push_error_scope` /
  `on_uncaptured_error`) and return `None` on failure; after N failed frames, replace the backend
  with `Cpu`; request a redraw after a surface reconfigure; return `Error` from `App::run` when no
  window can be created.
- **Effort:** M
- **Breaking change:** no

## INC-09 Writing the bound signal of a text field from outside moves the caret to the end and resets the scroll

- **Category:** bad implementation
- **Severity:** medium
- **Evidence (verified):** `verify.rs`, case `editing`: with the caret after the first character,
  the app replaces the value by its upper-case form; the next typed character lands at the end
  ("AHELLOB"). `Ed::set_text` always calls `move_to_text_end()` and zeroes the scroll
  (`widgets/editor.rs:185-198`), and the value effect calls it whenever the signal differs from the
  editor's text (`widgets/editor.rs:524-534`).
- **Impact:** G7, G3. Input masks, normalisation (trim, upper-case, number formatting) and
  collaborative updates are not possible without the caret jumping.
- **Proposed fix:** keep the selection when the new text allows it (clamp the byte offsets to
  character boundaries; keep the offset from the end when the change is before the caret), and
  only reset the scroll when the caret would leave the view.
- **Effort:** S
- **Breaking change:** no

---

## Low-severity findings

| ID | Title | Category | Evidence | Impact | Proposed fix | Effort | Breaking |
|---|---|---|---|---|---|---|---|
| INC-10 | Leftovers of the Masonry port | dead code, stale docs | 16 comments still describe Masonry (`theme.rs:1`, `clipboard.rs:42-44,115,126`, `web_a11y.rs:1`, `haptics.rs:26`, …); `forward_x11_to_wayland` has no caller (`clipboard.rs:48,128`); 66 `allow(dead_code)`/`allow(unused…)`; `docs/forks.md` documents five `deltaui_masonry*` crates that `Cargo.lock` no longer contains | G7 (misleads contributors) | Delete, and turn the `allow`s into real removals | S | no |
| INC-11 | Warnings only visible outside CI's configuration | CI gap | A release build without `testing` emits 4 warnings (`desktop.rs:422` unused `request`, `widgets/controls.rs:80` `animating`, `window.rs:229` `has_pending_ops`, `window.rs:437`) and one in `deltaui_reactive` (`runtime.rs:65` `warned`); CI lints only with `--features testing,…` (`.woodpecker/ci.yaml:37`) | G2 | Add a clippy step with default features, and `-D warnings` to the wasm and Windows checks | S | no |
| INC-12 | Values that bypass the theme | inconsistency | Scroll-bar thumb is a fixed grey (`paint.rs:216`) while the text area's bar uses the theme (`widgets/editor.rs:421`); a `for_each` container gets `gap(8.0)` (`control.rs:356`) while rows and columns use the theme's gap (`tree.rs:668-674`); wheel line = 48 px, page = 400 px (`desktop.rs:955-960`); line height `size * 1.35` for caret maths (`widgets/editor.rs:269`) while Parley uses the font's own | G6 | Theme tokens for scroll bars and scroll step; use `stack_gap` in `into_container`; ask Parley for the line height | S | no |
| INC-13 | Frame-stats line reports constants | misleading diagnostics | `desktop.rs:547` prints `acquire 0.00 … present 0.00, gpu wait 0.00` literally and "deltaui gpu:" also for the CPU renderer (`scratch/logs/wine-cpu.log`) | G5 (measuring) | Print the backend name and only what is measured | S | no |
| INC-14 | `ui!` knows wrapping modifiers from a hand-kept list | fragile | `LATE` in `crates/macros/src/ui.rs:28-47` lacks `keep_focus`, `accessible_name` and `flex_equal`, which wrap the view just like the listed ones (`view.rs:217,228,271`); written before a widget method they change the type and the method no longer resolves | G7 | Generate the list from `ViewExt` (a shared macro), or a test that compares both | S | no |
| INC-15 | Pointer state is per tree or per window, not per pointer | fragile (multi-touch) | `press_target`, `bar_drag`, `touch_scroll` are single slots on `Tree` (`tree.rs:291-295`); a second `Down` clears the first pointer's capture (`input.rs:652`). Effect on two-finger use is a hypothesis: check with `Harness::touch_down(1,…)`, `touch_down(2,…)` on two sliders | G3 (touch) | Key capture and press state by pointer id | M | no |
| INC-16 | Any change redraws every window | unnecessary work | `tree.dirty` is one flag for all windows (`tree.rs:299`); `pump` requests a redraw on each window (`desktop.rs:449-456`) | G4 | Dirty flag per window (set from `window_of` on invalidation, or at layout/scene level) | S | no |
| INC-17 | Panics on recoverable conditions | robustness | `background.rs:46` panics the UI thread when a background task fails; `view.rs:573` panics when a single-child widget gets several children; reading or writing a disposed signal panics with "signal was disposed" and no location (`verify.txt`); 10,000 nested containers overflow the stack (2,000 are fine) | G3, G7 | Return errors where possible; `#[track_caller]` plus the creation site in the disposed-signal message | S | no |
| INC-18 | The harness runs on the wall clock | slow tests | `Harness::animate` sleeps for real (`testing.rs:849-860`); several test binaries take 1 to 6 s for a handful of tests (`scratch/logs/test.log`) | G7 | A virtual clock in `deltaui_reactive::time` that the harness advances | M | no |
