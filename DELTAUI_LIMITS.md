# deltaui limits found while building the Cyberpunk Launcher

Handover document: each item can be given to someone as a self-contained fix/feature task.

- **Checked against:** `deltaui` 0.0.15, then re-checked against **0.0.16**, **0.0.17** and **0.0.18** (crates.io source,
  `rust-version = 1.96`), headless harness (`testing` feature) on Linux. Nothing here was
  verified on an Android device yet.
- **File references** are relative to the crate root (`deltaui-0.0.15/` unless noted).
- **Upstream column** (0.0.16, 0.0.17, 0.0.18): `FIXED (used)` = solved upstream and the launcher now uses it, with the
  workaround removed. `FIXED` = solved upstream, not needed here. `OPEN` = still reproduces or
  is still missing in 0.0.16. Open items are the ones to hand over now.
- **Status legend:** `VERIFIED` = reproduced or proven by a compile error/test in this repo.
  `SOURCE` = read in the source, not run. `UNVERIFIED` = risk that needs a spike first.
- **Priority** is relative to the launcher plan: P1 blocks a planned feature or needs a hack,
  P2 is a workaround with a cost, P3 is polish.

| ID | Title | Type | Priority | Status (0.0.15) | Upstream |
|----|-------|------|----------|--------|--------|
| L1 | Text input placeholder is not painted | Bug | P1 | VERIFIED | FIXED (repro passes) |
| L2 | No per-node opacity / transform (value `tween` exists) | Feature | P2 | SOURCE | FIXED (used: glitch shift) |
| L3 | Images cannot be tinted | Feature | P1 | SOURCE | ADDED, broken on the GPU (L21); not used |
| L4 | No text glow / text shadow | Feature | P2 | SOURCE | FIXED (used: `text_glow`) |
| L5 | No wrapping / auto-fill layout | Feature | P2 | SOURCE | FIXED (`auto_grid`) |
| L6 | No public app lifecycle hooks (resume / pause / focus) | Feature | P1 | SOURCE | FIXED (used: `on_resume`, `app_state`) |
| L7 | No public JNI / activity access on Android | Feature | P2 | SOURCE | FIXED (used: `with_activity`, `jni`) |
| L8 | No API to hide the system bars (immersive mode) | Feature | P2 | SOURCE | FIXED (used, device untested) |
| L9 | `ViewSeq` is not implemented for `()` | Ergonomics | P3 | VERIFIED | FIXED |
| L10 | Gesture conflicts for swipe navigation | Risk | P2 | UNVERIFIED | FIXED (used, test swipes over the log) |
| L11 | Transparent window / wallpaper on Android | Risk | P3 | UNVERIFIED | ADDED (not used, device untested) |
| L12 | `Theme::cybercore()` cannot be recolored | Feature | P2 | VERIFIED | OPEN (0.0.18) |
| L13 | `terminal` widget: no input signal, completion or history | Feature | P3 | SOURCE | FIXED (not adopted) |
| L14 | `zstack` sizes its cell by content (long pages overflow) | Bug | P2 | VERIFIED | FIXED (used: `zstack`) |
| L15 | `dynamic` in a grid cell loses the cell on rebuild | Bug | P2 | VERIFIED (app) | FIXED 0.0.17 (workaround removed) |
| L16 | `dynamic` wrapper grows in a row | Bug | P3 | VERIFIED (app) | FIXED 0.0.18 (a size on the wrapper wins) |
| L17 | Font support minimal: family per text, default font, inputs, typography (F1–F9) | Feature | P1 | SOURCE | FIXED 0.0.17 (used) |
| L18 | `pull_to_refresh` panics after its area is removed | Bug (crash) | P1 | VERIFIED | FIXED 0.0.17 (pull-to-refresh back) |
| L19 | Android setup (games-activity version, AppCompat theme) undocumented | Docs | P1 | VERIFIED (device) | DOCUMENTED 0.0.18 (edge to edge still missing) |
| L20 | `text_glow` makes the GPU renderer drop every frame (black screen) | Bug | P1 | VERIFIED (device) | FIXED 0.0.18 (workaround removed) |
| L21 | `tint`/`tint_with` draw a solid box on the GPU renderer | Bug | P1 | VERIFIED (device) | FIXED 0.0.19 (code: tint applied to the pixels; not device-tested) |
| L22 | Soft keyboard Enter/Done does not submit (`TextAction` dropped) | Bug | P1 | VERIFIED (device) | FIXED 0.0.18 (workaround removed) |
| L23 | `image` / `image_async` lays out at its pixel size as logical px and ignores the box size | Bug | P2 | VERIFIED (device) | FIXED 0.0.18 (verified in the harness) |
| L24 | Android: `safe_area()` includes the keyboard and the root already pads by it; the window needs a theme item to draw into the camera cutout; both undocumented | Docs | P2 | VERIFIED (device) | DOCUMENTED 0.0.18 |
| L25 | Android: `MainEvent::Destroy` is ignored, the event loop never exits, so `GameActivity.onDestroy` blocks the main thread and the app hangs on the splash at the next start | Bug | P1 | VERIFIED (device) | FIXED 0.0.19 (verified on device) |
| L26 | Android: the surface is destroyed in the background and comes back empty, so the wallpaper flashes when the app returns; the app cannot tell when the first frame is on screen | Bug / API | P2 | VERIFIED (device) | FIXED 0.0.20 (cover in `DeltauiActivity`; workaround removed; device test pending) |
| L27 | Android: a translucent window is never cleared between frames, so everything drawn with alpha stacks on the previous frame and the screen gets darker | Bug | P1 | VERIFIED (device) | FIXED 0.0.21 (device test pending) |

---

## L1 — Text input placeholder is not painted

> **0.0.16:** Fixed in 0.0.16: the placeholder is shaped and broken into lines (`widgets/editor.rs:329`); `tests/deltaui_repro.rs` passes, so the repro is no longer `#[ignore]`d.

**Type:** bug · **Priority:** P1 · **Status:** VERIFIED

**Problem.** `text_input(..).placeholder(..)` and `search_field(..).placeholder(..)` render nothing
while the field is empty. It happens with the default theme and with `Theme::cybercore()`, so it is
not a contrast issue.

