# Changelog

All notable changes to `deltaui`, `deltaui_reactive` and `deltaui_macros` (released together
with the same version number). While the version is 0.0.x, every release may contain breaking
changes.

## 0.6.54 - 2026-12-30

### Added

- The text of PDF files can be selected and copied in `pdf_view`, with the mouse or a long press.
- `PdfSearch` and `PdfView::search`: matches are highlighted and scrolled to.
- `PdfDocument::page_text` gives the text of a page.

## 0.6.53 - 2026-12-30

### Security

- `zbus` 5.19.2 and `zvariant` 5.15.2 are required: one D-Bus message could cut a Linux app off
  from the bus or make it use gigabytes of memory (RUSTSEC-2026-0724, -0740, -0741). Apps should
  update their lock file (`cargo update -p zbus -p zvariant`).

### Changed

- `jiff` replaces the unmaintained `chrono` (RUSTSEC-2026-0543). On the web the date comes from
  the browser's `Date`.

## 0.6.52 - 2026-12-27

### Fixed

- Menus taller than their window scroll, by wheel, touch and keyboard. Their lower entries
  used to be cut off.

## 0.6.51 - 2026-12-27

### Added

- `pdf` feature: PDF files, drawn by `hayro`. `PdfDocument` opens one (also with a password),
  `pdf_view` scrolls through its pages with a zoom and only draws those in view, `pdf_page`
  shows a single one. Desktop, web and Android.

### Fixed

- Touch: a finger moving across a scroll area's direction scrolls the area around it that goes
  that way (a sideways scroll area around a list); the gesture used to be lost.

## 0.6.50 - 2026-12-27

### Fixed

- `Tree::set_cursor` on a node under the pointer changes the cursor right away. It used to show
  only once the pointer had left the node and come back.

## 0.6.49 - 2026-12-27

### Added

- `MarkdownEditorView::on_paste_image`: a paste that brings a picture and no text, such as a
  screenshot, goes to the app (desktop and web).

## 0.6.48 - 2026-12-25

### Fixed

- Markdown editor, tables: a typed or pasted `|` stays in its cell (stored as `\|`).
  Backspace and Delete no longer pull the text below or above into the table, nor delete in the
  neighboring cell from the edge of one. Heading, list, quote and code commands leave tables
  alone. In narrow windows short words stay whole. Arrow down leaves a table at the end of the
  text, and Enter out of a table leaves an empty line behind it.
- Markdown editor on Android: the on-screen keyboard's Enter continues lists and adds rows
  like the Enter key; it used to insert a bare line break, which split table rows.

## 0.6.47 - 2026-12-24

### Fixed

- On Android, keys of a hardware keyboard are no longer lost when they are typed faster than the
  soft keyboard follows: its reports on an older text are merged into the field.
- A finger scrolls text areas and the Markdown editor when their text is longer than they are. There
  the caret and the keyboard come with a tap, no longer when the finger goes down.
- Ticking a task in the Markdown editor no longer scrolls to the caret.
- Text in SVGs shows on Android: it finds the system's fonts.
- In a code block or the front matter of the Markdown editor, the on-screen keyboard no longer
  capitalizes or corrects words.
- Dialogs stay clear of the soft keyboard and the system's bars: they are centered in what those
  leave free. Drawers follow them while they are open, and menus and popovers don't open behind
  the keyboard.
- On Windows, `WindowHandle::focus` brings back a minimized window.

### Added

- `MarkdownEditorView::blocks` shows a view in place of a picture's line or a fenced code block
  (`MarkdownBlock`). While the caret is in it, the text shows above the view.
- `incoming_subject` tells the subject another app shared something with (Android), in the handler
  of `on_incoming`.
- Notifications on Windows: `notify` shows a toast, a click on it brings the main window to the
  front, and `cancel_notification` removes it.

## 0.6.46 - 2026-12-24

### Fixed

- `menu_button`: the arrow is at the right edge of a button that is wider than its text, and a
  text that doesn't fit ends in an ellipsis.
- Wayland windows now open on touch-only seats and seats without input devices.
  Drag and drop tracks pointer availability as devices are added or removed.

### Added

- On Windows, `WindowHandle::hwnd()` reports the native window handle reactively.
- Views can write hover and keyboard focus to signals with `bind_hovered`,
  `bind_focused` and `bind_focus_within`.
- `markdown_editor` (feature `markdown-editor`) edits Markdown with live preview: headings,
  emphasis, lists, tasks, quotes, code, links, `[[wiki links]]` and `#tags` are formatted, and
  the markup shows in the line with the caret. Tables are a grid whose cells are edited in place
  (Tab, Enter, `TableCommand`). `MarkdownHandle` runs commands from a toolbar,
  `on_link` follows links and `completions` suggests links and tags.

## 0.6.45 - 2026-12-21

### Fixed

- A router first used in a temporary view now keeps its location after navigation.
  Resizing or focusing a window can safely trigger its own close. A closed
  `WindowHandle` reports empty geometry, scale 1 and inactive flags.
- Exit animations reuse the last recorded custom drawing. Removed widgets no
  longer run their draw callbacks against disposed state. Geometry queries
  through `NodeRef` can return `None` while the tree is being painted.
- Late events, task results and input callbacks respect their originating
  scopes. Toast actions and action result subscriptions expire with the
  component that registered them. Start long-lived work in a longer-lived scope.
- Cleanup callbacks can access their scope's own signals. Unowned stores and
  actions no longer inherit the lifetime of a temporary caller. Fallible reads
  and updates handle conflicting borrows.
- Invalid image buffers, video dimensions, slider bounds, timer deadlines and
  stale tree edits are handled before reaching the renderer or platform.
  `ImageSource::from_rgba8` logs a warning and substitutes a transparent pixel
  for invalid data. Linux video playback preserves the first paused frame.
- Native file and image operations report a failed worker through their existing
  error or cancellation paths. `background::try_run` reports runtime startup
  failures. `unblock` now panics if a worker exits without a result. Use
  `try_unblock` to handle failures.

### Added

- `DELTAUI_PERF_OVERLAY=1` (web `?perf-overlay`) shows per-window FPS, renderer,
  scene and render times, peak frame gap and a history of the last 64 gaps.
- `try_use_window`, `WindowHandle::is_closed`, `ImageSource::try_from_rgba8`,
  `try_provide_context`, `Signal::try_set_if_changed`, `Binding::try_with`,
  `Binding::try_set`, `StoredValue::try_update_value`, `StoreVec::try_push`,
  `try_insert`, `try_remove` and native `try_unblock`.

## 0.6.44 - 2026-12-19

### Fixed

- `node_editor` now clips its canvas to its bounds so nodes, connections and labels
  cannot overlap adjacent panes.

## 0.6.43 - 2026-12-19

### Added

- `WindowHandle::set_transient_parent` attaches a Wayland dialog to an XDG portal
  `wayland:` parent using xdg-foreign v2. `ParentWindowError` lets portal backends fall
  back when the parent or protocol is unavailable.

### Fixed

- Padded content inside a height-limited scroll view in a modal could receive a negative
  width during intrinsic layout, causing invalid overflow bounds and a panic in debug builds.

## 0.6.42 - 2026-12-19

### Fixed

- A frame that changes thousands of small things no longer stalls for seconds with partial
  redraws on. Panning a `node_editor`, whose background grid moves as a whole, took about 2 s
  per frame at 1280×720 and about 2 min at 2560×1440: finding what to draw again compared every
  pair of changed rectangles over and over. Many rectangles are now gathered by their place in
  the window first.

## 0.6.41 - 2026-12-19

### Fixed
- A `virtual_list` with millions of rows no longer garbles the layout around it: a footer below a list of 5 million rows moved by pixels, one below a billion rows jumped to the top of the window. The layout computes in `f32` and was given a content box as tall as all rows together. It gets a box of at most about 4M px now, which moves along as the list is scrolled; the scroll offset, its range and the scroll bar still describe the whole list, exactly (`f64`), so a list of 137 billion rows can be scrolled to any row, also with the wheel and the scroll bar, and to its last row.
- Layout positions that are read back (hit testing, painting, accessibility, `rect_of`) are rounded in `f64`; far from the window's origin `f32` could no longer tell rows apart (all rows of a very long list showed at the same place).
- Scroll tiles are not used for a scroll area that is more than 2^30 device pixels long or scrolled that far; it is painted from its children, where the tiles overflowed.

## 0.6.40 - 2026-12-19

### Fixed
- A `virtual_list` (or anything else that fills its parent) in a `tabs` panel that is not selected at startup was laid out as tall as all its rows and built every one of them, which never finished for a large list. `switcher` copied the size wishes of its shown child once, when it switched; a child that fills in later (the lazily built panel of a tab, any `dynamic`) left it with the empty placeholder's. It follows the child now.
- `virtual_list` builds a row in constant time instead of counting the rows built so far (building n rows took n² steps), and keeps at most 2000 rows built, so a layout that gives it too much height makes it slow to look at instead of freezing the UI thread.

## 0.6.39 - 2026-12-18

### Fixed
- `themed(f, scroll(content))` and the other widgets that take their content as an argument: `scroll`, `card`, `button`, `collapsible`, `badged` and `split` built the content when they were called, before `themed` existed, so it was outside the scope and kept the app's theme. They build it when they are built now, like `container` and `row` always did.

## 0.6.38 - 2026-12-18

No changes to the libraries. The repository gained Theme Studio (`crates/theme_studio`, not published): a theme editor with an MCP server for making themes with an assistant, and a version tag now also publishes the gallery and Theme Studio as Arch packages.

## 0.6.37 - 2026-12-18

### Fixed
- Resizing table columns: the handle between two flexible columns (the default) did nothing; it moves the edge between them now, and they keep their ratio when the table's width changes. The first few pixels of a drag (the drag threshold) no longer get lost, and a column dragged below its minimum width no longer runs away from the pointer: its width follows where the pointer is since the press. In a table with `scroll_x()` a flexible column becomes a fixed one when it is resized.

## 0.6.36 - 2026-12-18

### Added
- `drag_out` also works on X11: files and text can be dragged out of a desktop window into other X11 applications (XDND source on a connection of its own, `x11rb`). The cursor shows whether the target under it accepts the drop, and Escape, losing focus or closing the window cancels the drag.
- The mouse's back and forward buttons arrive as the browser navigation keys (`NamedKey::BrowserBack` / `BrowserForward`) on the desktop, the same shortcuts as in the browser, instead of both being pointer button 3.

### Changed
- Wayland and X11 share the parsing and writing of `text/uri-list` for dragged files: paths that are not UTF-8 survive, and non-local or malformed URIs are rejected.

## 0.6.35 - 2026-12-17

### Changed
- Smooth scrolling with the mouse wheel: a notch moves the target of the scroll area, and the area glides there (about 90 % of the way after 160 ms, the same at any refresh rate). Notches that follow each other add up, and an area at its end passes the wheel on to the one around it as before. Touchpads (which send small steps of their own) are not smoothed; a key, the scroll bar or the app moving the area ends a glide. On the desktop, Android (a connected mouse) and the web (line deltas, or whole steps of 40 px and more). `Harness::scroll_wheel_notch` does the same in tests (`animate` lets the time pass).

## 0.6.34 - 2026-12-17

### Added
- `DELTAUI_FRAME_STATS` also prints the percentiles of the work per frame (`work p50 / p95 / max`), and `Harness::scene_stats()` counts what a frame's scene is made of (fills, strokes, glyph runs, clips, layers), for measuring what a page costs.

