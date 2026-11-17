# 03 Missing features

State: deltaui 0.0.38 (`0cd0cf2`). Paths are relative to `crates/deltaui/src`. A feature counts
as missing when a search of the source finds no implementation (the search terms are given) or
the code shows the gap. Per your scoping answers nothing is off the table except a CSS/HTML style
engine; text, IME and text editing were examined in more depth (MIS-01 to MIS-05).

What exists is broad: about 90 widgets (inputs, tables, trees, tabs, menus, dialogs, charts, a
node editor, a terminal, markdown, a schema form), a router, persistence, i18n with plurals,
file dialogs with a built-in fallback picker, typed drag and drop, camera and QR, Android intents,
permissions, notifications and haptics. The gaps below are what stands between that and the goal
"built for applications".

---

## Text, IME and text editing

### MIS-01 Text fields have no undo and redo

- **Category:** missing feature (text editing)
- **Severity:** high
- **Evidence (verified):** `scratch/bench/src/bin/verify.rs`, case `editing`: typing "hello" and
  pressing Ctrl+Z leaves "hello". The key handler in `widgets/editor.rs:758-873` has arms for X,
  C, V, A, arrows, Home/End, Delete, Backspace, Enter, Escape and characters; there is no Z or Y.
  The only undo in the crate is the node editor's (`widgets/node_editor/mod.rs:404-441`).
- **Impact:** G3, G1. Undo in a text field is a baseline expectation in every desktop app; all
  five consumers have forms and two have long-text editing (AIThingy's composer, FGraph's forms).
- **Proposed fix:** a per-editor history of (text, selection) snapshots, coalescing consecutive
  typing and breaking on caret moves, pastes and pauses; Ctrl+Z, Ctrl+Shift+Z / Ctrl+Y (Cmd on
  macOS); an entry in the touch toolbar. For long texts store edits (range, removed, inserted)
  instead of snapshots; this fits the rework in PERF-01.
- **Effort:** M
- **Breaking change:** no

### MIS-02 The input method is never told where the caret is, and is always enabled

- **Category:** missing feature (IME)
- **Severity:** high
- **Evidence (read):**
  - `set_ime_allowed(true)` is called once when a window is created (`desktop.rs:1028`); a search
    for `set_ime_cursor_area` and `set_ime_purpose` in `crates/deltaui/src` has no hit. The
    candidate window of a CJK input method therefore appears wherever the compositor defaults to,
    not under the caret, and the IME stays active while a button or a list has the focus.
  - `Ime::Enabled` and `Ime::Disabled` are ignored (`desktop.rs:789-801`).
  - On the web the hidden textarea is fixed at `left:0;top:0` with 1×1 px (`web.rs:159-163`) and
    is never moved, so the browser places the candidate window in the page's top left corner.
  - Not verifiable here without a CJK input method; to check, type with fcitx5/ibus on Wayland
    and with a Chinese or Japanese IME in Chrome.
- **Impact:** G3, G2. Chinese, Japanese and Korean input is impractical; this is the standard
  first complaint about self-drawn toolkits.
- **Proposed fix:** the editor reports its caret rectangle (it already computes
  `cursor_geometry`, `widgets/editor.rs:299,339`) through a new `ime::set_caret_rect`; the desktop
  host calls `set_ime_cursor_area` and toggles `set_ime_allowed` with text focus; the web host
  moves the textarea to the caret and gives it the field's font size.
- **Effort:** M
- **Breaking change:** no

### MIS-03 No input types: every field gets the plain text keyboard, and the web gets no autofill

- **Category:** missing feature (mobile and web text input)
- **Severity:** medium
- **Evidence (read; partly verified on the phone):**
  - `ime::Kind` has three values: `Text`, `Multiline`, `Password` (`ime.rs:32-39`). `number_input`,
    `time_input`, `search_field` and a field for an e-mail address or URL all open the full
    alphabetic keyboard on Android. No API sets capitalisation or switches autocorrect off; on the
    phone the first word of a to-do stayed lower-case (`scratch/shots/android-3.png`).
  - On the web the textarea is created with `autocapitalize="off"`, `autocomplete="off"`,
    `spellcheck="false"` (`web.rs:164-166`) and is emptied after every input event
    (`web.rs:986,1002`), so mobile browsers offer no suggestions or autocorrect, and password
    managers and browser autofill cannot see or fill any field.
  - Hypothesis: on Android Chrome with Gboard, Backspace arrives as `keydown` with key code 229,
    which the host skips (`web.rs:943-945`), and because the textarea is empty no `input` event
    follows, so Backspace would do nothing. To verify: open the web gallery in Chrome on the phone
    and delete text with the on-screen keyboard.
- **Impact:** G2, G3, G7. BuddyBox and AIThingy are used in mobile browsers; login forms without
  password-manager support are a real adoption problem.