**Repro.** `cargo test --test deltaui_repro -- --ignored` in this repo
(`tests/deltaui_repro.rs`). It renders each field with and without a placeholder and compares
the number of distinct colors; they are identical (13 vs 13 for `text_input`, default theme).
The launcher screenshot also lacks the `SEARCH//APPS` hint.

**Where to look.**
- Drawing: `src/widgets/editor.rs:327-331` (`if empty && !self.placeholder.is_empty()` → `shape` +
  `render_text` with `t.placeholder`). The code looks right, so suspect the order of events:
  the placeholder is set after build via `ph.bind(..)` + `touch(leaf, false)` at `editor.rs:408-416`
  and may be drawn from a cached scene that is not invalidated, or `render_text` at
  `Affine::IDENTITY` lands outside the clip (`set_clip(w, true)` at `editor.rs:404`).
- The headless harness might differ from a real window. Confirm in a real window
  (`cargo run --example inputs`) before deciding where the fix belongs.

**Acceptance.** The ignored test passes (remove `#[ignore]`), and a placeholder is visible in a
real window on desktop and on Android.

**Workaround in the launcher.** None needed yet; the search hint would be drawn by hand.

---

## L2 — No per-node opacity / transform (value animation exists)

> **0.0.16:** Fixed in 0.0.16: `Style::opacity`, `translate`, `scale`, `rotate` (layer only, no layout). Used for the page jump during the glitch (`src/ui.rs`, `bg::glitch_shift`).

**Type:** feature · **Priority:** P2 · **Status:** SOURCE

**Correction.** An earlier version of this file said deltaui has no animation API. That was wrong:
`tween(duration, Easing, target)` returns an animated `Signal<f64>` (`deltaui_reactive`
`src/time.rs:247`, in the prelude, used by `examples/canvas.rs`). It stops its task when the
value arrives, so an idle UI does not redraw. What is missing:

**Problem.** `Style` has no `opacity`, `translate`, `scale` or `rotate` (`src/style.rs`; the only
opacity hits are in the box-shadow and SVG code). Page slides and fades therefore have to animate
layout properties (re-layout on every frame) or be drawn by hand in a `canvas`. `custom_leaf`, the
primitive for custom nodes, is `pub(crate)` (`src/widgets/controls.rs:39`).
Also: `tween` only animates `f64` and steps on a 16 ms `sleep`, not on the frame clock.

**Proposal.**
1. Style properties `opacity(f32)`, `translate(x, y)`, `scale(f)` applied as a layer/transform on
   the node's cached scene, without re-layout.
2. `tween` generic over `Lerp` types (`Color`, `Point`, ...) and driven by the frame clock
   (`request_frame`).

**Acceptance.** An example slides a page in with `translate` + `opacity` and a harness test checks
the node's drawn position at the start and end; `frames_painted()` stays constant when idle.

**Workaround (used).** The launcher draws its glitch transition as a `canvas` overlay driven by
`tween`, and switches pages without sliding.

---

## L3 — Images cannot be tinted

> **0.0.16:** Fixed in 0.0.16: `ImageView::tint` / `tint_with` and the same on `image_async`. Themed icons are now tinted in Rust (`src/icons.rs`); the per-color rebuild is gone.

**Type:** feature · **Priority:** P1 · **Status:** SOURCE

**Problem.** The launcher wants monochrome neon icons. `image(..)` draws the bitmap as is
(`src/widgets/display.rs:182-240`: `p.draw_image(image.brush(), transform)`); there is no tint,
color filter or alpha-mask mode. SVGs already work (`currentColor` takes the text color,
`src/widgets/svg.rs:4`).

**Proposal.** `ImageView::tint(Color)` / `ImageView::mask(true)`: use the image's alpha (or
luminance) as a mask and fill with the tint color; `Signal`-driven so the color scheme can change
without reloading icons. Same for `AsyncImageView`.

**Acceptance.** A test renders a two-color PNG with `tint(cyan)` and finds only cyan (with alpha)
pixels; changing the tint signal repaints without decoding again.

**Workaround.** Convert the pixels in the app before `ImageSource::from_rgba8` (that function is
public, `display.rs:59`). That costs a conversion per icon and a reload when the color scheme
changes.

---

## L4 — No text glow / text shadow

> **0.0.16:** Fixed in 0.0.16: `Style::text_shadow` / `text_glow`. Used for titles (`chrome::neon`). The clock keeps its SVG glow because of L17.

**Type:** feature · **Priority:** P2 · **Status:** SOURCE

**Problem.** `Shadow::glow` and `Style::shadow_of` only apply to boxes
(`src/theme.rs:182-217`, `src/properties/box_shadow.rs`). Neon text (the clock, headings) cannot
glow; the glow follows the box edge, not the glyph shapes.

**Proposal.** `TextView::glow(blur, color)` or a style property `text_shadow`, drawn as a blurred
copy of the glyph run below the text. Respect `request_frame` budget: render once, cache in the
node scene.

**Acceptance.** Screenshot test: text with `glow(6.0, cyan)` has non-background pixels outside the
glyph bounding box.

**Workaround.** Draw the text two or three times with growing alpha (offsets of 1–2 px) in a
`zstack`. Looks rough and costs more nodes.

---

## L5 — No wrapping / auto-fill layout

> **0.0.16:** Fixed in 0.0.16: `auto_grid(min_width, ..)` and `Track::AutoFill`. Not needed by the current layout.

**Type:** feature · **Priority:** P2 · **Status:** SOURCE

**Problem.** `Style` has no flex-wrap, and `grid(..)`/`uniform_grid(..)` need a fixed number of
columns and rows (`src/widgets/layout.rs:328-392`). Responsive grids (dock, tablet, landscape)
have to chunk the data by hand.

**Proposal.** `wrap_row(children)` / `Style::wrap()` mapping to Taffy `flex-wrap`, and
`Track::AutoFill(min_width)` for `grid` (Taffy supports `repeat(auto-fill, minmax(..))`).

**Acceptance.** A harness test: 12 items of 80 px in a 340 px wide container produce 4 per row;
resizing the harness to 260 px gives 3 per row.

**Workaround (used today).** `src/ui.rs` splits the list with `chunks(COLUMNS)` into rows of fixed
width and pads the last row with `spacer()`.