### Changed
- New text that takes the same room as the old (a counter, a clock, a price in tabular digits; text that does not wrap) no longer lays out the tree again: only the text is drawn again, and scroll tiles see a paint change instead of a layout change. A live dashboard needs about 20 % less scene time on a phone (the gallery's benchmark page: 4.3 to 3.35 ms on a Snapdragon 888) and about half as much on the desktop.

## 0.6.33 - 2026-12-17

### Added
- Partial redraws in the browser (WebGPU and WebGL2 canvas), the same policy as on the desktop (one shared `Presenter`): on by default, `?partial=off` turns them off, `?partial=verify` draws every frame a second time and logs to the console whether it is identical. A live dashboard costs about 20 % less GPU time in Chrome; scrolling pages are unchanged.

### Changed
- Partial redraws hash what they compare with a fast hasher instead of SipHash (about 5 % of the CPU time of a frame with many small boxes), and line charts with a dense line (points a few pixels apart) use bevel joins, which cost about 15 % less to draw and look the same.

## 0.6.32 - 2026-12-17

### Added
- Partial redraws on the GPU renderer (on by default; `DELTAUI_PARTIAL=0` turns them off): a frame is compared with the one before from their scenes (`damage.rs`), and only the rectangles that differ are drawn, into a texture that keeps the last frame and is copied to the window. A change the tree does not know of can't be missed, since what is compared is what is drawn; frames with filters or masks, a new size or more than half of the window changing are drawn whole. Frames that change everything (scrolling) still render straight into the window; the texture and the copy are only used after two frames with small changes. A ticking label in a static page costs about 38 % less CPU and 36 % less GPU time; pages that scroll or animate everywhere cost the same as before. `DELTAUI_PARTIAL_VERIFY=1` draws every frame a second time, whole, and logs any pixel that differs from what went to the window.

## 0.6.31 - 2026-12-17

### Changed
- Scroll tiles survive a live dashboard: a layout change no longer drops all tiles of a scroll area. The layout is compared once it is done, and only the tiles that show what moved or changed size are rendered again. A node whose content keeps changing (a ticking number, a progress bar) is drawn live above the tiles instead of in them. On the gallery's benchmark page at phone width the area is drawn from tiles in about two thirds of the frames (before: never).
- `Harness::take_tile_counts` reports what the scroll tiles did over the frames drawn with `render_gpu_tiled`.

## 0.6.30 - 2026-12-17

### Added
- Themes as data (feature `serde`): `ThemeSpec` is the serde form of a `Theme`, a partial overlay on a base theme (`dark`, `light`, `high_contrast_dark`, `high_contrast_light` or `cybercore`) with colors as `#rrggbb[aa]` strings. `Theme::from_json` and `Theme::to_json` read and write a theme file; component styles (colors, border, radius, shadow, accent bar, corner marks, opacity and their hovered, focused, pressed and disabled states) are part of it. Unknown keys are errors. See `docs/theming.md`.
- A theme as one line of text: `Theme::to_base64`, `Theme::from_base64`, `Theme::from_encoded` (JSON or base64) and `Theme::from_env("NAME")`, for an environment variable or a command line argument.
- The gallery's theme editor saves and opens theme files and copies or pastes them as JSON or base64.

## 0.6.29 - 2026-12-16

### Fixed
- Custom decorations: a modal layer's scrim covered the title bar and the resize borders, so the window could not be moved, resized or closed while a dialog was open. The window's own frame now stays usable under the scrim.

## 0.6.28 - 2026-12-16

### Fixed
- The mouse wheel scrolled nothing in windows with custom decorations: the invisible resize borders covered the content and swallowed the event. The wheel now tries every node under the pointer, topmost first, until one scrolls.

## 0.6.27 - 2026-12-16

### Changed
- Custom window decorations are drawn on Windows only; on Linux the system's decorations stay for now.

## 0.6.26 - 2026-12-16

### Added
- `App::custom_decorations(true)` and `WindowOptions::custom_decorations(true)`: deltaui draws the window's title bar (icon, title, minimize, maximize and close) and the borders to resize from in the app's theme instead of the system's. On Windows and Linux; elsewhere the system's decorations stay. `Cursor::ResizeNwse` and `Cursor::ResizeNesw`, `Harness::with_decorations`.

### Fixed
- The GPU renderer is no longer chosen when the only adapter is a software one (Windows' "Microsoft Basic Render Driver" in a remote desktop session, llvmpipe): its shaders ran on the CPU at 70 to 230 ms per frame, against 1.5 ms with the CPU renderer. `Renderer::Gpu`, `DELTAUI_RENDERER=gpu` and `WGPU_ADAPTER_NAME` still select it.

## 0.6.25 - 2026-12-16

0.6.24 was tagged but never published to crates.io; this release includes it.

### Changed
- Scroll tiles are on by default: big scroll areas are cut into tiles of about half a viewport, drawn once to GPU textures and composited while they scroll (`DELTAUI_SCROLL_LAYER=0`, or `?layers=off` on the web, turns them off). They hold back only the tiles a change overlaps, work for nested areas, stay within 128 MB of texture (64 MB on Android) and switch themselves off with the CPU renderer or without a web GPU.
- The Vello fork is rebased on `sparse-strips-v0.5.0` (`deltaui_vello_common`/`cpu`/`gpu` 0.5.0, `deltaui_glifo` 0.6.0). `deltaui_vello_gpu` uploads per-frame data with `Queue::write_buffer` instead of a staging belt: less work in the browser's GPU process.
- Dependencies are up to date except `wgpu` 31 (the Vello fork is on 30), `zbus` 6 (no blocking API), `jni` 0.22 and `accesskit_android` 0.10: `imaging` 0.0.3, `usvg`/`resvg` 0.51, `taffy` 0.16, `parley` 0.14, `syn` 3 and others. Scroll tiles are `imaging` external images now.
- With `parley` 0.14 a line of text in the default style is a pixel shorter (20 instead of 21 px).

### Added
- `scripts/perf.py run parity` compares the gallery in Wasm and natively with the same pages in HTML (CPU, GPU time, memory); `docs/performance.md` has the results.

## 0.6.24 - 2026-12-15

### Added
- `.cached()` marks any container as a section that reuses its rendered pixels while it scrolls (`cached_scroll_section` is a container with it). The frame statistics (`DELTAUI_FRAME_STATS`) count cached sections per frame by outcome: drawn from a snapshot, drawn live, off the pixel grid, not eligible.

### Changed
- Scrolled content is drawn on whole device pixels. The stored scroll offset stays exact, so flings and input are unchanged. Text no longer shimmers at fractional offsets, and `cached_scroll_section` keeps using its snapshot while a list flings, not only at rest.
- Cached sections and rectangular clips accept edges that differ from a device pixel by rounding error only.
- Sections inside a clipping container (a card with `.clip()`) in a scroll area are warmed ahead of the scroll like others.
- Snapshot textures are uploaded one per frame instead of dropping all but the last, and the GPU image cache makes room for the scroll cache's pixels so they are not evicted before they are drawn.

### Fixed
- A snapshot that fails to rasterize (or whose thread panics) is remembered without an image and no longer queued again every frame.

## 0.6.23 - 2026-12-15

### Added
- `cached_scroll_section` reuses rendered pixels of eligible scroll sections while preserving input and accessibility.
- The Gallery includes rendering comparisons against HTML and frame profiling for WebGPU touch scrolling. The experimental `quad=single` mode draws cached sections and live content in one Vello render.

### Changed
- CPU and GPU renderers use a rectangular clip directly when its edges align with device pixels.

## 0.6.22 - 2026-12-11

### Changed
- Touch flings retain more of the finger's speed, allow a higher initial speed, and glide longer.

## 0.6.21 - 2026-12-11

### Fixed
- Overlapping avatars draw centered rings within their original bounds.
- The Gallery clips the pan-and-zoom demo to the rounded edges of the gesture board.

## 0.6.20 - 2026-12-11

### Fixed
- Touch drags handled by an element inside a scroll area take precedence over scrolling and pull-to-refresh.

## 0.6.19 - 2026-12-10

### Added
- Version tags publish a signed arm64 Gallery APK and its SHA-256 checksum on Forgejo.

### Fixed
- The scaled rendering test passes across system font configurations and tests device-pixel alignment separately.

## 0.6.18 - 2026-12-10

### Changed
- The web host skips redraws when a resize notification leaves the canvas size and scene unchanged. It also avoids scheduling a redundant redraw when the current frame can handle the update.
- The CPU renderer reuses the destination buffer without zeroing it first. Vello clears the full destination, including untouched transparent pixels.

## 0.6.17 - 2026-12-10

### Changed
- Android requests direct delivery of finger motion so the render loop can use newer touch positions during a drag. Apps can override `DeltauiActivity.deltauiDirectTouchEnabled()` to select batched Android delivery at the start of a gesture.

## 0.6.16 - 2026-12-09

### Fixed
- Touch scroll momentum advances on host frames, keeping motion smooth on high-refresh displays. On Android, active drags request the next display callback before drawing.
- Virtual lists reuse their measured row offsets and keep mounted rows in reading order when scrolling back.
- Switches in closing overlays keep their last painted knob position after their reactive owner is disposed.
- Web autofill only collects and sorts fields when their registration changes.
- The Android benchmark keeps requesting frames while running with a static scene.

### Added
- The gallery has a virtualized inventory benchmark with 250 cards and a larger data set option.

## 0.6.15 - 2026-12-06

### Fixed
- Custom drawings (`Custom` nodes, such as a terminal's view) start on a whole device pixel. Layout puts them on whole logical pixels, which at a scale of 1.25 or 1.5 can be a fraction of a device pixel off, so the edges a drawing puts on device pixels with `PaintState::scale` blurred across two of them: rows of one background color, each a rectangle of its own, had a darker line between them. A drawing moves by less than half a device pixel for this; rotated or skewed ones stay where they are.
- A window that only changes its scale (moved to another display, same logical size) draws its custom drawings again, with the new `PaintState::scale`. They kept the old one until something else made them draw.

## 0.6.14 - 2026-11-30

No changes to the crates apart from the version number.

### Fixed
- The gallery's page tests no longer fail now and then because a value that changes by itself was blamed on the mouse.

## 0.6.13 - 2026-11-29

### Added
- `learning(false)` on text fields asks the on-screen keyboard to learn nothing from what is typed, for secrets that stay in sight (Android). `password_input` asks for it by itself, also while the password is shown.
- `icon_menu_button`: a `menu_button` that shows only an icon, such as the three dots after a list's row.
- `DynamicTabsView::leading`: a view before the tabs, such as a button that opens a drawer. It stays in place while the strip scrolls.
- Android: `ime::set_custom_input` now works there. A custom view that takes typed text (a terminal) gets the on-screen keyboard: typed text arrives at its `text` handler, a word being composed at `preedit`, and Enter, Backspace and Delete as keys, however the keyboard does them. The keyboard is asked not to suggest words and not to learn from what is typed. Before, no keyboard came up for such a view.

### Fixed
- `on_tap` and `on_long_press` lost most taps of a real finger: moving more than 4 px counted as no tap. A finger may now move 16 px (8 px before a drag starts, where the view has `on_drag`). A mouse is as before.
- Android: arrows, check marks and other symbols the default font lacks are shown (from the bundled symbol fonts and the system's), instead of empty boxes.
- Android: monospaced text (`.mono()`, code blocks, custom views using the generic `monospace`) is shown in a monospaced font. It came out in the proportional default font.
- Android: lifting a finger after swiping over the text field being edited no longer brings back a keyboard that was hidden; only a tap does.

## 0.6.12 - 2026-11-28

Two crashes: one when a dialog was confirmed, and the segmentation fault that followed any panic on Wayland.

### Fixed
- A text field that was being closed could still crash the app with "a signal was used after it was disposed" (`touch_selection.rs`), seen when confirming a dialog. The fix of 0.6.8 covered only part of it.
- Wayland: a panic of the app's code on the UI thread ended in a segmentation fault, which came on top of the panic and hid it, also from the exit code and from core dumps. The app now ends like any program that panics.

## 0.6.11 - 2026-11-28

Tabs of one width.

### Added
- `DynamicTabsView::tab_width`: all tabs get the same width, with titles that don't fit cut off with "…".

## 0.6.10 - 2026-11-28

The tab strip takes other drags.

### Added
- `DynamicTabsView::on_drop_into_strip`: the tab strip takes drags from elsewhere too, such as a part of a tab's content that is to get a tab of its own, with the position it was dropped at. Held over a tab for a moment, such a drag shows that tab, so that it can go on into its content.

### Fixed
- A drag went on forever, with its preview left on screen, when the view it started on was hidden or removed before the release, as when the app switched tabs. A hidden source now keeps the pointer; with a removed one the drag is cancelled.

## 0.6.9 - 2026-11-27

A fix for Android.

- Android: a panic no longer makes the app crash again and again. The panic used to abort the
  process with its activity open, which Android starts again with the same saved state (until
  the app was killed in the system settings). Now the crash report is written, the task is
  closed (`finishAndRemoveTask`) and the process ends, so nothing restarts it.
- Android: when the last two starts died within a minute, the next start ignores the saved state
  (`persisted` values), in case that state is what the app panics on.

## 0.6.8 - 2026-11-27

A fix for Android.

### Fixed
- Android: closing a dialog whose text field had the focus (a model picker with a search field, picked with a tap) closed the app with "signal was used after it was disposed". The focus goes back to what had it before the dialog, and the field's focus handler then ran on the signals of the disposed field, the touch selection handles' among them. A field whose component is gone now only tells the keyboard to hide.

## 0.6.7 - 2026-11-27

Tabs can be dragged out of their strip.

### Added
- `DraggedTab`: what is dragged when a tab of `dynamic_tabs` is, with the tab's key. A `drop_target` of this type takes tabs dragged out of the strip.
- `dragged::<T>()`: what is being dragged inside the app, for drop zones that show only for what they can take.
- A dragged tab's icon and title follow the pointer, and the tab it is held over is highlighted.

### Fixed
- A drop target that exists only during a drag could disappear before it got the drop.

## 0.6.6 - 2026-11-27

A question before a window closes, lower tabs, and Shift+Enter in fields.

### Added
- `DynamicTabsView::compact`: a lower tab strip, for tools where every row of the content counts.
- `on_shift_enter` for text fields: Shift+Enter in a single-line field can do something else than Enter, like going backwards in a search.
- `WindowHandle::on_close_request`: asked before a window closes; while it answers `false` the window stays open, so an app can first ask the user.

### Fixed
- `dynamic_tabs` scrolls its strip to the tab that gets selected. A tab added past the end of a full strip, or one chosen by the app or from the keyboard, stayed out of sight.

## 0.6.5 - 2026-11-27

Icons in tabs, and text as heavy as kitty draws it.

### Added
- `DynamicTabsView::icon`: an icon before each tab's title, which follows the signals its function reads.
- `low_level::linear_text_over`: a glyph run with a solid brush on a known background can be blended as in linear light, as kitty draws text. Light text on dark looks fuller, dark text on light thinner. Pass the result as the run's `brush_transform`. Exact for grays, close for colors; other drawing, transparency included, is unchanged. Needs the forks `deltaui_vello_common`, `deltaui_vello_cpu` and `deltaui_vello_gpu` 0.4.1 and `deltaui_glifo` 0.5.1.

## 0.6.4 - 2026-11-27

### Added
- `App::app_id`: the Wayland app ID and X11 window class of the app's windows, so that the desktop can match them to the app's `.desktop` file. Wayland windows had no app ID.

## 0.6.3 - 2026-11-27

What a terminal session manager needed: custom views that take text, menus from code, and more.

### Added
- `ime::set_custom_input` and `ime::set_custom_caret`: custom views that take text can use the input method.
- `clipboard::write_primary` and `clipboard::read_primary` are public.
- `virtual_list_following`: a virtual list that scrolls to the row its `target` gives.
- `popup_menu`: a menu opened from code, for views that handle the pointer themselves.
- `SplitView::on_resize`: called when the user moves the divider.
- `idle_time`: how long the user has not used any window of the app, such as for locking it.

### Fixed
- Desktop: dead keys and Compose sequences typed the base key (a dead `^` followed by Space typed a space). Keys now carry the composed text.
- `dynamic_tabs`: a tab's text follows the signals its `title` function reads; it was read once.

## 0.6.2 - 2026-11-26

Faster frames on phones.

### Changed
- The GPU renderer records the scene and the copy to the swap chain into one command submission per frame (a transparent window no longer needs a clear pass of its own; vello clears the target to transparent).
- Text that is upright, filled and at most 128 px is drawn from vello's glyph atlas instead of through its outlines every frame, which was most of the CPU time of a text-heavy frame.
- A glow (a text shadow with no offset) is drawn as rings of copies of the glyphs instead of a blur filter layer, which costs a dozen render passes per frame on a phone GPU.
- Android: the render thread reports each frame's duration to the system through a performance hint session (ADPF, API 33), so the CPU clocks rise in time and a 120 Hz display no longer settles at 60 fps.

## 0.6.1 - 2026-11-26

Table columns line up.

### Fixed
- Flexible table columns (the default) lined up neither between rows nor with the header: each row split the free space from its own content widths, so one long cell shifted every column after it in that row only. A flexible column takes its share from a zero basis now, so widths depend only on the table's width and the factors. A table with `scroll_x()` still sizes flexible columns by their content.

## 0.6.0 - 2026-11-26

Text no longer leaves its box.

### Changed
- **Breaking:** `text(..)` is a label now: one line that ends in "…" when it doesn't fit (`Overflow::Ellipsis`), where it used to keep the width of its text and run over its neighbours or the edge of the page. A label in a row shrinks to the room it gets. `Overflow::Visible` is renamed `Overflow::Grow` and has to be asked for with the new `TextView::overflow`.
- Wrapped text (`.wrap()`, `.max_lines(n)`) breaks a word that is wider than the box instead of running over it; a wrapping label in a row no longer shrinks to a single letter.
- `.clip()` on a label keeps the ellipsis; use `.overflow(Overflow::Clip)` for a hard cut.
- Form and schema-form errors, tooltips, file picker messages and timeline details wrap.

### Added
- `paragraph(text)`: wrapping text, for sentences (`text(..).wrap()`).
- `TextView::overflow(Overflow)`.
- Debug builds print a line (once per node and size) when a child sticks out of a parent that neither clips nor scrolls. `DELTAUI_OVERFLOW_WARN=0` turns it off.

## 0.5.10 - 2026-11-26

Transitions run smoothly on Android.

### Fixed
- On Android, style transitions and enter and exit animations advanced in jumps (a 400 ms transition drew about 6 frames, 50-190 ms apart). The host didn't ask for the next frame while something was moving, so the animation only went on when another event woke the loop. It draws the next frame on the next vsync now (about 30 frames, 8-17 ms apart).

## 0.5.9 - 2026-11-20

Bitmap emoji on the GPU, and a box for a glyph that can't be drawn.

### Fixed
- 0.5.8 panicked on the GPU renderer when a bitmap color emoji was shown (`pixmap image sources are not supported by Vello GPU`). Runs with bitmap glyphs now go through `vello_gpu`'s glyph atlas, so the emoji are drawn on the GPU. A bitmap run above 128 px or turned or skewed is skipped (and reported once) instead of crashing.

### Changed
- A glyph that still can't be drawn shows the font's `.notdef` box instead of nothing; the glyph is found once and remembered.

## 0.5.8 - 2026-11-20

Color bitmap emoji, and app fonts before system fonts.

### Fixed
- Emoji from bitmap color fonts (Noto Color Emoji's CBDT, which is PNG) were not drawn: `glifo` was built without its `png` feature, so those glyphs failed (a missing emoji, and before 0.5.7 a lost frame). The feature is on now.
- Fonts added with `App::font`, `register_font` and friends come before the system's fonts in the glyph fallback (they were behind them, so a system font won for characters both had). The bundled symbol fonts stay last.

## 0.5.7 - 2026-11-20

A glyph or image that can't be drawn no longer costs the frame.

### Fixed
- A glyph a font could not provide (or an image that could not be used) made the whole frame fail: nothing was drawn or presented and the window looked frozen for as long as that text was on screen. Now only that glyph or image is missing, the rest of the frame is shown, and the problem is reported once per process. Errors that invalidate the whole scene (unbalanced clip or group stacks) still fail the frame.

## 0.5.6 - 2026-11-20

Crash reports from an in-memory log.

### Added
- `crash`: crash reports without log files. The last ~256 KB of log lines (`tracing` events of INFO and above, deltaui's own diagnostics, `crash::note(..)`, on Android what goes to logcat) are kept in a ring buffer in memory and written to `<dir>/crash-<time>-<pid>.txt` only when the process dies: on a Rust panic (message, location, backtrace) and, on Linux, Android and macOS, on `SIGSEGV`, `SIGBUS`, `SIGILL`, `SIGFPE` and `SIGABRT` (fault address, then a best-effort backtrace; the previous handler runs afterwards, so Rust's stack overflow message and Android's tombstone stay). `crash::install(dir)` or `App::crash_reports(true)` (the app's data directory, `crashes`) turns it on; `crash::pending()` lists the reports of earlier runs (`text()`, `dismiss()`), `crash::set_info(k, v)` adds header lines (the GPU adapter is added by deltaui), `crash::record(..)` forwards events from an app's own `tracing` subscriber. Ten reports are kept. Not caught: being killed from outside (OOM killer, `SIGKILL`), hangs, native crashes on Windows (panics only), the web.

## 0.5.5 - 2026-11-20

Video playback (feature `video`) and a video player widget.

### Added
- Feature `video` (off by default; without it none of this is compiled): `video::Video`, a player handle with `play`, `pause`, `toggle`, `seek`, `seek_to_live`, `set_volume`, `set_rate`, `set_looping` and signals for `state` (`Opening`, `Buffering`, `Playing`, `Paused`, `Ended`, `Error`), `position`, `duration` (`None` for a live stream), `buffered`, `size`, `caps` (`seekable`, `has_audio`, `rate_control`) and `is_live`. `video(&video)` is the view (an `ImageView`: `fit`, `alt` and the style work as for `image`).
- `video::VideoSurface`: the latest picture of a video, written with `push_frame` from any thread, so an app can play frames it decodes itself (`VideoSource::Frames`). The GPU renderer keeps one texture per surface and writes each new picture into it instead of making a texture per picture.
- `VideoSource::{Url (with headers), File, Bytes, Frames, TestPattern}`. `TestPattern` is a generated video (seekable, or live) that runs on the UI clock on every platform and in tests. Players: **Linux** (GStreamer's `playbin3` through `dlopen`: nothing to link at build time, `Unsupported` where it is missing; files, bytes, URLs with request headers, live sources, audio) the **web** (a `<video>` element read back through a canvas; tried in headless Chromium) and **Android** (the framework's `MediaPlayer` into an `ImageReader` through `DeltauiVideo.java`, YUV converted in Rust; tried on a OnePlus 9 Pro: play, pause, seek, loop, end). **Windows** (Media Foundation's media engine in frame-server mode through Direct3D 11; tried under Wine 11 only, not on Windows itself). macOS and iOS have none yet: files, bytes and URLs end in `VideoState::Error(VideoError::Unsupported)` there.
- `video::video_player(&video)`: a finished player widget. Play button, control bar (play/pause, skip, time, seek bar with buffered part, settings, full screen), live badge, auto-hiding controls, title. Gestures: double tap on the sides to skip (taps add up), press and hold for double speed, sideways drag to seek, keys. The app chooses what is offered with `Features` (`ALL`, `MINIMAL`, `NONE`, flags such as `DOUBLE_TAP_SKIP`, `HOLD_SPEED`, `SWIPE_SEEK`, `KEYBOARD`, `TITLE`, `FULLSCREEN`).
- Quality chooser: `Video::open_qualities(vec![VideoQuality::new(label, source)])`, `qualities()`, `quality()`, `set_quality(i)`; a switch resumes position, play state, volume, speed and looping.
- Pictures above 4K (3840 px on the long side, `MAX_VIDEO_SIDE`) are scaled down by the surface; invalid frames are dropped.
- `Gestures`: `on_long_press_end`, and `TapEvent.touch`; a long press is not cancelled by the drag threshold.
- Linux: the first picture of a paused video no longer goes missing sometimes.
- Gallery: a Video page (sources, feature presets, a quality demo).

## 0.5.4 - 2026-11-19

Open a file with the system's default program, or share it.

### Added
- `open_with_default(name, mime, bytes)`, `open_path_with_default(path, mime)` and `share_file(..)`: open a file in the system's default program, or share it. Desktop: a private per-call folder plus the OS opener, detached. Android: `ACTION_VIEW` / `ACTION_SEND` with a content URI and a read grant, through `dev.hibas.deltaui.DeltauiFiles`, a small read-only content provider in deltaui's Java part (no AndroidX); the app declares it in its manifest (the template and gallery do; snippet in the Platforms chapter). Web: a `Blob` URL in a new tab, or a download if the tab is blocked. `share_file` also works on the web where the browser can share files (`navigator.share`), and refuses no file type (it never starts the file); elsewhere it falls back to `FileDialog::save`.
- `OpenError` (`NoProgram`, `Blocked`, `InvalidName`, `Unsupported`, `Io`) and `is_blocked_name`: when opening, programs and scripts (`exe`, `bat`, `sh`, `desktop`, `jar`, `AppImage`, `apk`, ...) are refused on every platform; only the last component of the name is used, and an empty name, `.` and `..` are rejected.
- Testing: `opened_files()` on the harness records what would have been opened.

## 0.5.3 - 2026-11-18

Android desktop mode: the scale follows the window to another display.

- Android: the scale follows the window to another display. The density came from the native
  configuration, which keeps the value of the display the app started on; moved to an external
  display in desktop mode (or started on the phone and shown there), everything stayed too large.
  It now asks the activity's own configuration, which follows the display.

## 0.5.2 - 2026-11-18

A text area that sends with Enter (`submit_on_enter`, Shift+Enter for a new line), a layout fix
for fixed-height fields in a row, and the Android keyboard forgets its word when the app clears a
field.

### Added
- `text_area(..).submit_on_enter()`: Enter calls `on_submit`, Shift+Enter starts a new line (Ctrl+Enter still submits). While the input method composes a word, Enter goes to it; Android's on-screen keyboard keeps its Enter for new lines (its key events are told apart from a hardware keyboard's).
- Gallery: a message field on the Inputs page that sends with Enter.

### Fixed
- A fixed height kept a node from shrinking along a row (and a fixed width along a column): a text area with a height beside a button in a narrow row pushed the button out. Only a fixed size along the row's own direction keeps it from shrinking now.
- Android: when the app put a new text into a field (cleared it after sending, say), the keyboard kept the word it knew and offered it again; it starts over now, as with `setText` in Android's own fields.

## 0.5.1 - 2026-11-18

Android release builds: deltaui ships its R8 rules, and a permission that can't be asked (as when
R8 removed deltaui's Java part) is an error the app can show instead of a wait that never ends.

### Added
- `permission::try_granted` and `permission::try_request` tell a failure to ask apart from a "no": on Android, when the call into deltaui's Java part fails (as when R8 removed it from a release build), they answer `Err(reason)`. `camera::try_request_permission` likewise; `camera::scan_code` fails with `CameraError::Failed(reason)` then instead of waiting forever.
- deltaui ships its R8/ProGuard rules: `android/proguard-rules.pro` in the crate, next to its Java part. The app template and the gallery use them; a Gradle setup of its own adds them to the release build type (see the book's Platforms chapter).
- Gallery: "Ask for a permission" on the Overlays page.

### Fixed
- `permission::request` waited forever when the system couldn't be asked; it answers `false` right away now and logs why. `permission::granted` logs why when it can't tell.
- The gallery's release build kept only `DeltauiActivity` from R8: it removed `DeltauiPermissions`, `DeltauiBridge` and `DeltauiGeometry`, so asking for permissions failed there.

## 0.5.0 - 2026-11-18

Devtools (feature `devtools`): an inspector for the widget tree and the reactive graph, opened
with Ctrl+Shift+I, in a window of its own on the desktop and docked at the bottom on the web and
Android. The calendar chooses months and years and keeps to a minimum and a maximum date, and a
modal window dims the one it belongs to. A sweep through the gallery (and a check of every page
that clicks each control) fixed about twenty bugs: pages scroll over text fields, sliders only
move while pressed, nothing outlives its window. Breaking: a task a click starts with
`spawn_local` now ends with the click's component (see Changed).

### Added
- Testing: `WidgetInfo::clips()` tells whether a node cuts off what lies outside its box. The gallery checks every page at a phone's and a desktop's width: nothing sticks out of its parent, every picture has a size, every scroll area scrolls, moving the mouse changes no value, and clicking any control (each on a fresh page) leaves the page and what it opens in shape.
- Devtools, step 1a: `deltaui_reactive`'s feature `devtools` (deltaui's `devtools`) looks into the reactive graph: `reactive::inspect::snapshot()` lists every owner, signal, memo and effect with where it was created, its owner and children, what it reads and who reads it, how often it ran and whether it waits to run. `Signal::named("count")` and `Memo::named(..)` (for `Debug` values) give a node a name and make its value visible; `#[derive(Store)]` names its fields `Type.field`, with their values when the field's type is `Debug`. `inspect::hide(&owner)` leaves the devtools' own UI out. Without the feature, `named` costs nothing (MIS-18).
- Devtools, step 1b: the inspector (feature `devtools`). Ctrl+Shift+I or `devtools::toggle()` opens it, in a window of its own on the desktop and as a panel docked at the bottom of the app on the web and Android. **Elements** shows the widget tree of every window with each node's box, state, layout and style layers, outlines the selected node in the app, and **Pick** selects the node clicked next. **Reactive** shows the owners, signals, memos and effects by owner with their origin, reads, readers, run counts and the values of named nodes, with a filter. `devtools::elements()` is the widget data as plain values. The gallery has the feature (`--features devtools`, also `android/build.sh --features devtools`) and names its counter's signals (MIS-18).
- `calendar` and `date_picker`: the title switches to the months of the year and then to the years of a decade, so a far date is a few clicks away; choosing a year shows its months, a month its days. The arrows page by month, year or decade. `min` and `max` hold at every level: months, years and arrows that only reach dates outside the range are disabled, and days outside it are disabled for screen readers too.
- A modal `window(..)` dims the window it belongs to while it is open (the theme's scrim, fading in and out), so it's clear why that window takes no input.

### Changed
- Breaking: a task an event handler starts with `spawn_local` belongs to the handler's component, like every other task, and ends with it. Before, it ran on after the component was gone, and the code after its `.await` panicked on the component's signals (a confirmation awaited from a page that was closed meanwhile). Work that must finish anyway goes to `spawn_detached`, or to `spawn_in` with a longer-lived owner; an `action` belongs to the component that created it. Entries of menus and the action buttons of toasts run in the component that opened the menu or showed the toast, so what they start (a paste, a confirmation, an undo) goes on after they closed.

### Fixed
- `split`: the divider followed the mouse when it only passed over it; it moves only while dragged now.
- Disabling a focused widget that has a tooltip (a button that disables itself when clicked) panicked: its focus handler ran while the tree was still borrowed. Such handlers now run once the tree is free.
- `image_viewer` showed nothing: its canvas had no size. It fills the viewer now.
- `pagination` spans its container: the arrows sit at its edges and the pages share the space between them, whichever pages show; they wrap onto a second line only when too narrow.
- `image_async`: a picture taller than its box (a portrait photo in a landscape box) grew the box and ran out of it; it fits the box now, with the fit (`Cover`, `Contain`, ...) deciding what shows.
- Gallery: the Layout page's 16:9 box and the Motion page's growing bar stuck out of their cards on a phone; the sidebar's language menu and the theme editor's color list outgrew their room with a larger spacing.
- Toasts and the devtools panel (docked at the bottom) ignored the window's insets: on Android the navigation bar and the soft keyboard covered them. They stay above both now.
- The built-in file picker in a narrow window squeezed its row of places (Home, Documents…) to a few pixels when the folder had many files.
- `timeout` and `interval` set by an event handler ran on after their component was gone and panicked on its signals (leave a page within two seconds of a reminder); they end with their owner now, as documented.
- A window's toasts and an open dialog or file picker outlived the window: their effects ran on (and panicked) when the theme changed later. They go with the window now; the code awaiting such a dialog doesn't resume.
- Testing: the harness never opens a URL (`Harness::opened_urls()` lists them) and always uses the built-in file picker; `Harness::controls()` lists every usable control (`interactives()` misses plain buttons).
- A page stopped scrolling while the pointer was over a text field: a field that has nothing (more) to scroll passes the wheel on now, so a text area at its end hands over to the page. A single-line field scrolls along its line with a sideways wheel or Shift + wheel; the plain wheel is the page's.
- A right or middle click set a slider or range slider to where it was clicked, and could grab a split's divider; only the primary button (or a finger) drags them now.
- A slider changed its value when the mouse only passed over it; it follows the pointer only from the press to the release now.
- A scroll offset follows content that shrinks: switching a scrolled page to a shorter one no longer leaves it scrolled past the end, out of reach.
- `split` no longer stops a pane that scrolls itself (a list, a tree, a table, `scroll(..)`) from scrolling: it clipped the pane by replacing its `overflow: scroll`.

## 0.4.0 - 2026-11-18

Android runs on deltaui's own host on `android-activity`, with its own `InputConnection` for the
soft keyboard (suggestions in the middle of a word, select all, no flicker between fields, the
keyboard stays up on rotation), and the desktop is back on crates.io's `winit` and
`accesskit_winit`: no winit fork any more. `canvas` draws with deltaui's own painter
(`deltaui::draw`). Breaking: the `canvas` closure takes `&mut deltaui::draw::Painter` (see
Changed).

### Added
- Selectable text (`selectable_text`, read-only fields) no longer brings up the soft keyboard or activates the input method when it takes the focus, and draws no caret (nor a caret handle on touch); selecting with the mouse, the keyboard or a long press works as before.
- Android: the soft keyboard stays up for the field when the phone turns or the window goes floating or back to full screen (GameActivity gave its surface the focus each time, which ended the keyboard's session), and the touch selection handles move with the field when it moves (rotation, resize) (Android host, step 4).
- The desktop builds on crates.io's `winit` 0.30 and `accesskit_winit` 0.34 again: the forks `deltaui_winit` and `deltaui_accesskit_winit` only carried Android patches, and Android no longer uses winit. The published fork versions stay for older deltaui versions (Android host, step 4).
- Android's soft keyboard talks to deltaui's own `InputConnection` (`DeltauiEditor` in `DeltauiActivity`) instead of GameActivity's: the keyboard sees the whole field, its selection and the word being composed, so suggestions and corrections in the middle of a word, select all, cut, copy and paste from the keyboard work; each field starts a fresh session of the right kind without the keyboard closing and opening again; floating keyboards get the caret's position (`CursorAnchorInfo`). Done puts the keyboard away and a tap on the field brings it back, as in Android's own fields. Ctrl shortcuts from a hardware keyboard work (Android host, step 3).
- Android runs on deltaui's own host on `android-activity` instead of winit: the display's `Choreographer` paces the frames (drawn right after a vsync, only when something changed), a mouse or touchpad on the phone hovers, clicks and scrolls, and TalkBack talks to AccessKit's Android adapter directly. Apps keep `android_main(app: deltaui::android::AndroidApp)` and `DeltauiActivity` as they are (Android host, step 2).
- When the soft keyboard comes up (or gets taller), the focused field is scrolled above it, once the content has been laid out in the room that is left. `Harness::set_safe_area` reports a safe area in tests, as a phone does when its keyboard opens (Android host, step 1).
- `deltaui::draw`: deltaui's own painter for `canvas` (decision D-2, FORK-07). `fill` and `stroke` take kurbo shapes and peniko brushes as before and end in `.draw()` (with `transform`, `even_odd`, `brush_transform`); `fill_rect`; `image(image, transform)`; `shadow(rect, radius, blur, color)`; `text(str, at, size, color)` and `draw::text_size`; `with_clip`, `with_opacity` and `with_transform` nest. No `imaging` type appears in it, so the drawing crate can change below without breaking a canvas.

### Changed
- `canvas` hands its closure a `&mut deltaui::draw::Painter` instead of `imaging::Painter`. Closures that call `fill_rect`, `fill(..).draw()` and `stroke(..).draw()` compile unchanged; a closure that names the type uses `deltaui::draw::Painter`, `draw_image` is `image`, and `push_clip`/`pop_clip` become `with_clip`. The `imaging` crate is in `low_level` now (`low_level::imaging`, `low_level::paint_sink` for the sink under a painter); `deltaui::imaging` still works but is no longer documented.

## 0.3.0 - 2026-11-18

Phase 5 of the audit roadmap (complete for applications) is done: motion, more styles, responsive
layouts, accessibility values and actions, system integration, scoped and high-contrast themes,
key/value editing, the router's `back_or`, one control height, an app template and a debug
overlay. Breaking: `Theme` has new fields (`control_height`, `breakpoints`, `motion`; a theme
written without `..Theme::dark()` needs them), controls are 36 px tall, and a capped
`fill_width` follows its parent's alignment.

### Added
- Motion. `Style::transition(Transition)` moves colors, opacity, transform, corner radius and shadow from one look to the next: hover, press and focus states, and style closures that read signals. Styles with states and no transition of their own use the theme's new `motion` tokens (`Motion { state, movement, presence }`: 120, 200 and 160 ms, ease-out). `Style::enter(..)`, `exit(..)` and `fade()` give the look a node comes in from and goes out to; a removed node stays painted where it was until it gets there (`show`, `for_each`, layers). `motion_tween` animates values a style can't, over a theme token. The built-in widgets move: hover and press colors, the switch's knob, checkbox and radio marks, tabs, collapsible bodies, dialogs, menus, popovers and toasts. `reduced_motion()` (the browser's `prefers-reduced-motion`, `DELTAUI_REDUCED_MOTION`, `set_reduced_motion`) makes everything snap. The gallery has a Motion page (MIS-09, VIS-03, VIS-11).

- Styles: `linear_gradient(degrees, colors)` and `background_gradient(Gradient)`, `border_each(top, right, bottom, left, color)`, `margin`, `margin_xy`, `margin_each`, `min_height`, `max_height`, `aspect_ratio`, and `absolute(Inset)`, which places a widget at distances from its parent's edges, out of the flow of its siblings. `Inset` and `Transition` are in the prelude. The gallery's Layout page has a Shape tab (MIS-08).
- Responsive layouts by the room a view has: `responsive(|class| view)` builds for the `SizeClass` (`Compact`, `Regular`, `Wide`) of its own laid-out width and again when it crosses a breakpoint, in the same frame; `ViewExt::on_width(|w| ..)` reports any view's width after layout. The breakpoints are theme tokens (`Theme::breakpoints`, 760 and 1200 px), and `is_compact()` and the new `size_class()` read them. The gallery measures its page width this way instead of computing it from the window (CON-01).
- Screen readers: sliders, range sliders, number inputs and progress bars expose their number, range and step, and sliders and number inputs take Increment, Decrement and a numeric set-value. Text fields expose their caret and selection (one text run per line) and take SetTextSelection, so a screen reader can follow and move the caret. Toasts and the error under a field are live regions (announced when they appear); `text(..).live()` makes any text one. `low_level::accessibility_node(id)` returns what a screen reader gets for a node. The gallery has an Accessibility page that shows it live under each widget (MIS-10).
- System integration on the desktop and the web (MIS-07). Notifications on the Linux desktop (the freedesktop notification service over D-Bus, on a thread of its own) and in browsers (the Notification API); in the test harness they stay inside the app (`Harness::notifications()`). The Linux settings portal is followed while the app runs: dark mode, the accent color (`accent_color()`, `follow_system_accent()`, `Theme::with_accent`), high contrast (`prefers_high_contrast()`, also `prefers-contrast` on the web), reduced motion and GNOME's text scaling factor. Images on the clipboard: `clipboard::write_image` and `read_image` with `ClipboardImage` (RGBA, `from_png` / `to_png`), through data-control on Wayland, arboard on X11, Windows and macOS, and `ClipboardItem` in browsers. The gallery follows the desktop's accent and has copy and paste image buttons on the Overlays page.
- A theme for part of the app: `themed(|outer| theme, view)` (in the prelude). Inside, `theme()` is the scoped theme for styles, widgets, custom drawing and the menus and dialogs opened from there; it follows the theme around it. `Theme::high_contrast_dark()` and `Theme::high_contrast_light()` (text 7:1 on every surface, borders and tracks 3:1, 2 px borders), which `follow_system_theme()` picks when the system asks for more contrast; `Theme::with_accent`. The gallery's Theme page shows the built-in themes side by side (MIS-11). Right-to-left layout stays out of scope for 0.x (decision D-6).
- `key_value_editor(rows)`: editable key/value rows bound to a `Signal<Vec<(String, String)>>`, with a field or a choice of keys (`.keys(..)`), column titles, add and remove; editing keeps the fields and the focus. `i18n::format_money`, `parse_money`, `parse_number` and `currency_digits`: amounts in minor units written and read as the current language does. `wrap(for_each(..))` is documented (and tested) as the keyed wrapping list. The gallery's Forms page shows both (MIS-14).
- `router::back_or(fallback)` and `Router::back_or`: back when that stays in the app, else replace the current entry with `fallback` (a detail page opened from a link or bookmark). On the web each history entry now carries its depth in the app, so `can_go_back()` is true only when going back stays in the app, also after a reload. BuddyBox runs on the router now (CON-03).
- `Theme::control_height` (36 px at the default spacing; `control_height()` reads it): text fields, dropdowns, number, date and time fields, comboboxes and buttons are at least that tall, so they line up in a row. `form_grid()` lays out label and control rows with that height, labels centred on the control's first line and above it in a compact window; the gallery's Inputs page uses it (VIS-04).
- An app template (`templates/app`, for `cargo generate`): one view tree for the desktop, the web (Trunk) and Android (Gradle project, `android/build.sh` with release signing and app bundles), with the recommended profiles; the manifest uses `DeltauiActivity` directly, so no Java of the app's own. `scripts/check-template.sh` builds a project from it (MIS-16).
- A debug overlay (feature `debug-overlay`; F12, `DELTAUI_DEBUG_OVERLAY=1`, `?debug-overlay` on the web, `debug::set_overlay`): node boxes, flashes where drawings are rebuilt, the node under the pointer with its style layers and ancestors, and per-frame counts of layouts, rebuilt drawings, effect and memo runs. `deltaui_reactive::stats()` gives the run counters it reads (MIS-15).

### Fixed
- `fill_width().max_width(..)` (and `fill_height().max_height(..)`) across a column (row) sat at the start once the cap applied, also in a centred column; it is now placed by the parent's alignment, so the documented "full width up to N px" column is centred where its parent centres.
- A password field gave screen readers its text; it now gives the bullets shown.
- A text area was announced as a single-line field; it is a multi-line one now.
- A number input's name (from `labelled` or `accessible_name`) reaches its field.
- Absolutely placed nodes are placed in their parent, not in the window: Taffy follows CSS (the nearest positioned ancestor), so every node is now positioned.
- Linear gradients at 0° and 180° ran the wrong way (the first color was at the end the angle points to).

### Changed
- Buttons and single-line fields are 36 px tall by default (were 34–35 px), from the new `Theme::control_height`; ghost buttons and the small buttons inside widgets keep their size. A theme written as a struct literal without `..Theme::dark()` needs the field.
- The test harness starts with reduced motion on, so every frame shows where a change ends up; `Harness::set_motion(true)` turns motion on. `Harness::property` reads the look as it is drawn now, `Harness::opacity` the opacity.
- `Theme` has a new field, `motion`: a theme written as a struct literal without `..Theme::dark()` needs it.

## 0.2.1 - 2026-11-17

Phase 5 of the audit roadmap (complete for applications) has begun: window control. Also shared
text layouts (PERF-10), a CPU/GPU shadow test and a script that publishes the crates.

### Added
- Window control: `WindowOptions::fullscreen`, `decorations`, `icon` (`WindowIcon::from_png` or `from_rgba`), `level` (`WindowLevel::AlwaysOnTop`, `AlwaysOnBottom`) and `modal` (the declaring window takes no input while it is open; an owned window on Windows, a child window on macOS, a dialog on X11). `WindowHandle` gained `set_fullscreen`/`is_fullscreen`, `set_decorations`, `set_level`, `set_icon`, `start_drag`, `start_resize(ResizeEdge)` and `monitor()`. `window_drag_area(view)` is the title bar of a window without decorations: a press moves the window, a double press maximizes it. `monitors()` lists the screens. `App::decorations`, `App::fullscreen`, `App::icon` set them for the main window, and `App::quit_on(QuitOn::LastWindowClosed)` keeps the app running until the last window is closed. The gallery's Windows page shows all of it (MIS-06).

### Fixed
- A `window(..)` in a row or column no longer adds the row's gap: its placeholder is out of the layout.
- The documentation builds with `RUSTDOCFLAGS=-D warnings` again: `layout_of` linked to a private method.

### Changed
- Text that is not wrapped and starts at the left (button labels, column headers, list labels) shares its shaped layout with every other text that shows the same string in the same style: a page of "OK" buttons shapes "OK" once. A text node also no longer reserves room for two layouts it mostly doesn't have. A button takes 1.6 KB instead of 4 KB, 10,000 rows of a text and a button mount in 312 ms instead of 362 ms with 3.6 KB per node instead of 4.3 KB (PERF-10).
- Shadows look the same on the GPU and the CPU: both blur for real. A harness test (`tests/shadow_parity.rs`) draws box shadows, text shadows and glows with both renderers. No pixel is more than 3 levels apart, and 15% more blur already makes 15. Exact equality isn't possible while the CPU blends in 8 bits and the GPU in floats, since even a translucent fill is one level off on some pixels (VIS-01).
- `scripts/publish.py` publishes the fork crates and deltaui's in dependency order, the ones whose version isn't on crates.io yet. It refuses while a fork isn't on its publish branch, has uncommitted changes, or deltaui still asks for an older version (FORK-08).

## 0.2.0 - 2026-11-17

Phase 3 of the audit roadmap: text input that feels native, and most of phase 4 (scale and
stack): faster, smaller frames and trees, Vello 0.4 and wgpu 30, AccessKit 0.25, one rasterizer
for SVGs. Breaking: the `accesskit` re-export is AccessKit 0.25 (`Tree` is now `TreeInfo`).

### Added
- The input method knows where the caret is: a Chinese, Japanese or Korean input method opens its candidates under the caret or the word being composed, on the desktop (`set_ime_cursor_area`) and on the web (the hidden field moves to the caret). It is on only while a text field has the focus, so keys on a button or in a list aren't composed, and a password field tells it not to compose or suggest. On the web, phones show their keyboard for text fields only (`inputmode`) (MIS-02).
- Undo and redo in text fields: Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y (Cmd on macOS). Typing is one step per word, a run of Backspaces or Deletes one step, a word from the input method one step; a caret move or a pause of a second starts a new one. A value set from code starts the history over; password fields keep none (MIS-01).

- Fields tell the on-screen keyboard what they take: `text_input(..).kind(InputKind::Email)` (also `Number`, `Decimal`, `Url`, `Phone`, `Search`), and every text field has `.capitalize(Capitalize::..)`, `.autocorrect(bool)` and `.autofill(Autofill::..)`. `number_input` and `time_input` open the numeric keypad, `search_field` a keyboard with a search key, text areas capitalize sentences, e-mail addresses, links, numbers and passwords get no corrections. `Steppable` gained `input_kind()` (a default method). On Android this sets the keyboard's input type; on the web the field's `inputmode`, `autocapitalize`, `autocorrect`, `enterkeyhint` and `autocomplete` (MIS-03).
- On the web the hidden browser field mirrors the focused text field: its text and selection. Phones' keyboards predict and correct words from it, and what the browser changes in it becomes an edit of the field, so Backspace on Android's keyboard in Chrome, autocorrect, swiped words and suggestions work. Fields with an `autofill` hint and passwords lie under the app's fields as `<input>`s in a `<form>`, so the browser's password manager can fill a login form. `low_level::mirror_input` applies a platform field's change to a text field (MIS-03).
- Text fields have a context menu: a right-click, the Menu key or Shift+F10 opens undo, redo, cut, copy, paste and select all (what doesn't apply is disabled; read-only fields offer copy and select all). A right-click outside the selection moves the caret there first; the selection stays visible while the menu is open. Text areas move by a page with PageUp and PageDown and by paragraph with Ctrl+Up and Ctrl+Down. On Linux selected text becomes the primary selection and the middle button pastes it. On macOS Option moves and deletes by word, Cmd+Left/Right go to the line's edges, Cmd+Up/Down to the text's, Cmd+Backspace deletes to the line's start (MIS-05).
- `markdown` draws tables (GitHub's pipe tables): a grid with lines between the cells, the head row in bold, columns as wide as their content and aligned as the delimiter row says (`:--`, `:-:`, `--:`); a table wider than the space scrolls sideways.

### Fixed
- A registered font is the fallback for every script it has characters for (read from its character map), not only for 13 fixed ones: on the web, where there are no system fonts, Georgian, Armenian, Bengali, Tamil, Ethiopic and the rest were drawn as empty boxes even when the app brought a font for them (MIS-13).
- A menu opened from the keyboard focuses its first entry that can be chosen, not a disabled one.
- Menu separators are thin lines again (the space around them was drawn in their color).

### Changed
- Text is crisper: labels, fields, placeholders and chart labels are drawn with vertical hinting at the size they appear at (the display's scale included) and with baselines on whole device pixels. Horizontal strokes (the bar of an H, the tops of lowercase letters) cover one row of pixels instead of two half-covered ones; at 1.5× the half-covered pixels along edges drop by about 13 %. A frame of only text takes about 7 % longer on the CPU renderer. `Harness::render_scaled(scale)` renders a window as a display with that scale shows it (VIS-02).
- A frame's cost follows what is visible, not the size of the window's tree: paint and hit testing skip a subtree that is out of view together with what overflows from it (Taffy's overflow box; subtrees with shadows or transforms are still walked), layout looks up the scroll areas that keep their end in view from a short list instead of walking the window, and layouts are rounded to pixels when they are read instead of for the whole tree after every layout pass. With 10,000 rows in a scroll area, a frame with nothing changed took 4.6 ms and allocated 2.6 MB, one changed text 10.9 ms; now 0.1 ms with 1.6 KB, and 0.14 ms. The pixels are the same. `Tree::frame_into(win, scale, &mut scene)` paints into a scene the host keeps (the desktop and web hosts do), at the display's scale, instead of a new scene that is then copied once more to scale it; `testing::rasterize` draws a scene into an image (PERF-02).
- `for_each` matches rows by key with one map and puts the rows in their new order in one step (`Tree::splice_children`), instead of searching the remaining rows for every item and moving nodes one at a time. With 5,000 items, moving the last to the front took 23.4 ms and reversing 12.6 ms; now 1.6 ms each, most of it the layout of the list (PERF-06).
- Effects and memos run again without allocating: marking reuses one work list, a node's source set is emptied in place and refilled by the next run, the queue of effects keeps its room. One write that re-ran 100,000 effects made 300,000 allocations; now 18. A reactive node is 152 bytes instead of 296 (what only memos and effects need is boxed, the set of children is created with the first child, contexts are a short list): 280 bytes per signal instead of 469 (PERF-09).
- A node takes less memory: the tree's node is 296 bytes instead of 1,832, and the slot Taffy keeps for every node's context 16 instead of 712. Nodes share their structure style and their merged style with other nodes that have the same (a list's rows, a page's buttons), a widget styled once keeps that style once instead of twice, and handlers and the cached drawing are only allocated when a node has them. An empty container takes 3.5 KB instead of 6.6 KB, a button 4.1 KB instead of 10.6 KB, a row of 10,000 rows with a text and a button 4.3 KB per node instead of 8.7 KB; switching the theme with 2,000 rows takes 2.4 ms instead of 5.3 ms. Most of what is left per node is Taffy's own data, about 1.2 KB (PERF-03).
- A running screen reader gets what changed in the accessibility tree after a frame, not the whole tree: with 2,000 rows (6,005 nodes) a changed text sends one node, a frame without changes none. The bounds are computed on the way down the tree instead of from every node up to the root. The tree is still built in full to find the changes (1.6 ms for 6,000 nodes); building only changed subtrees is left for later. `Harness::accessibility_changes()` returns the update a running screen reader gets (PERF-08).
- Drawing uses deltaui's Vello fork rebased on Vello sparse strips 0.4 (`deltaui_vello_common`, `deltaui_vello_cpu`, `deltaui_vello_gpu`, `deltaui_glifo`) and wgpu 30, and the GPU and the CPU renderer are now the same Vello: the adapter from `imaging` scenes to Vello is part of deltaui (`render/`), replacing `imaging_vello_hybrid` (our fork), `imaging_vello_cpu` and `imaging_wgpu`. The GPU renderer blurs: box shadows and text shadows are no longer approximated while it draws. Glyphs are cached in Vello's atlas on both renderers. Of 498 test frames 361 are unchanged and 131 differ by at most 2 of 255 in some pixels (anti-aliasing); zoomed text in the node editor differs by up to 43 at glyph edges (it looks the same), and five frames show a file name made from the time of the test run. The gallery's pages drawn on the GPU match the CPU's (`crates/gallery/tests/gpu_renderer.rs`). On a phone the Benchmark page holds 60 fps as before, with about 4 % more CPU time per frame (13.3 ms instead of 12.8 ms). `Harness::render_gpu()` and `testing::rasterize_gpu` draw with the GPU renderer offscreen (FORK-02, FORK-03, VIS-01).
- AccessKit 0.25 (`accesskit_winit` 0.34, `accesskit_android` 0.9, `accesskit_unix` 0.24): the `accesskit` re-export is the new version (`Tree` is now `TreeInfo`). The Android adapter is upstream's again; its fix for an app that aborted when a screen reader disconnected is upstream. `accesskit_winit` stays a fork only to build on deltaui's winit (FORK-05).
- SVGs that can't be drawn as plain paths (filters, masks, patterns, embedded images, blend modes) are drawn into an image by Vello's CPU renderer instead of resvg and tiny-skia, so the build has one rasterizer: the wasm of the gallery is 7.25 MB instead of 7.74 MB. Filters are drawn when they are a chain of `feGaussianBlur`, `feDropShadow`, `feOffset` and `feFlood` (other primitives are left out); masks, nested masks, nested clip paths, patterns, PNG/JPEG/WebP/GIF and SVG images, and the blend modes match resvg in tests. `svg_icon` now also gives black the text color in such SVGs. A group with several filters (`GroupRef::with_filters`) no longer panics in the renderer: each filter is a layer of its own (PERF-05).
- A text area's cost follows what is visible, not the length of the text: the text is kept as paragraphs, each laid out on its own, so a key re-shapes the paragraph it changed, and only the lines in view are drawn. With 5,000 lines a typed key took 664 ms and a caret blink 144 ms; now 0.3 ms and 0.08 ms, the same as with 200 lines (PERF-01).

## 0.1.0 - 2026-11-16

Phases 1 and 2 of the audit roadmap: one breaking release that makes the API predictable. The
[migration guide](docs/migration-0.1.md) lists what to change, `scripts/migrate-0.1.py` makes the
mechanical changes, and the book in `docs/book` describes the API as it is now.

### Breaking
- Modifiers keep the type of the library's widgets: `.style(..)`, `.flex(..)`, `.flex_equal(..)`, `.keep_focus()`, `.disabled(..)`, `.align_self(..)`, `.accessible_name(..)`, `.tooltip(..)`, `.tooltip_view(..)` and `.context_menu(..)` are methods of every builder view (and of `Element` and `AnyView`) that return the view itself, so the widget's own methods work after them: `slider(v, 0.0..=1.0).style(..).step(0.1)` used to fail to compile. On other views they return `Modified<V>` (`Styled<V>` is a deprecated alias); `Flexed`, `Disabled`, `KeepFocus`, `Aligned`, `AccessibleName`, `Tooltip` and `ContextMenu` are no longer returned. `View::base_style` and `View::build_unstyled` are gone (API-03).
- One callback convention: every callback the library takes is `impl FnMut(..) + 'static` (some were `Fn`), and every input has `on_change(value)`, called with the new value when the user changes it (after the bound value is set; changes made from code don't call it). Text fields' `on_change` gets the `String` (it was `Fn(&str)`); the checkbox's `on_toggle` is now `on_change` (the old name is deprecated). `text_input`, `text_area` and `password_input` have the same options from one place: `placeholder`, `on_submit`, `on_cancel`, `on_change`, `mono`, `family`, `font_size`, `read_only`, `autofocus`; the text area submits with Ctrl+Enter (Cmd+Enter), and the password field gained everything but `placeholder` and `on_submit` (API-04).
- Every widget constructor returns a builder view of its own type, so options can be added later without breaking: `container`, `center`, `place`, `zstack`, `cursor_area`, `switcher`, `empty`, `spacer`, `divider`, `vertical_divider`, `badge`, `progress`, `spinner`, `segmented_progress`, `skeleton_text`, `timeline`, `status_bar`, `multi_select`, `time_input`, `selectable_text`, `canvas`, `breadcrumbs`, `pagination`, `load_more`, `stepper`, `image_viewer`, `lightbox`, `menu_button`, `modal`, `popover`, `link`, `virtual_list`, `reorderable_list`, `window` and `suspense` returned an `Element` (API-02). Code that needs the node calls `.build()`.
- Variants of one widget are options of it: `icon(i).size(24.0)` and `icon(move || ..)` replace `icon_sized` and `icon_dynamic` (`icon` returns an `IconView`); `svg(move || ..)` replaces `svg_dynamic`; `tag_input(tags).suggestions(f)` replaces `tag_input_with` (`tag_input` returns a `TagInputView`, with `on_change`); `dropdown(value, f)` takes a closure as well as an array or `Vec`, replacing `dropdown_dynamic`; `select(i, labels)` is `dropdown(i, DropdownOption::indexed(labels))`. The old functions are deprecated and say what replaces them. `dropdown` takes an array or a `Vec` (an iterator needs `.collect()`) (API-02).
- Text arguments are `impl IntoText` (a string, a `t(..)` translation or a closure that follows signals): the titles, details and button labels of `confirm`, `alert` and `prompt`, `avatar`'s name, `link`'s label (also `link_to` and `Router::link`), and `markdown`'s source, which renders again when it changes (a streaming answer). Any `&str` and `&String` are text now (copied), not only `&'static str`. `rich_text` returns a `RichTextView` with `.selectable(group)`; `selectable_rich_text` and `selectable_markdown` are deprecated (API-02).
- Values a widget only reads take `impl IntoReactive<T>` (new in `deltaui_reactive` and the prelude): a plain value, a `Signal`, a `Memo` or a closure. `.disabled(true)` and `.disabled(busy)` work besides `.disabled(move || ..)`; the same for `progress`, `circular_progress`, `segmented_progress` (both counts), `pagination`'s page count, `load_more`, `pull_to_refresh`, `switcher`, `virtual_list`'s length, `badged`'s count and dot, chips' `selected`, menu items' `disabled`, the checkbox's `indeterminate` and the terminal's `blink_while` (API-02).
- The node tree, input dispatch and text shaping moved from the crate root to `deltaui::low_level` (`with_tree`, `Tree`, `Custom`, `Handlers`, `Spec`, `pointer`, `key`, `wheel`, `commit_text`, `preedit`, `Fonts`, `shape`, `TextStyle`, …), documented as less stable. The root keeps what apps use: `Cursor`, `focus`, `focus_when_mounted`, `Overflow` and the font registration functions (API-07).
- `.clip()` on every view cuts off what it draws outside its box; on a label it replaces `TextView::clip` (API-07).
- `NodeRef` and `.node_ref(&r)` tell where a view is: `r.rect()` in window coordinates as of the last layout; `rect_of(id)` does the same for a `NodeId` and is `None` for a removed node (API-07).
- A `NodeId` whose node was removed no longer addresses the node that reuses its slot: the tree's setters panic instead (API-07).
- The style's state variants are `when_hovered`, `when_focused`, `when_pressed` and `when_disabled`; the old names are deprecated, so `Style::disabled` (a look) and `ViewExt::disabled` (disabling a view) no longer share a name. `ui!` style blocks keep `hovered { .. }` (API-09).
- `deltaui::Error` is an enum (`Unsupported`, `PermissionDenied`, `Network`, `Platform`, non-exhaustive) instead of a string wrapper. `App::run` returns it, `notify` returns `Result<(), Error>` instead of `bool`, and `net::send` and `net::Stream::next` fail with `Error::Network` instead of a `String`. `CameraError` converts into it (API-10).
- Fonts are `impl Into<FontData>`: `include_bytes!(..)` as before, or a `Vec<u8>`, `Arc<[u8]>` or `peniko::Blob` loaded at run time, without leaking (`App::font`, `default_font`, `monospace_font`, `register_font`, `mark_default`, `mark_monospace`, `register_font_lazy`, the harness). `registered_fonts()` returns `FontData` (API-12, MIS-04).
- Family names are `impl AsRef<str>` in `TextView::family`, `Span::family` and the text fields' `family`; `family_name(name)` turns a name read at run time into the `&'static str` that `Theme::font_family` and `TextStyle` hold, once per distinct name (API-12, MIS-04).
- `TextView::align(TextAlign::Start | Center | End | Justify)` places the lines of a label in its box, and `TextView::max_lines(n)` wraps onto at most `n` lines with "…" at the end of the last one (MIS-04).
- `wrap` starts the items of a line at its top instead of centering them, so cards of different heights line up; `.center_items()` gives the old look (VIS-05).
- `button(..).action(action, input)` dispatches an action and stays disabled with a spinner while it runs; `confirm(..).then(f)` runs `f` if confirmed, without an `async` block; `Action::on_result(f)` runs code after every dispatch (CON-04).
- The README shows how to share app state without a `.clone()` per closure: `provide_context` / `expect_context` (also in handlers) and `StoredValue` (CON-02).
- Every doc example compiles (212 of them; before, 202 were `ignore`d and could drift); a test keeps it so, and CI builds the API docs with warnings denied. Leftover links to Masonry items in the docs are gone (API-08).
- A book (`docs/book`, mdBook) explains the concepts, the widgets, the platforms and testing, with a chapter on migrating to 0.1. Its examples use `ui!` with the builder form beside them, and they are compiled as doc tests like the API examples (API-13).
- `scripts/migrate-0.1.py` rewrites an app for 0.1: style states, the variant functions (`icon_sized`, `select`, `selectable_markdown`, …) and their imports, `on_toggle`, `Styled`, `.collect()` for dropdown options from an iterator, and the paths that moved to `deltaui::low_level`; it points at what it can't decide. Five apps were ported with it as the acceptance test of 0.1: they build, their tests pass as before, and `.into_any()` went from 403 to 57 in them.
- `TextAlign`, `NodeRef` and `ViewSeq` are in the prelude (`ViewSeq` for components that take a list of children: `fn section(title: &str, rows: impl ViewSeq + 'static)`).
- The web build has no unused-import warning with the default features.
- `Location` is exported, so a `Route` can be implemented outside the crate.
- `scripts/screenshots.sh` pins the English locale (on a German system it captured the wrong pages) and stops with the error when a script step finds no label (API-08).
- `docs/conventions.md` writes the API conventions down; `tests/conventions.rs` checks that constructors return builder views (also with a multi-line signature, and in `window.rs` and `control.rs`), inputs take bindings and callbacks are `FnMut` (API-02).

### Added
- `Binding<T>` (in `deltaui_reactive` and the prelude): every input takes `impl Into<Binding<T>>` instead of `Signal<T>`, so it can show and edit a part of a larger value (`signal.lens(get, set)`) or a converted one (`Binding::new(get, set)`) without a second signal and a copy-back effect. Signals are accepted as before. Covers `text_input`, `text_area`, `password_input`, `search_field`, `combobox`, `checkbox`, `checkbox_group`, `switch`, `slider`, `range_slider`, `radio_group`, `segmented`, `multi_select`, `dropdown`, `dropdown_dynamic`, `select`, `number_input`, `time_input`, `calendar`, `date_picker`, `color_picker`, `tag_input`, `tag_input_with`, `pagination`, `stepper`, the terminal's `input`, the toolbar's `toggle` and the menu's `check` and `radio` (API-05).
- `Either<A, B>`: one of two views without boxing, for branches that return different widgets. `Children::push(view)` takes a view of any type, and `Children` implements `FromIterator` and `Extend` for any view, so lists of different widgets need no `.into_any()` (API-01).
- `window()` on the web and Android: a floating panel with the title and a close button, sized like the window would be (as far as the screen has room; the content scrolls), closed by the close button, Escape, Back or `close_window()` inside it. Before, nothing showed there (INC-02).
- `deltaui_reactive::advance_clock(duration)`: moves this thread's clock ahead; timers and animations that are due wake up. The test harness lets time pass this way: `Harness::animate` and `pump_until` no longer sleep for the app's timers, and a second click no longer waits out the double-click time (INC-18). The gallery's all-pages theme test went from 35 s to 3 s.

### Changed
- deltaui translates winit's keyboard, mouse, touch, wheel and pinch events itself; the `deltaui_ui_events_winit` fork is no longer a dependency (FORK-04). The key and code tables come from `ui-events-winit` 0.3.0.
- `deltaui_reactive::Instant` is its own type (it was an alias of `std::time::Instant` / `web_time::Instant`) with the same methods and operators; it follows this thread's clock.

### Fixed
- Event handlers (click, key, focus, hover, pointer, wheel, text, submit, shortcuts, file drops, …) run inside the component they were attached in: `use_window()`, `use_context` and `on_cleanup` work in them as in the component body. Before, `use_window()` in an `on_click` panicked (INC-04). A task a handler starts with `spawn_local` still runs to its end when the component goes away (a dialog's "Save" that closes the dialog), and sees the component's contexts while it lives; `deltaui_reactive::run_handler` is what the UI wraps handlers in.
- Nodes that are built but never mounted (a view built and dropped, an update that arrives after its place is gone) are freed when the component they were built in goes. Before, they stayed until the app ended (INC-07).
- Two fingers at once each keep their own press: two sliders can be dragged together, and a second finger no longer takes the first one's button (it was clicked on neither release). Press, pointer capture and the scroll bar drag are tracked per pointer (INC-15).
- A GPU renderer that can't start (a shader the driver can't compile, as with Wine's D3D compiler) no longer panics at startup: the app draws on the CPU instead. So does a GPU setup that panics inside wgpu (Wine 10's D3D12 reports a shader model wgpu's DX12 backend doesn't know). A GPU renderer whose frames keep failing is replaced by the CPU one after three frames. After the surface is set up again (outdated or lost), the frame is drawn at once instead of at the next event. `App::run` returns an error instead of panicking when the main window can't be opened (INC-08).

## 0.0.39 - 2026-11-16

Phase 0 of the audit roadmap (`docs/audit/10-ROADMAP.md`).

### Added
- `App::renderer(Renderer::Auto | Gpu | Cpu)` (a "software rendering" setting) and `App::vsync(bool)`. `DELTAUI_RENDERER` and `DELTAUI_NOVSYNC` still override them; on the web the URL parameter does.
- `background::try_run`: a `TaskFailed` error instead of a panic when the task panics or the runtime is gone. `background::run` re-raises the task's own panic.
- Theme `scrollbar` tokens: thumb and held-thumb color, width, margin, minimum thumb length, grab zone, wheel line and page steps (unset tokens keep the previous look). Scroll areas and text areas share one scroll bar.
- `Tooltip::only_when(..)`.
- `DELTAUI_FRAME_STATS` names the renderer and adapter and reports the scene-build and render time per frame and the gap between frames.
- `ViewSeq` for every `View`: `column(for_each(..))` works without a one-element tuple, and a type that is no list of children gets an error that says so.

### Changed
- **Android: tapping a button while typing clicks it and keeps the keyboard open.** A touch on any control that isn't a text field leaves the focus in the field (as Android's own views do); the word being composed is committed first, so the button's handler sees it. A tap on nothing focusable still ends the editing; mouse clicks move the focus as before.
- **`svg(..)` shrinks to the width on offer** (aspect ratio kept), like `image(..)`. `.width(..)`/`.height(..)` still win; `svg_icon` is unchanged.
- Only the windows that changed are redrawn.
- A hover, press or focus change rebuilds a node's scene only when its look depends on that state (half the scene builds when moving between buttons in cards).
- The symbol fonts (`register_symbol_fonts`) are the last font fallback on the desktop and Android too, not only on the web.
- After a touch, focus shows no ring (and opens no tooltip) until a key is used; text fields keep theirs.
- A fragment's items use the theme's stack gap instead of 8 px.
- Using a disposed signal panics with the place it was created (debug builds) and points to `try_with`/`try_update`.
- A keyed `for_each` with duplicate keys warns once (naming the call) and shows exactly the items.

### Fixed
- Android: the event loop no longer spins at 100% CPU when idle (about 1% now); insets are read over JNI only when the activity reports a change.
- The window's maximized signal follows the window manager.
- The accessibility SetValue action replaces a text field's text instead of inserting at the caret; when the app rewrites the bound value, the caret keeps its place instead of jumping to the end.
- `ui!`: `keep_focus`, `accessible_name` and `flex_equal` before a widget method compile.
- The ellipsis of truncated text cuts at grapheme clusters (emoji with skin tones, ZWJ sequences, combining accents).
- Web: the canvas redraws when its container changes size without the window doing so; wheel steps come from the theme.
- The sidebar's empty tooltip pill after opening a drawer; the toolbar separator is a 1 px line again.
- No warnings on any target (default and all features, wasm, Windows, Android); dead code and Masonry-era leftovers removed.

## 0.0.38 - 2026-11-14

### Added
- `text(..)` modifiers that chain: `.muted()`, `.caption()`, `.heading()`, `.title()` and the theme tones `.danger()`, `.success()`, `.warning()` (they also work after `.style(..)`).
- `register_symbol_fonts()`: the symbols Roboto lacks (arrows `← → ↑ ↓`, triangles `▲ ▼ ◀ ▶ ▸ ▾`, `✓ ✗ ✕`, `● ○ ■ □ ★ ♥`, `⌘ ⇧ ⌥ ⏎`) as two Noto subsets, 5 KB in all. The web build registers them itself (the browser has no system fonts, which is why these were boxes there); desktop and Android use the system's fonts.
- **Camera on the desktop** (feature `camera`): **Linux**: video4linux2 through the `v4l` crate (plain ioctls) and `zune-jpeg`, YUYV or MJPEG. **Windows** (Media Foundation, `windows` crate) and **macOS** (AVFoundation, `objc2`) as well; other systems return `CameraError::Unsupported`. None of the three desktop backends was tried with a camera: the picture conversions are tested, the platform calls compile for `x86_64-pc-windows-gnu` and `aarch64-apple-darwin`. A bundled macOS app needs `NSCameraUsageDescription` in its Info.plist.

## 0.0.37 - 2026-11-14

### Added
- **`markdown(..)` returns a `Markdown` builder** (it is still a view; `selectable_markdown` is `markdown(..).selectable(&group)`): `.code_block(|lang, code| view)` draws every code block yourself (a copy button, a picture for SVG); `lang` is the first word of the fence. An unclosed fence at the end of the text (a streaming answer) is a code block. Breaking: `markdown(..)` no longer returns an `Element`; call `.build()` where one is needed.
- **Feature `highlight`**: syntax highlighting through `arborium` (tree-sitter grammars that build for the web and Android) for 20 languages; `markdown` code blocks use it, and `highlight::spans(lang, code)` gives colored spans from the theme. The grammars add a few MB.
- `table(..).page_size(50)` pages a table (footer with "1–50 of 230" and previous/next; sorting covers all rows, then a page is cut out); `.page(signal)` reads or sets the page. Sorting and resizing columns by the header were there already.
- `scroll(..).stick_to_bottom()` (the same as `follow_end()`), `validate::number`, `integer`, `range` and `date`.
- **Feature `icons`**: about 200 [Lucide](https://lucide.dev) icons as SVG strings, `deltaui::icons::TRASH_2` (named after the Lucide icon), for `Icon::svg(icons::TRASH_2)`; `icons::ALL` lists them. Apps no longer need to paste path data. Generated by `tools/gen_icons.py` (edit `NAMES` to change the set); the ISC license text is `crates/deltaui/LICENSE-LUCIDE`. The gallery has an "Icon set" page with search.

## 0.0.36 - 2026-11-14

Consumer survey phase 5 (reactive ergonomics).

### Added
- `i18n::init_with_user_choice(&[("en", EN), ("de", DE)], "app.language")`: registers the catalogs (the first is the fallback), follows the system language (`"auto"`) or the saved choice, and returns the `Signal<String>` for a language picker. Replaces the `i18n.rs` that AIThingy and BuddyBox each had.
- `action(..).toast("Saved")` and `.toast_with(|ok| .., |err| ..)` (trait `ActionToast`, in the prelude): a toast for every finished run, the error as an error toast.
- `Effect` creation records its location (`#[track_caller]`). In debug builds, an effect that writes a signal it also reads logs a hint once, with the location, and points to `memo`.
- `memo` documents the "mirror one signal into another" case (use it instead of `effect` + `set`).
- **Feature `qr`**: `qr::decode_rgba(w, h, pixels)` and `qr::decode_luma(..)` read QR codes from an image (pure Rust, `rqrr`; also on the web).
- **Feature `camera`** (implies `qr` and `permission`): `camera::scan_code().await` asks for the permission, shows a modal with the live picture and Cancel, and resolves with the first QR code (`Ok(None)` when closed). Lower level: `camera::open(Facing, |Frame| ..)` (a `Camera` that stops when dropped), `Frame::to_image/qr_codes`, `camera::request_permission()`, `camera::is_supported()`, `CameraError`. Android uses the NDK Camera2 C API (no Java, no Gradle dependency; the manifest needs `CAMERA`); the web uses `getUserMedia`; the desktop returns `CameraError::Unsupported` for now. Tested on a OnePlus 9 Pro (Android, front camera: live picture, Cancel); the web backend compiles but has not run in a browser, and reading a real code through the camera is not tested (decoding is, on generated codes). The preview is drawn at half size, because a full-size picture 15 times a second was not shown reliably.
- `image(..)` repaints without a new layout when the next picture has the same size.
- Testing feature: `DELTAUI_FILL_REPORT` (which `fill_width` calls are redundant) and `DELTAUI_SHOT_DIR` (the last frame of every harness as PNG).
- `tests/stress.rs`: random roots/selection/expansion changes and double `dynamic` edits in one frame (FGraph's `children_ids()` report; it did not reproduce).

## 0.0.35 - 2026-11-14

Found by reading the five apps that use deltaui (`docs/consumer-survey.md`): code that every app wrote again.

### Added
- **Building blocks** (in the prelude): `button(..).primary()`, `.danger()`, `.ghost()`; `icon_button(icon, label)`; `muted`, `caption`, `heading`, `title`; `section(title, actions, body)`, `status_pill(label, color)`, `loading_row`, `empty_state(icon, title, hint, action)`; `dialog_card(title, body, footer)` for `modal` (width follows the window, the body scrolls, the footer moves next to the title on a phone so the keyboard cannot cover it); `show_some(|| option, |value| view)`.
- **Layout (breaking):** a container (row, column, card, any box with children that is not a control) in a column is now as wide as the column, like a CSS block; before it was as wide as its content, so every app wrote `fill_width()` about 500 times. Text, buttons, icons, images and other leaves keep their content width, and so does everything in a column that aligns its children to the center or the end. `style.shrink_width()` gives the old behavior back for one box; `fill_width()` stays valid. `Style::max_width(px)` and `min_width(px)` (`fill_width().max_width(520.0)` is "as wide as the container, up to 520 px"); `is_compact()` (window narrower than `COMPACT_WIDTH`, 760 px; reactive).
- `ui_channel::<T>()`: a channel from any thread into a UI task (`spawn_local(async { while let Some(v) = rx.recv().await { .. } })`), no polling timer.
- `dirs::{data_dir, config_dir, cache_dir}(app)`: the same on every platform; on Android from the activity, no JNI in the app.
- `open_url` works on Android (an `ACTION_VIEW` intent); `android::open_url(url) -> bool`.
- Feature `net`: `net::{send, stream, Request, Response, Part}` — HTTP on the UI executor with no tokio (native threads, `fetch` on the web), with streaming responses that stop when the stream is dropped.
- Feature `background`: `background::{run, stream}` — one shared tokio runtime for `reqwest` and other reactor-bound code, awaited from UI tasks (the futures need not be `Send` on the web).

### Changed
- **Breaking:** the gallery's own `icon_button` was renamed (it clashed with the new prelude name); apps that define a function with one of the new prelude names and glob-import it next to `deltaui::prelude::*` get an "ambiguous name" error until they delete their copy: `muted`, `caption`, `heading`, `title`, `section`, `status_pill`, `loading_row`, `empty_state`, `dialog_card`, `icon_button`, `show_some`, `is_compact`.

## 0.0.34 - 2026-11-14

### Added
Android helpers moved over from the Cyberpunk launcher, each behind its own Cargo feature (off by default, no new dependencies, so an app only carries what it enables):
- `android-jni`: `android::calls` — typed Java calls from Rust (`activity().call_strings("m", (a, 1))`, `class("pkg.Helper").call_bool(..)`); the JNI descriptor comes from the types and failures are logged. `crates/deltaui/android/check_jni.py` compares the method names Rust calls with the compiled classes.
- `bridge`: `bridge::external_signal(name)` / `bridge::emit(name)` and Java `DeltauiBridge.emit(name)` — events from any thread or Java as a `Signal<u32>` tick.
- `permission`: `permission::{granted, granted_signal, request, open_app_settings}` with `Permission` (runtime permissions); the answer reaches the app as a callback and in the signal (which also follows changes made in the system settings).
- `screen-geometry`: `geometry::{cutouts, corner_radii, top_cutouts, free_segments, corner_inset, lens_center_y, Edges}` for camera cutouts and rounded corners; `set_fake` on the desktop.
- `android::set_cover_last_frame(true)`: the cover shown while the surface is gone is the app's last frame instead of a flat color (no feature; off by default).

### Changed
- README: build profiles for apps (`lto = "fat"`, `codegen-units = 1`, optimized dependencies in dev builds).

## 0.0.33 - 2026-11-14

### Added
- `register_font_lazy(&["Family"], || bytes)`: the font is parsed only when text first asks for that family (named family, rich text span, `set_default_family`, `set_monospace_family`), not at startup.
- `on_first_frame(f)`, `spawn_idle(future)` and the futures `first_frame()` and `idle()`: work that must not compete with the first frame or a scroll. Idle tasks start one at a time, each when no frame is due.
- Android: `android::spawn_jni(|env, activity| ..) -> Signal<Option<T>>` and `android::jni_async(..)` run a JNI call on a thread and deliver the result.

## 0.0.32 - 2026-11-14

### Added
- `view.keep_focus()`: pressing a button leaves the focus on the text field next to it, so the keyboard stays open.
- `on_new_intent`, `on_home_pressed`, `on_user_leave_hint` (Android activity events; `IntentInfo` has action, categories and extras).
- `deltaui::fuzzy` (`fold`, `match_score`, `rank`, `group_letter`, `group_by_letter`: accent-folding, typo-tolerant search) and `grouped_list` with `Listing` and `GroupedListHandle`: letter groups that become one ranked list while searching, with `letters()` and `jump()` for a letter rail.

### Fixed
- Android: removing the focused text field (a page change) now hides the on-screen keyboard.

## 0.0.31 - 2026-11-14

### Changed
- README for every crate; `deltaui` now ships a README and the license files, so crates.io shows them.

## 0.0.30 - 2026-11-14

### Fixed
- Web GPU rendering with no `?gpu=` choice: a browser that has WebGPU but no adapter (common on Linux) took the canvas for WebGPU, so WebGL could not get a context and the page fell back to the CPU. WebGPU and WebGL now each get a fresh canvas, one after the other, and the CPU is used only when both fail.

## 0.0.29 - 2026-11-14

### Fixed
- `confirm` / `alert` dialogs: the detail text did not wrap and ran out of the dialog. It now wraps and fills the dialog width.

## 0.0.28 - 2026-11-13

### Added
- Selectable rendered text: `selectable_rich_text` and `selectable_markdown` take a `SelectionGroup`. Blocks built with the same group are selected together, so a drag runs from one paragraph, list item or code block into the next, and Ctrl+C copies the whole selection (joined by line breaks). Mouse: drag, double click (word), triple click (block), Shift+click, Ctrl+A. Touch: long press or double tap selects a word, with the usual handles and a Copy / Select all toolbar (created on first use). Links in selectable text still click. A finger that drags over selectable text scrolls the area around it (new internal node flag `touch_scroll_through`: a node with a pointer handler normally blocks touch scrolling).

## 0.0.27 - 2026-11-13

### Fixed
- `markdown`: a long list item did not wrap and ran out of its box. The text next to the bullet was `flex(1)`, whose basis is the full text width, and a flex item does not shrink. It now uses `flex_equal(1)` (zero basis) and the item row fills the width.

## 0.0.26 - 2026-11-13

### Fixed
- Android: a link with the app's own scheme (`myapp://auth?code=...`, as used by browser sign-in redirects) reached `on_incoming` as `Incoming::Files` instead of `Incoming::Url`, so the app never saw it. `DeltauiActivity` now reports every `ACTION_VIEW` link as a url, except `content://` and `file://`, which are still files.

## 0.0.25 - 2026-11-07

### Changed (Android startup: first frame about 245 ms -> 145 ms after `android::init`)
- The GPU setup tries Vulkan alone first (instance 15 ms instead of 33-55, adapter search under 1 ms instead of 20-50: the GLES/EGL setup is skipped); if there is no Vulkan adapter that can draw to the window, everything wgpu has is tried as before.
- Android asks wgpu for small blocks of device memory (`MemoryHints::MemoryUsage`, 8-64 MB instead of 128-256 MB). On Adreno the cost of a `vkAllocateMemory` grows with its size (54 ms for one default-sized block), and the first frame spent about 100 ms in such allocations across two threads: the first render dropped from about 78 to about 40 ms. `DELTAUI_MEMORY_HINTS=perf|usage|A-B` (MiB) overrides it on any platform.
- Android creates the vello image atlas at 2048x2048 (16 MB) instead of 4096x4096 (64 MB), in proportionally more layers (same total capacity): the first frame is about 20 ms earlier (164 -> 143 ms, 6 cold starts each; 1024 and 512 gave no more). An image larger than a layer is shrunk (box filter) and drawn with a compensated paint transform instead of panicking inside vello (that was already so for images over 4096). `DELTAUI_ATLAS_SIZE` overrides the size. Needs `deltaui_imaging_vello_hybrid` 0.0.5 (`VelloHybridRenderer::new_with_options`).
- `DeltauiActivity` covers the empty surface of a cold start from `onCreate` until the first frame is presented, so nothing but the app's own background shows in between. The color is the theme's background, kept from the last run (`set_cover_color` still wins); the first start ever has no cover (nothing is known about the app yet). A transparent theme background gives a transparent cover, so a wallpaper-showing app keeps showing its wallpaper.

## 0.0.24 - 2026-11-07

### Changed (Android startup: first frame about 480 ms -> 240 ms on a OnePlus 9)
- The window-independent GPU setup (instance, adapter, device, renderer) starts on a thread in `android::init`, while winit and the activity start up.
- The renderer's pipelines are created with a `wgpu::PipelineCache` that is kept in the app's internal data directory (`<key>.bin`, Vulkan only; a stale or damaged file is ignored). Creating the renderer takes about 15 ms instead of 165 ms after the first run. On other platforms the cache is used when `DELTAUI_CACHE_DIR` is set. Needs `deltaui_imaging_vello_hybrid` 0.0.4 and `deltaui_vello_hybrid` 0.0.9 (`new_with_pipeline_cache`); these also bring the strip cache of 0.0.8.
- Android logs the start phases with the time since `android::init` (`adb logcat -s deltaui | grep startup`).

### Fixed
- The Android build of 0.0.23's source on `main` missed an import (`with_tree` in `window.rs`); the published 0.0.23 was not affected.

## 0.0.23

### Fixed (Android scrolling)

- Flings use the real time of the touch (`PointerEvent::time_ns`: Android's `MotionEvent` time, the
  DOM event's time stamp on the web) instead of the time the event is handled at. Events arrive in
  bursts, which made slow drags fling at full speed. Without a platform time the span counts for at
  least 50 ms. Needs `deltaui_winit` 0.30.16 (`platform::android::last_touch_time`).

### Added
- `ViewExt::flex_equal(factor)`: like `flex`, but from a zero basis (CSS `flex: n 1 0`), so children with the same factor get equal sizes whatever their content.
- `deltaui::focus_when_mounted(id, tries)` (was crate-private) and `autofocus()` on `text_input` and `search_field`.
- `search_field(..).on_close(f)`: Escape (Back on Android) calls `f` when the query is already empty; the first Escape still clears a query.

### Fixed
- A text with `clip()` or `ellipsis()` no longer widens the scroll extent of the page around it by its uncut width (a long notification title made a vertical page scroll sideways).

## 0.0.22 - 2026-11-05

### Fixed
- Android: characters typed quickly on the soft keyboard were skipped. Committing text first cleared the composition, which handed the keyboard the field's old text and overwrote what it had typed meanwhile; the field now ends its composition itself when it takes the text.

## 0.0.21 - 2026-11-05

### Fixed
- A transparent window (`App::transparent`) is cleared before every frame on the GPU renderer; before, anything drawn with alpha stacked on the previous frame and the screen got darker with each redraw.

## 0.0.20 - 2026-11-05

### Added
- `Theme::cybercore_with(accent)`: the Cybercore theme with another neon accent; hover and pressed shades derive from it.

### Fixed
- Android: `DeltauiActivity` covers the surface with an opaque view while Android has destroyed it (app in the background) until the first frame after returning is presented, so a launcher no longer flashes the wallpaper. `android::set_cover_color` sets the cover color (default black).

## 0.0.19 - 2026-11-05

### Fixed
- `image(..).tint(..)` and `tint_with` draw correctly on the GPU renderer: the pixels are tinted once (cached per image and color) instead of with a `SrcIn` blend at paint time, which Vello Hybrid did not apply (a solid box).
- Android: with `deltaui_winit` 0.30.15 `Destroy` ends the event loop, so `GameActivity.onDestroy` no longer blocks the main thread and the next start does not hang on the splash screen; a new activity in the same process starts a new event loop.

## 0.0.18 - 2026-11-04

### Fixed
- `text_shadow` / `text_glow` no longer blank the whole frame on the GPU renderer (Android): without filter groups the glyphs are drawn again around the offset.
- A size given to a `dynamic` (and so to `image_async`) wins over the `fill_width` / `fill_height` of what it builds; `image_async(..).style(|s| s.size(28.0, 28.0))` is 28 px.
- A single-line `text_input` submits on Enter while the soft keyboard is still composing a word. With `deltaui_winit` 0.30.14 the keyboard's Enter/Done key reaches the app as an Enter key press on Android.

### Docs
- Android: the required `games-activity` and AppCompat versions, the cutout theme item, and that `safe_area()` contains the keyboard and is already applied by the window root. `image` documents that a pixel is a logical pixel unless a size is given.

## 0.0.17 - 2026-11-04

### Added
- Fonts: `TextView::family`, `italic`, `letter_spacing`, `line_height` and `features` (OpenType, e.g. `"tnum, zero"`); `Span::family`, `letter_spacing`, `features`; `.family(..)` on `text_input` and `text_area` (typed text and placeholder).
- `App::default_font(bytes)`, `set_default_family(name)` and `set_monospace_family(name)`: replace the font of text without a family, also at runtime (registered fonts are not added again). `Theme::font_family` / `mono_family` switch them with the theme.

### Fixed
- `pull_to_refresh`: removing the scroll area while it settles (a tap on a row that navigates away) no longer panics with "signal was disposed".
- A `dynamic` directly in a grid cell keeps its cell when it rebuilds (the wrapper no longer loses the placement the parent gave it).
- SVG text only loads the system fonts when it names a family that is not registered (no `/system/fonts` scan on Android for apps that register their fonts).

## 0.0.16 - 2026-11-04

### Added
- `Style::opacity`, `translate`, `scale`, `rotate`: a node (and what is in it) is faded, moved, scaled or rotated when the window scene is put together, without laying out again and without rebuilding its cached scene. Pointer hits follow the transform.
- `animate` (any `Lerp` value: floats, tuples, arrays), `animate_with` and `animate_color`; `tween` is `animate` for `f64`.
- `ImageView::tint` / `tint_with` (and the same on `image_async`): monochrome images in a color that follows signals.
- `Style::text_shadow` and `text_glow`: a blurred copy of the glyphs behind the text.
- `Track::AutoFill(min)` and `auto_grid(min_width, children)`: as many columns as fit; `GridView::item` flows children into the next free cell.
- `app_state()`, `on_resume`, `on_pause` (`AppState`): the app comes back to or leaves the foreground (window focus on the desktop, activity lifecycle on Android).
- `set_system_bars_visible(status, navigation)` hides the Android system bars (re-applied after a resume).
- `android::with_activity` is public, and `android::jni` re-exports the `jni` crate deltaui uses.
- `terminal`: `.input(signal)`, `.suggestions(..)` (tappable chips), `.height_fill()`, and Up/Down history on the input line.
- `App::transparent` also makes the Android window translucent (wallpaper behind it); not tested on a device.
- `impl ViewSeq for ()`: `column(())` is an empty stack.

### Fixed
- The placeholder of `text_input`, `text_area` and `search_field` was never painted.
- A `zstack` sized its cell by the content, so a long `scroll` page inside it overflowed the window.
- A drag that starts on a `scroll` area now reaches a gesture around it when the area can't scroll along that axis (a pager around a list); scroll areas no longer hide presses from gestures above them.
- Android: coming back to the app after the activity was stopped crashed with "host already has an accessibility delegate".

## 0.0.15 - 2026-11-02

### Changed
- Masonry is gone: views build nodes of an own tree, laid out by Taffy, with Parley text and
  per-node cached scenes; signals write straight into the nodes. The crate no longer depends on
  Masonry at all. kurbo, peniko, parley, accesskit, imaging and ui-events are re-exported at the
  crate root (`deltaui::kurbo`, formerly `deltaui::masonry::kurbo`; keyboard types are in
  `deltaui::ui_events::keyboard`). `deltaui::custom` and `deltaui::raw` are
  replaced by the public node tree (`with_tree`, `Custom`, `Element::new`); see the
  `custom_widget` example.
- Web: the host is rewritten (CPU canvas, WebGPU/WebGL2 as before).

### Added
- Screen reader support from the node tree: AccessKit on the desktop and Android (TalkBack), the ARIA mirror on the web.
- A draggable scroll bar in text areas.
- Touch text selection on the new editor (long press, handles, toolbar); `text(..).selectable()`.

### Fixed
- Android: scrolling a pull-to-refresh page no longer jumps back to the top when a finger lifts.
- Android: the on-screen keyboard opens for every text field, not only password fields.

## 0.0.14 - 2026-11-01

### Fixed
- A `dynamic` (or `show`) view whose source changed several times before the next frame panicked
  with `remove_child: child not found`: the second swap removed a child that the first swap had
  added but the tree had not registered yet. Queued edits of one widget now get a pass in between.
- An effect that writes a signal it reads itself panicked with `RefCell already borrowed`. The
  re-run is now queued until the effect has returned (and runs again, as before).

## 0.0.13 - 2026-11-01

### Added
- Node editor: `NodeGraph::arrange_with(Arrange::tree(ArrangeDirection::TopToBottom))`, a tidy
  tree layout (no overlaps, parents centered, measured node sizes, left-to-right or top-to-bottom,
  own gaps with `Arrange::Tree { .. }`).
- Node editor: `NodeEditorView::auto_fit(true)` keeps the view fitted while the graph changes,
  until the user pans or zooms; `NodeGraph::fit()` and the fit button start it again.
- `tree_async(roots, load, label)`: a tree whose children are fetched asynchronously on first
  expansion, with a "Loading…" row and a cache; items expanded from outside load as well.
- `scroll(..).max_height(px)`: as tall as the content, scrolls beyond the cap.
- `tag_input_with(tags, suggestions)`: a tag field with suggestions while typing (free text still
  works); `ComboboxView::on_submit` and `bare`.
- Feature `schema-form`: `schema_form(schema, value)` builds a form from a JSON Schema (objects,
  arrays with add/remove, strings, numbers, booleans, enums, `oneOf`/`anyOf` variants, local
  `$ref`, `required`, length/range keywords), `validate_schema` and `default_for_schema`.
- `Styled` is exported and keeps the methods of `TextView`, `ButtonView`, `CheckboxView` and
  `TextInputView` after `.style(..)`, so helpers can return `Styled<TextView>` and chain
  `.ellipsis()` or `.font_small()`.
- `App::monospace_font` and `Harness::register_monospace_font`: a registered monospace font becomes
  the generic monospace family that `Span::code()` uses.

### Changed
- Node editor: a connection label stays in the gap between its nodes (cut with an ellipsis when it
  does not fit) instead of running under the target node.

### Fixed
- `rich_text` and `markdown` are shaped again when a font is registered (the glyph fallback and
  monospace fonts didn't apply to text that was already laid out).

## 0.0.12 - 2026-11-01

### Added
- Node editor, viewport from code: `NodeGraph::fit`, `fit_selection`, `center_on`, `zoom_by`,
  `set_zoom` and the tracked `viewport()`; the graph point in the middle stays put when the
  editor is resized.
- Node editor, changing in place: `NodeGraph::update_node` and `replace_node` (id, selection and
  surviving connections stay), connection labels (`connect_labeled`, `set_connection_label`,
  `connection_label`), `Port::multi()` for inputs that take several connections.
- Node editor, look: `NodeSpec::line` (body text lines) and `NodeSpec::style(NodeStyle)` with
  border color, width and style (solid, dashed, double), background, text color, dimming and a
  highlight ring.
- Node editor: `NodeGraph::node_size`, the exported geometry constants (`HEADER_HEIGHT`,
  `ROW_HEIGHT`, `BODY_TOP`, `BODY_BOTTOM`, `LINE_HEIGHT`, `MIN_NODE_WIDTH`, `PORT_RADIUS`),
  `NodeEditorView::on_click` and `select_nodes_only`.
- `spawn_detached` and `spawn_in(owner, future)` for tasks that must outlive the view that
  started them; `spawn_local` documents that it doesn't.
- `Harness::click_at` and `double_click_at`.

## 0.0.11 - 2026-11-01

### Added
- Node editor (feature `node-editor`): `node_editor(NodeGraph)`, a canvas of nodes with typed,
  colored ports, connections drawn as curves, box selection, drag to move and to connect (pull a
  connected input to pick its connection up), zoom and pan with mouse, touchpad and touch, a
  minimap, zoom buttons, snapping, undo and redo, duplicate, auto-arrange, keyboard control,
  context events (right click, long press) and a drop event for connections let go on empty
  canvas. Nodes grow to fit their texts, and the editor follows the theme, including its corner
  shape, border width and shadows (Cybercore). New gallery page
  "Node editor".
- `Harness::right_click_at` in the test harness.

## 0.0.10 - 2026-11-01

### Changed
- Cache for path operations in the Vello fork (`deltaui_vello_common`/`cpu`/`hybrid` 0.0.8,
  `deltaui_imaging_vello_hybrid` 0.0.3, `deltaui_masonry*` 0.4.3): fills and strokes seen in two
  frames in a row keep their strips, so unchanged parts of a page are not tessellated again.
  Benchmark page without data changes: desktop 5.2 -> 2.9 ms CPU per frame, web 5.7 -> 1.9 ms on the
  main thread (3x the frames per second), phone 13.2 -> 12.4 ms. Content that moves (scrolling)
  doesn't hit the cache yet. `VELLO_NO_OP_CACHE=1` switches it off.

## 0.0.9 - 2026-11-01

### Changed
- Tree nodes keep their parent, so every node access is one hash lookup instead of up to four
  (forks `deltaui_tree_arena` 0.2.1, `deltaui_masonry*` 0.4.2). On a phone this took the benchmark
  page's frame jank away and gained about 7 frames per second.
- Web: the gallery is built with WebAssembly SIMD (`crates/gallery/.cargo/config.toml`). Pages
  render 20-70% faster and the wasm is 5% smaller. Apps should do the same (see "Size of the web
  build" in the README); browsers older than Chrome 91, Firefox 89 and Safari 16.4 can't load a
  SIMD build.

## 0.0.8 - 2026-10-31

### Changed
- Performance, from the new measurement framework: the forks now keep the strips of clip paths
  between frames, leave widgets outside their ancestors' clips out of the scene, look up tree nodes
  in constant time, share one font mapping, hash property lookups cheaply, and no longer pay for
  detailed tracing spans on Android. On a phone the benchmark page went from 86 to 105 frames per
  second while swiping and from ~51 to the display's 60 in forced redraws; on a desktop from
  46 to ~140 frames per second.
- The benchmark page of the gallery starts with a full event log, so it is in its steady state
  from the first frame.

### Added
- `scripts/perf.py`: a performance measurement framework with one result format for the headless
  tests, the desktop window, the web build (headless Chromium) and an Android phone, with stored
  baselines and a regression comparison (`docs/performance.md`).
- `deltaui::testing::record_metric` writes a measurement to the file named by `DELTAUI_PERF_JSON`.
- The gallery's benchmark page starts with its live data on when `DELTAUI_LIVE` is set (`?live` in
  the URL on the web), for `scripts/perf.py`.
- Android: debug and profile builds accept `env_<NAME>` intent extras that set environment
  variables (`am start ... --es env_DELTAUI_PAGE lists`); release builds ignore them.

## 0.0.7 - 2026-10-28

### Changed
- Web: the ARIA mirror of the accessibility tree is now off until a screen reader or keyboard user
  reaches the hidden "Enable accessibility" button (browsers can't tell whether assistive
  technology is running). Apps with large trees paid for the mirror on every frame before. Updates
  of the mirror also no longer allocate an `HTMLCollection` per child.

### Added
- Features `web-webgl` (WebGL2 as GPU backend in the browser) and `image-jpeg`, `image-webp`,
  `image-gif` (formats of `ImageSource::decode`). All are on by default, so nothing changes unless
  you set `default-features = false`; leaving out `web-webgl` makes the wasm 1.6 MB smaller.
- A `web` cargo profile for the browser build (`trunk build --release --cargo-profile web`): 35%
  smaller wasm than a plain release build. `scripts/wasm-size.py` shows where the size comes from.
  See "Size of the web build" in the README.

## 0.0.6 - 2026-10-25

### Added
- `table(..).scroll_x()`: the table scrolls horizontally (header and rows together) when its
  columns need more width than it gets, e.g. on a phone.

## 0.0.5 - 2026-10-25

### Added
- `sidebar_routed(router)`: a sidebar that follows and drives the router, without a signal to
  keep in sync.
- `zero_fill(labels, points)` (feature `chart`): one value per label, 0 where the data has none,
  so days without data keep their position on the x axis.

### Fixed
- A donut with a single slice no longer draws a hairline at 12 o'clock.

### Documentation
- A child of a `row` that should take the remaining width needs `.flex(1.0)`.
- `sidebar(..).collapse_below(width)` in the README.

## 0.0.4 - 2026-10-25

### Added
- **Charts** (cargo feature `chart`, off by default): `bar_chart` (grouped or `.stacked()`),
  `line_chart` (`.area()`), `donut_chart` and `sparkline`, driven by signals through
  `ChartData` / `series(..)`. Legend (click to hide a series), hover tooltip, arrow-key
  navigation, accessible description, categorical palette for light and dark themes.
- **Router** (`deltaui::router`): `Location` signal, `push` / `replace` / `back` / `forward`,
  the `Route` trait with `router::<R>()`, `link_to`, `set_hash_mode`. In the browser it uses the
  History API (back button, deep links); elsewhere an in-memory history.
- `navigate(url)`: same-tab navigation (full page load on the web).
- `table(..).auto_height()` and `.max_rows(n)`: tables sized by their rows.
- `text(..).ellipsis()`: cut-off text ends in "…"; table headers use it.
- `multi_select(Signal<BTreeSet<T>>, options)`: checkboxes over a dynamic list of options.
- `sidebar(..).collapse_below(width)`: collapses to icons on narrow windows.
- Roboto Bold for the web build (cargo feature `web-bold-font`, on by default), so `.bold()`
  has a visible effect in the browser.
- Gallery: a Charts page.

### Fixed
- A table inside `scroll(column(..).style(|s| s.fill_width()))` was only as wide as its widest
  cell; it now fills the viewport.

## 0.0.3 - 2026-10-25

### Fixed
- Native targets (Android, desktop) had no Masonry renderer selected in the published manifest;
  the vello hybrid renderer is now selected for them.
- Android: JNI local references are no longer leaked, and the event loop sleeps again.

## 0.0.2 - 2026-10-22

### Changed
- **Breaking:** `tabs` selects by key instead of index (`tabs(Signal<K>)`, `.tab(key, title,
  content)`).

### Fixed
- Tabs: arrow keys, Home and End navigate again, and the visible panel follows the selection.

## 0.0.1

First release on crates.io.