- **Proposed fix:** `InputKind { Text, Multiline, Password, Number, Decimal, Email, Url, Phone,
  Search }` plus `capitalize`/`autocorrect` options on the field builders; map them to Android's
  `inputType` and to `inputmode`/`autocomplete`/`type` on the web. For autofill on the web, mirror
  the focused field into a real, positioned `<input>` (the same element MIS-02 needs).
- **Effort:** M
- **Breaking change:** no

### MIS-04 Text layout options: no alignment, no line clamp, no runtime fonts

- **Category:** missing feature (typography)
- **Severity:** medium
- **Evidence (read):**
  - `TextStyle` has size, weight, italic, mono, family, letter spacing, line height and features
    (`text.rs:262-275`); there is no text alignment (a search for `Alignment`, `text_align` finds
    only stack alignment) and no maximum line count (`max_lines`, `line_clamp`: no hit). Wrapped
    text is always start-aligned; a centred multi-line label needs a custom widget.
  - `Overflow` is `Visible`, `Clip`, `Ellipsis` (one line) or `Wrap` (`text.rs:349-360`): "two
    lines, then an ellipsis" cannot be expressed.
  - Fonts are `&'static [u8]` and families `&'static str` everywhere (`text.rs:92,118,268`,
    `app.rs:77`, `theme.rs` `font_family`, `widgets/fields.rs:92`), keyed by the data pointer
    (`text.rs:197`). Loading a font from a file or the network at run time, or a family name from
    settings, requires leaking memory.
- **Impact:** G1, G6, G7.
- **Proposed fix:** `TextView::align(Start|Center|End|Justify)` and `.max_lines(n)` mapped to
  Parley's alignment and a line-limited break; accept `impl Into<Arc<[u8]>>` / `peniko::Blob` for
  fonts and `impl Into<Arc<str>>` for families.
- **Effort:** M
- **Breaking change:** yes (font and family parameter types; source-compatible for `&'static`
  callers if done through `Into`)

### MIS-05 Desktop text-field conventions that are absent

- **Category:** missing feature (text editing)
- **Severity:** medium
- **Evidence (read):** in `widgets/editor.rs`
  - no context menu: the editor sets `key`, `pointer`, `wheel`, `focus`, `text`, `preedit`
    handlers but no `secondary` (`:1122-1130`); right-click does nothing (touch has a toolbar,
    `:618-715`);
  - no PageUp/PageDown, no Ctrl+Up/Down (`:758-873`; `verify.rs` confirms PageDown is ignored);
  - no middle-click paste of the primary selection on Linux, and selecting text does not set it
    (`clipboard.rs:24-32` has one clipboard, text only);
  - selected text cannot be dragged, and dropped text is not accepted;
  - on macOS word movement is bound to Cmd (`:749-753`), where the platform uses Option, and Cmd
    means line start/end;
  - a composition in progress is not underlined (no drawing for the preedit range in
    `Ed::draw`, `:369-442`; seen on the phone, `scratch/shots/android-5.png`).
- **Impact:** G3 (native feel).
- **Proposed fix:** a default context menu (cut, copy, paste, select all, undo, redo) built on
  `context_menu`; the missing keys; primary selection through `wl-clipboard-rs` (already a
  dependency); per-platform key tables; underline the compose range (Parley exposes it).
- **Effort:** M
- **Breaking change:** no

---

## Windows and system integration

### MIS-06 Window control stops at size, position, title, maximize and blur

- **Category:** missing feature (windowing)
- **Severity:** high
- **Evidence (read):** `WindowOptions` and `WindowHandle` offer size, min/max size, position,
  maximized, resizable, transparent, blur, minimize, focus, title, close (`window.rs:50-112`,
  `:307-407`). Searches in `crates/deltaui/src` for `fullscreen`, `decorations` (as a window
  option), `window_icon`/`set_icon`, `always_on_top`/`window_level`, `drag_window`, `monitor`
  (as an API), `set_cursor_grab` find nothing. There is no way to make a frameless window with a
  custom title bar, to go fullscreen, to set the window icon, to keep a tool window on top, to
  make a window modal to its parent, or to ask which monitors exist. Closing the main window ends
  the app even while other windows are open (`desktop.rs:345-351`, `:782-784`).
- **Impact:** G3, G1. These are table stakes for desktop applications (media viewers, launchers,
  tool palettes, kiosk screens); winit already provides all of them.
- **Proposed fix:** extend `WindowOptions`/`WindowHandle` with `fullscreen`, `decorations`,
  `icon`, `level`, `parent`/`modal`, `start_drag()`/`start_resize(edge)`, `monitors()`, and an
  app-level `quit_on_last_window_closed` policy; forward to winit, no-ops with a documented note
  on web and Android.
- **Effort:** M
- **Breaking change:** no

### MIS-07 System integration is Android-first; the desktop and the web lack the equivalents