---

## L6 — No public app lifecycle hooks

> **0.0.16:** Fixed in 0.0.16: `app_state()`, `on_resume`, `on_pause`. The Java `onResume` hook is gone; timers (clock, HUD, animated grid) pause in the background (`ui::every_while_visible`).

**Type:** feature · **Priority:** P1 · **Status:** SOURCE

**Problem.** A launcher must refresh when it returns to the foreground (and when apps are
installed/removed). deltaui handles `resumed`/`suspended` internally (`src/desktop.rs:443-457`)
but exposes no `on_resume`, `on_pause` or `on_focus` for apps. Public system signals are only
`prefers_dark()` and `font_scale()` (`src/system.rs`), and `on_incoming` (`src/incoming.rs:43`)
covers shared data from other apps.

**Note (not a limit).** Receiving something from Java is possible: `UiDispatcher::dispatch`
and `RemoteSetter` are public in `deltaui_reactive` (`src/executor.rs:212-240`), so a native
method can post work to the UI thread safely.

**Proposal.**
- `fn app_state() -> Signal<AppState>` with `Foreground | Background`, plus `on_resume(f)`.
- Android: set from the activity's `onResume`/`onPause` (GameActivity already forwards them to
  winit).

**Acceptance.** An example prints a line on each foreground/background change on desktop (focus)
and on Android (activity lifecycle).

**Workaround.** The Java activity overrides `onResume`/registers a `BroadcastReceiver` for
`PACKAGE_ADDED/REMOVED` and calls an exported native function that uses `UiDispatcher`.
Fallback: poll via JNI on an `interval`, which wakes the app and costs power.

---

## L7 — No public JNI / activity access on Android

> **0.0.16:** Fixed in 0.0.16: `deltaui::android::with_activity` and `deltaui::android::jni`. The launcher uses both and has no own `jni` dependency any more.

**Type:** feature · **Priority:** P2 · **Status:** SOURCE

**Problem.** Apps built on deltaui need Android APIs (PackageManager, battery, calendar, ...).
`android::app()` and `with_activity` are private (`src/android.rs:306-333`, `pub(crate)`), so
every app copies the local-reference-frame handling, which is easy to get wrong (the comment at
`android.rs:319-324` explains the leak that the frame prevents). The app also has to keep its own
`AndroidApp` clone (`src/apps.rs` in this repo does).

**Proposal.** Make it public and documented:
`pub fn deltaui::android::with_activity<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> Result<T>) -> Option<T>`
and re-export the `jni` crate version deltaui uses, so versions cannot drift.

**Acceptance.** `src/apps.rs` in this repo drops its own `with_activity` and uses the public one.

---

## L8 — No API to hide the system bars

> **0.0.16:** Fixed in 0.0.16: `set_system_bars_visible(status, navigation)`, re-applied after resume. Used; the Java code for it is gone. Not tested on a device yet.

**Type:** feature · **Priority:** P2 · **Status:** SOURCE

**Problem.** The launcher hides the status bar and draws its own HUD line. deltaui only toggles
the bar icon color (`deltauiSystemBarsLight`, `src/android.rs:136-150`) and reads the insets
(`android.rs:41-103`) so content stays clear of the bars. There is no `hide`/`show`/`immersive`
API.

**Proposal.** `window::set_system_bars_visible(status: bool, navigation: bool)` implemented with
`WindowInsetsController.hide(..)` and `BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE`; the existing inset
reader then reports 0 automatically.

**Workaround.** Call `WindowInsetsController` from `MainActivity.java` in `onCreate`/`onResume`.

---

## L9 — `ViewSeq` is not implemented for `()`

> **0.0.16:** Fixed in 0.0.16: `impl ViewSeq for ()`.

**Type:** ergonomics · **Priority:** P3 · **Status:** VERIFIED

`column(())` fails with "the trait `ViewSeq` is not implemented for `()`" (`src/view.rs:385-397`
only implements `Vec<V>` and tuples of 2+, plus one-element tuples via the macro). An empty
stack therefore needs `spacer()` or `column(Vec::<Element>::new())`.

**Proposal.** `impl ViewSeq for ()`. **Acceptance.** `column(())` compiles and lays out to zero size.

---

## L10 — Gesture conflicts for swipe navigation (spike needed)

> **0.0.16:** Fixed in 0.0.16: a drag across the axis a scroll area can't scroll reaches the gestures around it (`input.rs`). `tests/ui.rs` now swipes right over the terminal log.

**Type:** risk · **Priority:** P2 · **Status:** UNVERIFIED

The plan uses: swipe up = drawer, swipe left = terminal page, swipe down = notifications, long
press = app menu, with scroll lists inside the pages. Open questions to answer by spike:
- Does `on_drag` on a container around a `scroll(..)` receive vertical drags when the list is at
  its end, or does the scroll always win? (`src/widgets/gesture.rs:9-12` says a child that handles
  the pointer itself owns the gesture.)
- Is there a pager (`carousel`, `src/widgets/media.rs:38`) usable for the 3 pages with a vertical
  scroll inside?
- Edge swipes (`src/edge_swipe.rs`, 24 px zone) can collide with Android's own back gesture;
  check how `Edge` interacts with gesture navigation.

**Partial result (headless harness, `tests/ui.rs`).** A drag on a container that wraps the page
is delivered when it starts on an empty area, so swipe up / left / right navigation works there.
**Verified conflict:** a horizontal drag that starts on the terminal's `scroll(..)` log is *not*
delivered to the page container (it works from the header or an empty area): a scroll area
swallows every drag that starts on it, whatever the axis. The launcher's "swipe right = back" in
the terminal therefore only works from the header (`tests/ui.rs`,
`swipe_left_opens_terminal_and_right_returns`). Proposal: let a scroll area pass drags on its
cross axis (and an end-of-list overscroll on its main axis) up to the parent gesture, or add
axis-locking to `on_drag`. The drawer deliberately has no downward swipe because its list owns
vertical drags. Still open:
real touch input on Android, drags that start on buttons or the list, and the gesture-navigation
edge.

**Deliverable of the spike.** A small example on Android with the three pages and a scrolling list,
and a list of the conflicts found, each turned into its own item here.

---

## L11 — Transparent window / wallpaper on Android (spike needed)

> **0.0.16:** Added in 0.0.16: `App::transparent` makes the Android window translucent with the wallpaper behind it (upstream says: not tested on devices). Not used: a wallpaper background would make the window translucent in every mode, which costs compositing (battery).

> **Device test (0.0.20):** `App::transparent` alone shows black on Android. Three more things were needed: (1) the theme's `background` must have alpha 0, because every frame starts with a fill of the window with it; (2) the `SurfaceView`'s own format has to be translucent (`getHolder().setFormat(PixelFormat.TRANSLUCENT)`), the window format is not enough; (3) `windowBackground` transparent in the activity theme. With these the launcher shows the wallpaper (the `wall` background). `DeltauiActivity` could do (2) in `deltauiTransparent`, and `App::transparent` could clear to transparent instead of the theme color.

**Type:** risk · **Priority:** P3 · **Status:** UNVERIFIED

`App::transparent(true)` is documented for desktop (`src/app.rs:41-60`); there is no Android
mention. The plan offers "grid" and "own picture" backgrounds (drawn by the app, so not
affected), but a system-wallpaper option would need a transparent surface. Check whether
`windowShowWallpaper` plus a transparent GameActivity surface works with the wgpu/softbuffer
backend; otherwise document it as unsupported.

---

## L12 — `Theme::cybercore()` cannot be recolored

> **0.0.17:** Still open in 0.0.17.

> **0.0.16:** Still open in 0.0.16 (`src/theme.rs` unchanged).

> **0.0.18:** Still open in 0.0.18 (`theme.rs` unchanged).

**Type:** feature · **Priority:** P2 · **Status:** VERIFIED (used in `src/scheme.rs`)

**Problem.** The launcher offers four color schemes (cyan, magenta, amber, green). `cybercore()`
(`src/theme.rs:358-488`) takes no argument and bakes the cyan accent into 14 component styles
(button, text input, scroll bar, tabs, popup, cards, dialogs, ...). Replacing only the palette
fields (`accent`, `border`, ...) leaves buttons, inputs and popups cyan, because the component
styles hold the color value, not a reference to `theme.accent`.

**Proposal.** Either `Theme::cybercore_with(accent: Color)` (plus optional second color for
danger/terminal), or make the component styles read the palette lazily (a `Style` color slot
that means "theme accent"), so a changed `accent` flows through. The second option also helps
every other theme.

**Acceptance.** `Theme { accent: amber, ..Theme::cybercore() }` renders amber buttons, inputs,
popups and cards in a screenshot test, with no cyan pixels left.

**Workaround (used).** `src/scheme.rs` copies the component overrides of `cybercore()` and
re-applies them with the scheme's accent. It must be kept in sync by hand when deltaui changes.

---

## L13 — `terminal` widget cannot do completion or history

> **0.0.16:** Fixed in 0.0.16: `TerminalView::input`, `suggestions`, `height_fill` and Up/Down history. The launcher keeps its own terminal (styled log, persisted history); switching is possible later.

**Type:** feature · **Priority:** P3 · **Status:** SOURCE (`src/widgets/terminal.rs`)

**Problem.** `terminal(lines).on_submit(..)` owns its input line: the app gets only the submitted
text. There is no input signal, so it cannot offer completions, history (up/down) or set the
text (e.g. from a tappable suggestion), and its height is a fixed 200 px by default
(`.height(px)`).

**Proposal.** `TerminalView::input(Signal<String>)` (two-way), `.height_fill()`, and an optional
`.suggestions(Fn(&str) -> Vec<String>)` rendered as tappable chips.

**Workaround (used).** `src/term_ui.rs` builds the terminal from `scroll` (+ `follow_end`),
`text_input` and `button` chips; it focuses the input again with `deltaui::focus`.

---

## L14 — `zstack` sizes its cell by content (long content overflows the window)

> **0.0.16:** Fixed in 0.0.16: `zstack` no longer sizes by content. The launcher uses `zstack` again; the drawer scroll test passes.

**Type:** bug / missing option · **Priority:** P2 · **Status:** VERIFIED (`tests/ui.rs`,
`drawer_groups_by_letter_and_rail_jumps`)

**Problem.** `zstack` is a grid with one `auto` track (`src/widgets/layout.rs:393-413`). The track
grows to the largest child's content, so a page containing a `scroll(..)` with a long list is
laid out at its full content height instead of the window's: the list does not scroll, and its
rail/footer end up below the screen. A background layer plus a page in a `zstack` is the obvious
way to build any themed screen, so this bites quickly.

**Proposal.** Size the zstack's track like a definite container (`minmax(0, 1fr)` or 100 %), so
children with `fill_height` take the container's size and scroll areas inside can scroll.

**Acceptance.** `zstack((canvas_bg, column((header, scroll(long_list)))))` in a 420x420 window
gives `scroll_max(list).1 > 0` and the list's bottom edge at 420.

**Workaround (used).** `grid([Track::Percent(100.0)], [Track::Percent(100.0)])` with the three
layers placed in the same cell (`src/ui.rs`).

---

## L15 — A `dynamic` directly in a grid cell drops out of the cell when it rebuilds

> **0.0.17:** Fixed in 0.0.17: a rebuilt `dynamic` keeps the cell and alignment its parent gave it (`control.rs:49`). The background sits directly in the `zstack` again; `background_stays_in_place_after_mode_switch` passes.

> **0.0.16:** Still open in 0.0.16: removing the container fails `background_stays_in_place_after_mode_switch` (with `grid` and with `zstack`).

**Type:** bug · **Priority:** P2 · **Status:** VERIFIED in the app (`tests/ui.rs`,
`background_stays_in_place_after_mode_switch`); no minimal repro yet

**Problem.** The launcher stacks three layers in one cell of
`grid([Track::Percent(100.0)], [Track::Percent(100.0)])` (L14 workaround). The first layer was
`dynamic(mode, |m| match m { .. canvas .. })` with `.style(|s| s.fill_width().fill_height())`.
After the mode changed (`bg anim`), the dynamic node had the rect `y0 = 860, height = 0` in a
420x860 window: it was laid out in an implicit row below the grid, so the background vanished.
Before the rebuild it was at `(0,0)-(420,860)`. A minimal grid + styled `dynamic` + canvas
did **not** reproduce it, so the trigger is something in the
fuller setup (three cells, persisted signal as source, `interval` inside the branch, theme
changes).