- **Category:** missing feature (platform services)
- **Severity:** medium
- **Evidence (read):**
  - Notifications exist for Android only; elsewhere `notify` returns `false`
    (`notifications.rs:49-90`, README "Other platforms return `false` for now").
  - The clipboard carries plain text only (`clipboard.rs:24-32`): no images, files or HTML.
  - Dragging out of the app works on Wayland only (`desktop.rs:420-435`, `drag_out.rs:10`).
  - The system font scale is reported by Android only (`android.rs:180`; no other caller of
    `system::report_font_scale`), so `follow_system_font_scale` does nothing on desktop and web.
  - Dark mode on the desktop relies on winit's `ThemeChanged` (`desktop.rs:822-824`). Hypothesis:
    winit 0.30 does not emit it on Wayland (it needs the settings portal), so
    `follow_system_theme` would not follow there; check by switching the desktop's colour scheme
    while the gallery runs.
  - No tray icon, global shortcuts, native menu bar (macOS), single-instance handling, URL scheme
    or file association handling on the desktop, auto-start or auto-update (searches: `tray`,
    `global_shortcut`, `NSMenu|muda`, `single_instance`, `updater`: no implementation).
- **Impact:** G3, G2.
- **Proposed fix:** in order of value: desktop notifications (`notify-rust` on Linux/Windows,
  Notification API on the web); the settings portal for colour scheme, accent and text scale on
  Linux; clipboard images; drag-out on Windows and X11; then tray and single instance as optional
  features.
- **Effort:** L (as a whole; each item S to M)
- **Breaking change:** no

---

## Styling, motion and accessibility

### MIS-08 `Style` lacks gradients, margins, height limits, aspect ratio and free positioning

- **Category:** missing feature (styling and layout)
- **Severity:** medium
- **Evidence (read):** the fields of `Style` (`style.rs:22-46`) are padding, background (the
  builder only takes a `Color`, `:129-132`, although `properties/types/gradient.rs` has 354 lines
  of gradient types), border, radius, shadow, accent bar, corner marks, width, height, min/max
  **width**, gap, color, opacity, translate, scale, rotate, text shadow. There is no margin, no
  `min_height`/`max_height` (only `ScrollView::max_height`, `widgets/layout.rs:239`), no aspect
  ratio, no per-side border, no absolute position or z-order (only `zstack` and `place`), no
  outline, no background image.
- **Impact:** G1, G6. FGraph asked for `max_height` and got it on `ScrollView` only; gradient
  buttons and headers need a `canvas`.
- **Proposed fix:** add `background_gradient`, `margin*`, `min_height`/`max_height`,
  `aspect_ratio`, `border_each`, and an `absolute(inset)` placement mapped to Taffy's
  `Position::Absolute`.
- **Effort:** M
- **Breaking change:** no

### MIS-09 No transitions: state changes of every built-in widget are instant

- **Category:** missing feature (animation)
- **Severity:** medium
- **Evidence (read):** `tween`/`animate`/`animate_color` exist as signals
  (`style.rs:69-84`, `reactive/src/time.rs`), but inside `widgets/` only the spinner, the
  indeterminate progress bar and the skeleton animate (`widgets/controls.rs:90,907-945`,
  `widgets/visuals.rs:504`). Hover and press colours, the switch thumb, checkbox ticks, accordion
  and collapsible, tabs, modal and drawer appearance, toasts and menus change in one frame. There
  is no `transition` on `Style`, no enter/exit animation for `show`/`for_each`, no theme tokens
  for durations and easings, and no "reduce motion" setting (searches: `transition`,
  `reduced_motion`: no hit).
- **Impact:** G6 (the goal names animation explicitly).
- **Proposed fix:** `Style::transition(Duration, Easing)` that interpolates the paint-only
  properties (colours, opacity, transform, radius, shadow) between resolved styles; this fits the
  existing split where opacity and transforms bypass the cached scene (`tree.rs:586-593`). Then
  give the built-in widgets default transitions from two theme tokens, honour a
  `prefers_reduced_motion` signal, and add enter/exit hooks to `show` and layers.
- **Effort:** L
- **Breaking change:** no

### MIS-10 Accessibility: values, text and announcements are not exposed

- **Category:** missing feature (accessibility)
- **Severity:** medium
- **Evidence (read):** `A11yState` holds checked, selected, expanded, level, has_popup and a
  description (`tree.rs:211-220`). `a11y.rs` never sets numeric value, minimum, maximum or step
  (the web mirror reads them, `web_a11y.rs:297-305`, but they are never written), offers no
  Increment/Decrement action (`a11y.rs:208-246`), exposes a text field as one value string without
  caret, selection or per-character bounds (Parley is compiled with its `accesskit` feature,
  `crates/deltaui/Cargo.toml`, but `widgets/editor.rs` does not use it), and has no live regions,
  so toasts and validation errors are not announced. The whole tree is rebuilt per frame
  (PERF-08). `scratch/bench` shows 6003 AccessKit nodes for 2000 rows.