**Expected.** A node keeps its `grid-row`/`grid-column` placement across rebuilds of its content.

**Acceptance.** In this repo, remove the `container(..)` around `crate::bg::background` in
`src/ui.rs` and run `background_stays_in_place_after_mode_switch`: it must still pass.

**Workaround (used).** Wrap the `dynamic` in a `container(..)` with fill size and place the
container in the cell.

---

## L16 — A view built by `dynamic` takes extra width in a row

> **0.0.17:** 0.0.17: still no minimal repro (a `dynamic` around a 28 px `center` in a row stays 28 px). The launcher has no `dynamic` around icons any more, so it cannot tell whether the app case is fixed.

> **0.0.16:** Still open in 0.0.16 (drawer label at x=156 without the size). The launcher no longer needs a `dynamic` around icons (L3), so the workaround is gone with it.

> **0.0.18:** Fixed in 0.0.18: a fixed or relative size given to a `dynamic`'s wrapper wins over its child's (`control.rs:60`); before, only `Stretch` was mirrored. The harness probe for L23 (an `image_async` sized 28 px in a row) now leaves the label at 28 + gap.

**Type:** bug / surprising default · **Priority:** P3 · **Status:** VERIFIED in the app (drawer
rows); minimal repro does not trigger it

**Problem.** `crate::icons::app_icon` returns `dynamic(|| theme().accent, |_| <28x28 icon>)`. In
a drawer row `row((icon, text(label), spacer().flex(1.0), text(">")))` the dynamic node was laid
out 125 px wide and as tall as the row, so the label sat in the middle of the row. The child
inside has a fixed size; the dynamic wrapper itself grew like a flex item.

**Expected.** A `dynamic` is as large as its content unless it is given `flex` or a size.

**Workaround (used).** `.style(move |s| s.size(size, size))` on the `dynamic` itself.

---

## L17 — Font support is minimal (family, default font, inputs, typography)

> **0.0.17:** Fixed in 0.0.17, all of F1-F9: `TextView::family`, `italic`, `letter_spacing`, `line_height`, `features`; `App::default_font`, `set_default_family`, `set_monospace_family`; `Theme::font_family` / `mono_family`; `family` on `text_input`/`search_field`; SVG text loads the system fonts only for families the registered fonts lack. The launcher puts the font set into the theme, draws the clock as text with `.family(..)` + `text_glow`, tracks captions and uses `tnum, zero` for HUD values. No font gap is left for this app.

> **0.0.16:** Still open in 0.0.16 (`src/text.rs` unchanged).

**Type:** feature · **Priority:** P1 (for themed apps) · **Status:** SOURCE, checked against
0.0.16 (`src/text.rs`, `src/widgets/basic.rs:54-130`, `src/widgets/fields.rs`, `src/app.rs:70-90`,
`src/theme.rs`)

**What exists.** `App::font(bytes)` / `register_font` add a font as a glyph fallback;
`App::monospace_font` / `mark_monospace` make a font the generic `monospace`. A `text` can be
`.mono()`, `.bold()`, `.weight(w)` (works with variable fonts) and sized. `TextStyle` already has
`family: Option<&'static str>` and `italic`, but nothing public sets them on a `text`.

**What a themed app (this launcher) needs and is missing.** Each item is independent.

| # | Missing | Why it matters here | Proposal |
|---|---------|---------------------|----------|
| F1 | Font family per text | A display face for the clock and headings, a mono face for data | `TextView::family(&'static str)`; same on `span(..)` |
| F2 | Replace the default (sans) font | Buttons, labels and placeholders without `.mono()` use the system font, which clashes with the theme | `App::default_font(bytes)` / `set_default_family(name)`, setting the generic sans-serif like `monospace_font` does |
| F3 | Fonts in the theme | A scheme should bring its fonts; switching the theme should switch them | `Theme { font_family, mono_family, display_family }`, used by all widgets |
| F4 | Font of text inputs | Typed text in `text_input` / `search_field` and their placeholder are always the default family; a terminal prompt should be mono | `.mono()` and `.family(..)` on the input widgets (or via F3) |
| F5 | Switching fonts at runtime | The launcher has 3 font sets. It works only by registering the marked font again, which relies on undocumented ordering and adds the faces to the collection again on every switch | `set_monospace_family(name)` / `set_default_family(name)` for registered fonts, with one reshape |
| F6 | Letter spacing (tracking) | HUD labels (`// SYS_MONITOR`, `PWR`) are typically tracked out | `TextView::letter_spacing(px)` (parley has `LetterSpacing`) |
| F7 | OpenType features | Tabular digits (`tnum`) keep values from jittering in proportional faces; slashed zero (`zero`) | `TextView::features(&[("tnum", 1)])` |
| F8 | Line height, italic | Dense terminal output; emphasis | `TextView::line_height(f32)`, `TextView::italic()` |
| F9 | SVG `<text>` loads all system fonts | The workaround below calls `fontdb.load_system_fonts()` once (`widgets/svg.rs`), which scans `/system/fonts` on Android at startup | Use only the registered fonts when the SVG names a registered family, or make it opt-in |

**Acceptance.** F1: `text("19:34").family("Orbitron")` renders in Orbitron after
`register_font(ORBITRON)`. F2/F4: after `set_default_family("Share Tech Mono")`, a `button("OK")`
and a `text_input` show their text (typed and placeholder) in that face. F5: switching the
monospace family twice leaves the collection with each face once. F6/F7: a glyph run shows the
spacing / the `tnum` digits.

**Workaround (used).** All launcher text is `.mono()`; the font sets swap the monospace font at
runtime by marking and registering it again (`src/fonts.rs`). The clock is SVG
`<text font-family="Orbitron">`, which resolves registered fonts. Typed input text and
placeholders stay in the system font (F4).

---

## L18 — `pull_to_refresh` panics when its scroll area is removed during the settle animation

> **0.0.17:** Fixed in 0.0.17: the settle animation stops itself when the area's signal is disposed (`touch.rs:109`). The drawer has `pull_to_refresh` again; `launching_from_drawer_does_not_crash` passes.

> **0.0.16:** Still open in 0.0.16 (`src/widgets/touch.rs` unchanged): putting `pull_to_refresh` back fails `launching_from_drawer_does_not_crash`.

**Type:** bug (crash) · **Priority:** P1 · **Status:** VERIFIED (`tests/ui.rs`,
`launching_from_drawer_does_not_crash`, with `.pull_to_refresh(..)` put back in
`src/drawer.rs`)

**Problem.** Every finger lift on a scroll area with `pull_to_refresh` starts
`interval_while(animating, 16 ms, ..)` (`src/widgets/touch.rs:92-140`). The interval is not
owned by the scroll area. When the area goes away right after the lift — the typical case: a tap
on a list row navigates to another page — the next tick calls `animating.set(false)` on the
disposed signal and panics with "signal was disposed" (`touch.rs:135`). In the launcher this
meant: tap an app in the drawer → the launcher crashes.

**Repro.** `scroll(list).pull_to_refresh(..)` in a page that a row's `on_tap` replaces; in the
harness: `touch_down` on a row, `touch_up`, the tap switches the page, `animate(100)`.

**Expected.** The animation stops when the area is disposed (own it by the area's scope, or
check `PULLS` / use `try_set`), and there is no animation at all when nothing was pulled.

**Workaround (used).** No `pull_to_refresh` in the drawer.

---

## L19 — The Android setup's required versions and theme are not documented

> **0.0.17:** Still open in 0.0.17 (no mention of the `games-activity` version or the AppCompat theme in the crate).

> **0.0.18:** Documented in 0.0.18 (`android.rs`, "Gradle setup"): `games-activity:4.4.0`, an AppCompat theme, `windowLayoutInDisplayCutoutMode=shortEdges`, and a pointer to the gallery's `android/` project. Still not mentioned: making the activity edge to edge (`WindowCompat.setDecorFitsSystemWindows(window, false)`), which the launcher needed so the surface covers the status bar area, and `adjustNothing`.

**Type:** docs · **Priority:** P1 (crash on first start) · **Status:** VERIFIED on a Pixel
(Android 17), two crashes in a row

**Problem.** An app extends `DeltauiActivity` (a `GameActivity`), but deltaui does not say
(a) which `androidx.games:games-activity` version its Rust side (`android-activity` 0.6.1, via
winit) is built against, nor (b) that the activity's theme must descend from `Theme.AppCompat`.
Both fail only on a device, at start:
- a platform theme (`android:Theme.Material.NoActionBar`) throws
  `IllegalStateException: You need to use a Theme.AppCompat theme` in `GameActivity.onCreate`;
- `games-activity:2.0.2` aborts with `RegisterNatives failed for GameActivity` (the C glue
  registers the 4.x native methods). `android-activity` 0.6.x needs **4.4.0** (or 4.0.0).

**Proposal.** A "Gradle setup" section in the crate docs / `android.rs` with the exact
`games-activity` and `appcompat` versions, the AppCompat theme, and a minimal
`build.gradle.kts` + manifest; ideally a template project, and a startup check that logs a clear
error when the Java side's version doesn't match.