- **Not verified:** behaviour with Orca, NVDA, VoiceOver or TalkBack was not tested in this audit;
  the tests cover the tree shape only (`tests/a11y.rs`).
- **Impact:** G3. A slider, a number input and any text field are only partly usable with a
  screen reader.
- **Proposed fix:** numeric value/range/step and Increment/Decrement for sliders and number
  inputs; `PlainEditor::accessibility` for text fields; `Live::Polite` on toasts and field errors;
  a test per widget family that asserts role, name, value and actions.
- **Effort:** M
- **Breaking change:** no

### MIS-11 One global theme and one layout direction

- **Category:** missing feature (theming, internationalisation)
- **Severity:** medium
- **Evidence (read):** the theme is a single global signal (`theme.rs:744-860`; a search for a
  scoped provider finds nothing), so a dark sidebar in a light app, or a themed preview, means
  styling every widget by hand. `i18n::is_rtl()` exists (`i18n.rs:270`) but nothing in layout or
  widgets reads it: rows are not mirrored for Arabic or Hebrew. There is no high-contrast theme
  and no system accent colour.
- **Impact:** G6, G1.
- **Proposed fix:** look the theme up through context (`provide_theme` for a subtree, the global
  signal as the root default); a direction flag on the tree that swaps row direction, start/end
  padding and alignment; a `Theme::high_contrast()`.
- **Effort:** L
- **Breaking change:** yes (widgets that call `theme()` in handlers need the scoped lookup)

---

## Low-severity gaps

| ID | Title | Category | Evidence | Impact | Proposed fix | Effort | Breaking |
|---|---|---|---|---|---|---|---|
| MIS-12 | Ellipsis cuts by `char`, not by grapheme | text | `fit_ellipsis` iterates `char_indices` (`text.rs:459-477`): an emoji sequence or a base letter plus combining mark can be split | G6 | Cut at Parley cluster boundaries | S | no |
| MIS-13 | Registered fonts are fallbacks for 13 scripts only | text | `SCRIPTS` (`text.rs:14-17`) lists Latin, Greek, Cyrillic, Arabic, Hebrew, Devanagari, Thai, Han, Kana, Hangul and common; hypothesis: a bundled font for Bengali, Tamil, Georgian, Armenian or Ethiopic is not used as fallback on the web (no system fonts). Check with a Noto subset in the harness | G2 | Take the scripts from the font's own coverage | S | no |
| MIS-14 | Widgets the consumers built themselves | widgets | Editable key/value table (`rca-gui/src/form.rs:1390`), a keyed wrapping list (`BuddyBox/crates/ui/src/kit/parts.rs:160-177`), money formatting and parsing (`BuddyBox/crates/ui/src/kit/format.rs:10-49`), a confirm-then-run helper and action-result toasts (`BuddyBox/crates/ui/src/kit/parts.rs:115-158`) | G1, G7 | See `08` | M | no |
| MIS-15 | No developer tooling in the library | tooling | Searches for `inspector`, `devtools`, `hot_reload` find nothing; the only aids are `DELTAUI_FRAME_STATS` and `Harness::debug_chain` | G7 | A debug overlay (node bounds, style layers, redraw flashes, effect counts) behind a feature | L | no |
| MIS-16 | No project template or packaging helper | tooling | Every Android app carries its own Gradle project (`android/` here; `AIThingy/android`, `BuddyBox/android`, `AndroidLauncherCyberpunk/android`); the web needs a hand-written `index.html` and Trunk setup | G7 | `cargo generate` templates for desktop/web/Android, later a small CLI | M | no |
| MIS-17 | The web host does not observe its container | web | `ResizeObserver` is enabled in `web-sys` features (`crates/deltaui/Cargo.toml`) but never used; size is polled per frame and on window `resize` (`web.rs:525-539,1023`), so a mounted element that changes size without a window resize is noticed only at the next frame for another reason | G2 | Observe the canvas | S | no |
| MIS-18 | No inspector for the widget tree and the reactive graph | tooling | The debug overlay (MIS-15) shows one node at a time and counters; there is no view of the whole tree, of signals, memos and effects with their dependencies, or of the values a signal holds | G7 | Devtools like React's: (1) an inspector window inside the app (built with deltaui): widget tree, properties, style layers, layout; owners, signals, memos, effects with dependencies, run counts and where they were created (`#[track_caller]`); values for named signals and `#[derive(Store)]` types (signals do not require `Debug`); selecting highlights in the overlay. (2) later the same as a separate app over a WebSocket protocol (the app is the client, so the web and Android via `adb reverse` work). No editing of values or time travel | XL | no |