Insets and the cutout: see L24 (the window root already pads by the safe area, which includes
the keyboard; the cutout needs `windowLayoutInDisplayCutoutMode`). The launcher also uses
`adjustNothing` (so the window is not resized for the keyboard on top of the root's padding) and
`setDecorFitsSystemWindows(false)` (edge to edge). An earlier note here blamed the collapsed
terminal on the window resize; the device showed the cause was the page's own extra inset (L24).

**Workaround (used).** `games-activity:4.4.0`, `Theme.AppCompat.NoActionBar`, `adjustNothing`,
`setDecorFitsSystemWindows(false)` in `MainActivity.onCreate`, cutout mode `shortEdges`;
`scripts/check_gameactivity.py` (run in CI) checks the APK's GameActivity natives against the
`.so` so a mismatch fails the build instead of the phone.

---

## L20 — `text_glow` / `text_shadow` blacks out the whole screen on the GPU renderer

> **0.0.18:** Fixed in 0.0.18: without filter support (the GPU renderer) a text shadow is drawn as the glyphs again, spread around the offset with a weak alpha (`paint.rs:227`), instead of failing the frame. `chrome::glow` applies `text_glow` on every renderer again. Still missing: a public way to ask which renderer runs; `blurred_shapes_supported()` is `pub(crate)`.

**Type:** bug · **Priority:** P1 (nothing is drawn) · **Status:** VERIFIED on a Pixel 10
(Tensor G5), 0.0.17

**Problem.** `paint.rs:225-240` draws a text with `text_shadow` (and so `text_glow`) inside a
group with `imaging::Filter::DropShadow`. The GPU backend, Vello Hybrid
(`deltaui_imaging_vello_hybrid`), does not support filters and fails the whole frame
(`Error::UnsupportedFilter` → `RenderUnsupportedError::Filter`); `desktop.rs:404` only prints
"render failed" to stderr, so the window stays black. The headless harness renders on the CPU,
where the filter works, so tests don't see it. Box shadows already handle this
(`set_blurred_shapes_supported(false)` on the GPU and an approximation), text shadows don't.

**Expected.** Text shadows work on every backend: on the GPU an approximation (e.g. the text
drawn a few times, offset and faded, the way box shadows are stacked), or at least they are
skipped instead of failing the frame. More generally, one unsupported operation should not
drop the whole frame.

**Acceptance.** A window with `text("x").style(|s| s.text_glow(8.0, color))` shows the text with
the GPU renderer (`DELTAUI_RENDERER` unset) on Android and desktop.

**Workaround (used).** `chrome::glow` applies `text_glow` only with `DELTAUI_RENDERER=cpu`
(`adb shell am start -n dev.hibas.cyberpunklauncher/.MainActivity --es renderer cpu`); on the GPU
the neon texts have their color but no glow. Also wanted: a public way to ask which renderer
runs (or whether blurred shapes / filters are supported), instead of reading the env var.

---

## L21 — Tinted images (`tint` / `tint_with`) draw a solid box on the GPU renderer

> **0.0.19:** Fixed in code (`widgets/display.rs`): the tint is applied to the pixels (cached per image and color) instead of a `SrcIn` group. Not tested on the device here; the launcher still draws icons as SVG masks.

> **0.0.18:** Still open in 0.0.18: `widgets/display.rs` only got documentation, the tint still uses a `SrcIn` composite. The launcher draws app icons as an SVG mask with `currentColor` (`src/icons.rs`), so it doesn't need `tint`.

**Type:** bug · **Priority:** P1 · **Status:** VERIFIED on a Pixel 10 (0.0.17), cause from source

**Problem.** `widgets/display.rs:247-259` tints an image by drawing it in a group and then
filling the whole box with the color using `Compose::SrcIn`. On the GPU renderer (Vello
Hybrid) the drawer's themed icons showed as filled accent-colored bars, i.e. the fill was drawn
without the `SrcIn` composite. On the CPU (headless tests) the tint is correct.

**Expected.** The same picture on both renderers; or tint in the image upload (multiply the
pixels by the color once) instead of a composite at paint time, which also costs less.

**Acceptance.** `image(..).tint(accent)` of a PNG with a transparent background shows only the
shape in the accent color with the GPU renderer.

**Workaround (used).** The activity tints the icon pixels itself and returns a ready PNG;
the icon is fetched again when the accent changes (`src/icons.rs`).

---

## L22 — The soft keyboard's Enter / Done does not submit a text input on Android

> **0.0.18:** Fixed in 0.0.18: `deltaui_winit` 0.30.14 delivers `InputEvent::TextAction` as an Enter key press (`platform_impl/android/mod.rs:592`), and the editor lets Enter through in a single-line field while a word is being composed, so the word is part of the submitted text (`widgets/editor.rs:629`). The activity's `onEditorAction` workaround is gone (it would now run the line twice); the terminal keeps its RUN button. Not yet confirmed on the device.

**Type:** bug · **Priority:** P1 · **Status:** VERIFIED on a Pixel 10 (0.0.17), cause from source

**Problem.** A single-line `text_input` asks the keyboard for the action `Done`
(`android.rs:526`, `set_ime_kind`). The keyboard's Enter key then sends an *editor action*,
which `android-activity` delivers as `InputEvent::TextAction`. `deltaui_winit`'s Android event
loop handles `MotionEvent`, `KeyEvent` and `TextEvent` and drops everything else
(`deltaui_winit/src/platform_impl/android/mod.rs:592`), so `on_submit` never runs. A typed
newline doesn't help either: single-line inputs turn it into a space (`widgets/editor.rs:197`).

**Expected.** The keyboard's Enter / Done / Go / Search on a single-line input calls
`on_submit` (map `TextAction` to an Enter key press, or call the submit directly).

**Acceptance.** On a device, typing in a `text_input(..).on_submit(f)` and pressing the
keyboard's Enter key calls `f`.

**More findings (OnePlus 9 Pro, Android 14, 0.0.17).**
- The editor ignores every key while an IME composition is active
  (`widgets/editor.rs`, `if ev.state != KeyState::Down || ed.borrow().editor.is_composing()`), and
  Gboard keeps the word being typed in composition until space. So even a real Enter key press
  does nothing while the user is in the middle of a word.
- An Enter injected from Java with `GameActivity.onKeyDown(KEYCODE_ENTER, ..)` did not reach
  deltaui's `on_key` on this device either (a log in the root handler never fired), so mapping the
  action to a key press from the activity does not work; the workaround below uses a signal.

**Workaround (used, replaces the key press above).** `MainActivity.onEditorAction` finishes the
composing text (reflection on `GameActivity.InputEnabledSurfaceView.mInputConnection`), then 80 ms
later calls `nativeEditorAction`; the terminal runs `st.input` on that signal.
A RUN button in the terminal does the same.

---

## L23 — `image` / `image_async` take their pixel size as logical size and ignore the box

> **0.0.18:** Fixed in 0.0.18 for the box: a size in the style of `image` / `image_async` now wins (see L16), verified in the harness (a 112 px image sized 28 px). Without a size the image is still one pixel per logical px, now documented (`widgets/display.rs:177`). The launcher keeps the SVG mask for icons because of L21.

**Problem.** `ImageView` measures as the image's pixel size (`src/widgets/display.rs`, the
`measure` closure of `custom_leaf`), in logical px. An icon PNG decoded at 56 px for a 28 px slot
makes the row grow and the label move (a 56 px image beside a 28 px style size laid out about 4×
too big on a density-3.5 phone); a PNG at the right logical size is blurry because it is drawn at
1 px per logical px and then upscaled. Putting `.style(|s| s.size(28.0, 28.0))` on the
`image_async` (which wraps the image in a `dynamic`) did not constrain it. There is no `min_size`
/ `max_size` in `Style` to clamp it, and no way to ask for a decode at the window scale.

**Proposal.** Treat an image's pixels as device px (divide by the window scale) or let an explicit
style size win, and let `ImageSource` be decoded for a target size. A way to read the window scale
for loading (`WindowHandle::scale_factor` is not public outside the crate) would help too.

**Workaround (used).** The themed icon PNG is wrapped in an SVG with a 24×24 viewBox (a mask with
`currentColor`, `src/icons.rs`), which has a fixed logical size and is drawn at screen resolution,
inside a `center(dynamic(..))` box of the icon size (a bare `dynamic` stretches the row).

---

## L24 — Android: the safe area contains the keyboard, the root pads by it, and the cutout needs a theme item

> **0.0.18:** Documented in 0.0.18: `WindowHandle::safe_area` says it includes the keyboard on Android and that the root already pads by it (`window.rs:301`), and `android.rs` has an "Insets and the keyboard" section and the cutout theme item.

**Problem.** (1) `system_insets` (`src/android.rs`) adds `ime` to bars and cutout, and the window
root pads its content by `safe_area` (`src/window.rs`). A page that also pads itself by
`safe_area().bottom` (the natural reading of the docs) counts the keyboard twice: the launcher's
terminal collapsed to almost nothing when the keyboard opened. (2) With the default theme Android
letterboxes the camera cutout: a black bar at the top (the surface is 3088 px high on a 3216 px
display) and `safe_area().top` is 0. It only goes away with
`android:windowLayoutInDisplayCutoutMode` = `shortEdges` in the activity theme (API 27+), which
also makes `safe_area().top` the cutout height. Neither is in the Android setup notes (L19).

**Proposal.** Document that the root already applies the safe area and that it contains the
keyboard (or expose bars and keyboard height separately), and add the theme item to the
documented setup / template theme.

**Workaround (used).** The terminal's input row adds no inset of its own (`src/term_ui.rs`);
`values-v27/styles.xml` sets the cutout mode.


## L25 — Android: `Destroy` is ignored, `android_main` never returns, the next start hangs

> **0.0.19:** Fixed: `deltaui_winit` 0.30.15 exits the event loop on `Destroy`. Verified on the device: after a destroy the same process runs `android_main` again and the launcher comes up; the workaround is removed.

**Problem.** `deltaui_winit` (`platform_impl/android/mod.rs`, `MainEvent::Destroy`) only logs
"TODO: forward onDestroy notification to application" and keeps the loop running. The native
glue's `android_app_free` (called from `GameActivity.onDestroy` on the **main thread**) waits for
`android_main` to return. Android destroys background activities while keeping the process, so the
main thread blocks for good: logcat shows "Activity destroy timeout", the old process stays alive
and every later start of the app hangs on the splash screen (Android logo) until the process is
killed.

**Repro.** Start the app, send it to the background until Android destroys the activity (or force
it, e.g. `adb shell cmd locale set-app-locales <pkg> --locales en-US`, a configuration change the
manifest does not handle), then start it again: it stays on the splash.

**Proposal.** On `Destroy`, exit the event loop (`event_loop.exit()`) so `android_main` returns,
and make a second `android_main` in the same process work (or document that it must not).

**Workaround (was used, removed with 0.0.19).** `MainActivity.onDestroy` killed the process before
calling `super`, so the next start was a clean one.


## L26 — Android: the surface is torn down in the background, and returning shows the wallpaper until the first frame

**Problem.** When another app is in front, Android stops the activity and destroys the
`SurfaceView`'s surface (`GameActivity.surfaceDestroyed`). On the way back the window is shown
first and the surface is created a few frames later; until the first frame is drawn into it, a
`SurfaceView` without a buffer is a transparent hole, so what is behind shows through: the system
wallpaper, plus the system's home transition. For a launcher this is a visible flash every time
an app is closed. The window background (`windowBackground`) does not help, since the surface
hole is cut out of it.

What deltaui could do about it:

1. **Keep the last frame / do not tear down on stop.** Hold on to the previous contents (or a
   solid color) and keep presenting them until the new surface has its first frame, instead of
   leaving the hole empty.
2. **Cover the surface in `DeltauiActivity`.** Show an opaque view over the content from
   `surfaceDestroyed` and remove it once the first frame after `surfaceCreated` was presented.
   The window background color (or a `App` option) would be the cover color.
3. **Expose "first frame presented".** Today the app can only poll `frames_painted()`, which
   counts frames the host drew, not frames that reached a live surface, and has no Java-side
   callback. An `on_first_frame` hook (or a `DeltauiActivity` method called after the first
   present on a new surface) would make the cover exact.
4. **Document the theme.** A theme without window animations and with `windowIsTranslucent=false`
   / `windowShowWallpaper=false` belongs in the Gradle setup docs (see L19, L24).

**Fixed in 0.0.20.** `DeltauiActivity` shows an opaque cover from `surfaceDestroyed` and removes
it when the native side reports a presented frame (`deltauiFirstFramePresented`), with a 700 ms
fallback; `deltauiCoverColor` sets its color. The launcher's own workaround (a cover view in
`MainActivity`, polling `frames_painted()` from Rust) was removed. The launcher's theme still
**Still open after 0.0.20:** the cover is plain black, and the first frame after coming back takes
about 340 ms, often longer than the closing animation of the app being left, so the closing app
slides away over black. The launcher works around it in `MainActivity`: `onPause` takes a
`PixelCopy` of the `SurfaceView`, and `surfaceDestroyed` (after `super`) sets it as the
background of the cover. deltaui could do this itself (a `deltauiCoverSnapshot` option in
`DeltauiActivity`), and ideally make the first frame faster. The launcher's theme still
sets `windowAnimationStyle` to no animations, `windowIsTranslucent=false` and
`windowShowWallpaper=false`.

## L27 — A transparent window (`App::transparent`) is not cleared between frames

**Problem.** With `App::transparent(true)` and a theme `background` of alpha 0 (and the surface
format translucent, see L11), the first frame looks right: the wallpaper shows through. Every
following frame is painted on top of the previous one: the surface is not cleared, and the
window fill (`paint.rs`: `fill_rect(window, background)`) is a normal source-over fill, which with
a transparent color does nothing. Everything with alpha (a 35 % scrim, the 0.82 panels, glitch bars)
stacks up, the picture gets darker with each redraw until it is black, and old glitch bars stay.
Opaque drawing is not affected, which is why it was never seen.

**Device.** OnePlus, GPU renderer. In the launcher the `wall` background (scrim at alpha 0.35 over
the wallpaper) halves in brightness within seconds (screenshot size 2.2 MB → 1.5 MB in 20 s).

**Tried in the app (no effect).** Painting the scrim with `Compose::Copy` as a fill composite, a group
with `Compose::Clear`, a group with `Compose::Copy`.

**Proposal.** Clear the render target to transparent at the start of every frame when the window is
transparent (the load op of the target texture, or a `Clear` fill before the window fill), on the
GPU and the CPU path.

---

---

## Not a limit (checked)

- **Back button:** on Android it arrives as `Escape` when nothing else wants it
  (`src/shortcuts.rs:235`), so "Back closes overlays" works with `on_key`.
- **Cross-thread UI updates:** `UiDispatcher`, `RemoteSetter`, `unblock` exist.
- **State persistence:** `persist` writes into the app's internal data dir on Android
  (`src/persist.rs:343-345`).
- **Custom monospace font:** `App::monospace_font` (`src/app.rs:82`).
- **Power:** windows redraw only on change (`src/frames.rs:13-17`); the high refresh rate is
  requested only while something moves (`src/android.rs:154`).
