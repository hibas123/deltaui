# deltaui

A GUI library for Rust with **SolidJS-style fine-grained reactivity**, on its own node tree:
[Taffy](https://github.com/DioxusLabs/taffy) lays it out, [Parley](https://github.com/linebender/parley)
shapes and edits the text, [Vello](https://github.com/linebender/vello) draws it. Every node
caches its scene, and a signal writes straight into the node that reads it.

- **Components run once.** No virtual DOM, no diffing: when a signal changes, exactly the
  widgets that read it are updated.
- **Async built in.** Resources, actions, suspense, timers – all cancelled automatically
  when the component that started them goes away.
- **Typed styles, no CSS.** `.style(|s| s.padding(8.0).when_hovered(|s| …))`, themes with dark and
  light mode (and the neon Cybercore theme) that restyle every widget, switchable at runtime.
- **One codebase for Linux (Wayland), Android and the web**, with Windows close behind and
  X11 and macOS following (see [Platforms](#platforms) for what is verified where). The
  desktop and Android hosts draw on the GPU (Vello's sparse-strips renderer on wgpu, a CPU
  rasterizer as fallback); the web host draws with the CPU rasterizer into a canvas, or on the GPU.
- **Testable.** A headless harness clicks, types and renders PNGs, without a window or a GPU.

| | | |
|---|---|---|
| ![Counter](docs/screenshots/counter.png) | ![Inputs](docs/screenshots/inputs.png) | ![To-dos](docs/screenshots/todos.png) |
| ![Dialog](docs/screenshots/dialog.png) | ![Layout](docs/screenshots/layout.png) | ![Light theme](docs/screenshots/light.png) |

## Quick start

```toml
[dependencies]
deltaui = { path = "crates/deltaui" }
```

```rust
use deltaui::prelude::*;

fn counter() -> impl View {
    let count = signal(0);
    column((
        text(move || format!("Count: {}", count.get())).font_size(32.0).bold(),
        row((
            button("−").on_click(move || count.update(|c| *c -= 1)),
            button("+").on_click(move || count.update(|c| *c += 1)),
        )),
        show(move || count.get() >= 10, || text("That's a lot!")),
    ))
    .style(|s| s.padding(24.0).gap(12.0))
}

fn main() {
    App::new("Counter").size(400.0, 300.0).run(counter).unwrap();
}
```

The same view can be written declaratively with [`ui!`](#the-ui-macro).

Run the gallery, which shows every feature. Dependencies are compiled with
optimizations even in dev builds (see the workspace `Cargo.toml`); without that, Vello and
Parley make debug builds very slow.

```sh
cargo run -p gallery                      # desktop (DELTAUI_FRAME_STATS=1 prints where each second went)
cd crates/gallery && trunk serve --open   # browser
cd crates/gallery && trunk build --release --cargo-profile web   # web build for deployment, see "Size of the web build"
```

### Examples

Small, single-file programs, one per topic (`cargo run -p deltaui --example <name>`).
They are written with the [`ui!` macro](#the-ui-macro); the Quick start above shows the same
thing with plain builder functions.

| Example | Shows |
| --- | --- |
| `counter` | signals, buttons, reactive text |
| `todo` | stores, keyed lists, text input, filtering |
| `async_fetch` | `resource`, `action`, `suspense`, loading and error states |
| `multi_window` | opening, closing and controlling windows |
| `styling` | styles, hover/pressed variants, reactive styles, light/dark themes |
| `inputs` | slider, switch, radio group, select, number input, text area, checkbox |
| `layout` | grid with spans, `zstack`, rows with spacers, split pane, scrolling |
| `lists` | `for_each` (keyed, reorderable) and a 1,000,000-row `virtual_list` |
| `overlays` | modal dialog and anchored popover menu |
| `gestures` | drag, pinch (Ctrl+wheel), double tap and long press on a canvas |
| `drag_and_drop` | typed in-app drag and drop, dragging a file out, dropping files in |
| `shortcuts` | component-scoped keyboard shortcuts |
| `canvas` | custom drawing, `interval`, `tween` animation |
| `glass` | transparent window, background blur switch, opacity via the theme's alpha |
| `custom_widget` | a custom view built on a node of the tree: size, drawing, clicks |

## Concepts

### Components and signals

A component is a plain function that returns `impl View`. It runs **once**. Dynamic parts
are closures that read signals:

```rust
fn greeting(name: Signal<String>) -> impl View {
    text(move || format!("Hello, {}!", name.get()))   // re-runs when `name` changes
}
```

| Primitive | Purpose |
|---|---|
| `signal(v)` | A reactive value. `Copy`, so move it into as many closures as you like. |
| `memo(f)` | A cached derived value; notifies readers only when the result changes. |
| `effect(f)` | A side effect that re-runs when its dependencies change. |
| `batch(f)` | Apply several writes, then update once. |
| `provide_context` / `use_context` | Dependency injection down the component tree. |
| `on_cleanup(f)` | Runs when the owning component is removed. |

### Sharing app state

Signals are `Copy` and move into closures freely. Other handles (an API client, a settings
object, an `Rc` of anything) don't need a `.clone()` per closure either:

```rust
#[derive(Clone)]
struct Api { base: Rc<str> }

fn app() -> impl View {
    provide_context(Api { base: "https://example.org".into() });
    settings_page()
}

fn settings_page() -> impl View {
    button("Sync").on_click(|| {
        let api = expect_context::<Api>();   // works in handlers, not only in the component body
        spawn_local(async move { api.sync().await });
    })
}
```

- Put app-wide handles in `provide_context` at the top and fetch them where they are used,
  also inside event handlers and tasks.
- Keep a non-`Copy` value that several closures of one component need in a `StoredValue`
  (`StoredValue::new(v)`), which is `Copy`: `stored.with_value(|v| ..)`.

### Stores

`#[derive(Store)]` turns a struct into one signal per field. Nested stores and lists of
stores (`StoreVec`) keep updates fine-grained:

```rust
#[derive(Store, Clone)]
struct Todo { title: String, done: bool }

#[derive(Store, Clone)]
struct State { filter: Filter, #[store(nested)] todos: Vec<Todo> }

let state = store(State { filter: Filter::All, todos: vec![] });
state.todos.push(Todo { title: "Write docs".into(), done: false });
for_each(move || state.todos.items(), |t| *t, |todo: TodoStore| {
    checkbox(todo.done, move || todo.title.get())   // toggling one item updates one row
})
```

### Control flow

| View | |
|---|---|
| `show(cond, view).fallback(other)` | Conditional rendering |
| `dynamic(source, render)` | Re-render when `source` changes |
| `for_each(items, key, view)` | Keyed list: items keep their state when reordered |
| `switcher(index, (a, b, c))` | Tabs: all children stay alive, one is visible |
| `suspense(fallback, content)` | Fallback until the resources inside have loaded |
| `virtual_list(len, item)` | Only builds visible rows (100 000+ items) |

Add `.cached()` to a container (or wrap content in `cached_scroll_section(child)`, which is
a container with `.cached()`) to reuse its rendered pixels while scrolling. Give the container
a solid, opaque background and put rounded corners and borders on its child. It clips to its
bounds and keeps the children interactive. It paints them live while the cache warms, when
the drawing changes, and while a child has focus. Sizes in multiples of 8 logical px are
whole device pixels at common scales; other sections are drawn live.

In a `row` or `column`, `show`, `dynamic` and `for_each` don't add a widget of their own: what
they render becomes children of the row or column, so its `gap` applies between list items and
a hidden `show` takes no space. A list that is styled, or has `.horizontal()` / `.align(…)`, is
a container of its own, as is any of them inside another parent such as `container` or `grid`.

Branches that return different widgets don't need `.into_any()` in most cases:

```rust
dynamic(move || busy.get(), |busy| {
    if busy { Either::Left(spinner()) } else { Either::Right(text("Done")) }
});
let mut parts = Children::new();         // a list of different widgets
parts.push(text(title).bold());
parts.push(error.map(|e| banner(BannerKind::Error, e)));   // `None` renders nothing
column(parts);
```

`.into_any()` is for the rest (three or more types, a function returning one of several).
`ui!`'s `if` and `match` erase the branches themselves.

### Async

```rust
let user = resource(move || user_id.get(), |id| async move { api::user(id).await });
text(move || match user.get() { Some(u) => u.name, None => "Loading…".into() })

let save = action(|user: User| async move { api::save(user).await }).toast("Saved");
button("Save").primary().action(save, current_user)   // disabled with a spinner while it runs
confirm("Delete the account?").danger().then(move || delete.dispatch(id));
```

`action(..).toast("Saved")` shows the success message or the error of a `Result`;
`.toast_with(..)` builds both texts, and `.on_result(|r| ..)` runs any code when a dispatch
finishes.

- Futures run on the UI thread (`spawn_local`) and belong to the current component.
  They are cancelled when it is removed, or when a resource's input changes.
- A task started by an event handler (a click, a key, a submit) runs to its end, even if the
  handler's component goes away meanwhile: a dialog's "Save" can save and close the dialog.
  It sees the component's contexts while the component lives. Tie such work to a component
  with `spawn_in(owner, ..)` where it should stop with it.
- `sleep`, `interval`, `interval_while(active, period, f)` (pauses while e.g. a page is
  hidden), `timeout`, `debounced(delay, source)` and `tween(duration, easing,
  target)` for animations.
- Heavy work: `unblock(|| …).await` runs a closure on a thread. To write a signal from
  another thread, use `signal.remote_setter()`.

### Styling and themes

```rust
button("Save").style(|s| {
    s.background(theme().accent)
        .color(theme().on_accent)             // text color is inherited by labels inside
        .radius(8.0)
        .when_hovered(|s| s.background(theme().accent_hover))
        .when_pressed(|s| s.background(theme().accent_active))
        .when_disabled(|s| s.background(theme().control_disabled))
})
```

- Styles are typed: `padding`, `background`, `border`, `radius`, `shadow`, `width`,
  `height`, `gap`, `color`, … plus `hover`, `pressed`, `focused` and `disabled` variants.
- A style closure that reads signals is reactive: `s.when(selected.get(), |s| …)`.
- Beyond colors and boxes: `linear_gradient(degrees, [colors])` (or `background_gradient` with
  any `Gradient`), `border_each(top, right, bottom, left, color)`, `margin`/`margin_xy`/
  `margin_each`, `min_height`/`max_height`, `aspect_ratio(16.0 / 9.0)`, and
  `absolute(Inset::new().top(8.0).right(8.0))`, which takes a widget out of the flow and places
  it in its parent (a badge in a corner). The gallery's Layout page has a "Shape" tab with all
  of them.
- `Theme::dark()`, `Theme::light()` and `Theme::cybercore()` hold the design tokens: colors, the
  base radius, text size and spacing, plus the shape of corners and borders, shadows, the dialog
  scrim, terminal colors and a style per widget (`Components`). `set_theme(...)` restyles the
  whole app at runtime, and styles reading `theme()` follow automatically. A theme sets only what
  should differ: `Theme { accent: …, ..Theme::dark() }`. `Theme::high_contrast_dark()` and
  `high_contrast_light()` are the high-contrast pair, `with_accent(color)` re-tints any theme,
  and `themed(|t| theme, view)` gives a part of the app (a sidebar, a preview) a theme of its
  own. The full model (what a theme can
  change, how it stacks with `.style(..)`, writing your own) is in
  [`docs/theming.md`](docs/theming.md).
- `font_size` is the base text size (15 px). `theme().font_small()`, `font_xsmall()` and
  `font_large()` derive from it, and `text(…).font_small()` (also `.font_xsmall()`, `.font_large()`)
  follows it. Changing it at runtime resizes all labels, text fields and rich text, except
  those with an explicit `.font_size(px)`.
- `spacing` (4 px) is the density: the padding of buttons, inputs, selects and badges, the default
  row/column gap, and the padding and gaps of dialogs, menus, tabs, toasts and bars scale with
  it. Use `space(8.0)` in your own styles for a size that follows it (`space(8.0)` is 8 px at the
  default and 12 px at spacing 6).
- The gallery's "Theme editor" page edits every token live; `theme().to_rust()` (also behind its
  "Copy theme" button) gives the result as Rust code to paste into your app.

### Motion

```rust
// Hover, press and focus states fade by themselves (the theme's `motion.state`, 120 ms).
// A style that changes with a signal moves when it asks for a transition:
container(text("Row")).style(move |s| {
    s.background(if selected.get() { theme().accent } else { theme().surface })
        .transition(theme().motion.state)
});
// Coming in and going out (`show`, `for_each`, layers):
card(text("Saved")).style(|s| s.enter(|s| s.opacity(0.0).translate(0.0, 8.0)).exit(|s| s.opacity(0.0)));
// Values a style can't move by itself:
let width = motion_tween(|| theme().motion.movement, move || if open.get() { 240.0 } else { 0.0 });
```

- `Style::transition(Transition)` moves colors, opacity, `translate`/`scale`/`rotate`, the corner
  radius and the shadow from the old look to the new one; sizes and padding snap.
  `Transition::NONE` turns the default for states off.
- `enter(..)` is the look a node comes in from, `exit(..)` the one it goes to when it is removed:
  it stays painted where it was, out of layout and input, until it gets there. `fade()` is both
  at opacity 0.
- The theme's `motion: Motion { state, movement, presence }` sets the durations (120, 200 and
  160 ms, ease-out); `Motion::NONE` turns motion off for a theme.
- The built-in widgets move: hover and press colors, the switch's knob, checkbox and radio
  marks, tabs, collapsible bodies, dialogs, menus, popovers and toasts (fade), drawers (slide).
- `reduced_motion()` is a signal: the browser's `prefers-reduced-motion`,
  `DELTAUI_REDUCED_MOTION=1`, or `set_reduced_motion(true)`. While it is on everything snaps.
  The test harness starts with it on, so frames show where a change ends up;
  `h.set_motion(true)` and `h.animate(ms)` test the motion itself.

### Text blended as in linear light

Colors are blended as they are stored (sRGB), which makes light text on a dark background look
thin. Custom views that draw glyphs on a background they know, such as a terminal, can have
them blended as in linear light, like kitty does:
`painter.glyphs(font, brush).brush_transform(Some(low_level::linear_text_over(background)))`.
Dark text on a light background then looks thinner. Widgets' text is drawn as before.

### App ID (Linux)

`App::new("Editor").app_id("org.example.Editor")` sets the Wayland app ID and X11 window class
of all windows. Use the file name of the app's `.desktop` file without `.desktop`, so that the
desktop shows its icon and name for the windows.

### Transparent windows and blur

```rust
App::new("Glass")
    .transparent(true)   // what is behind the window shows through where colors have alpha
    .blur(true)          // blur it (switch later with `use_window().set_blur(on)`)
    .theme(Theme { background: rgba(24, 24, 27, 190), ..Theme::dark() })
    .run(app)
```

`WindowOptions` has the same `transparent` and `blur`. Transparency is fixed when the window
is created; the amount comes from the alpha of the theme's `background` (and other colors).
Blur works on Windows 11 (acrylic), KDE Plasma (Wayland and X11), macOS and the web
(`backdrop-filter`). Compositors without a blur protocol, such as Hyprland, blur transparent
windows by themselves when their own blur setting is on. Blur has no effect on windows that
aren't transparent.

### The `ui!` macro

`ui!` writes view trees declaratively. It is sugar over the builder functions above, so every
widget and component works in it, and you can mix both styles.

```rust
fn counter(initial: i32) -> impl View {
    let count = signal(initial);
    let is_big = memo(move || count.get().abs() >= 10);

    ui! {
        column(align: Align::Center) {
            // Reactive style: the border turns red once the count is big.
            style {
                padding: 24.0,
                gap: 16.0,
                radius: 12.0,
                border: (2.0, if is_big.get() { rgb(239, 68, 68) } else { rgb(63, 63, 70) }),
            },
            text("Count: {count}").font_size(32.0).bold(),     // interpolated and reactive
            row {
                style { gap: 8.0 },
                button("−", on_click: move || count.update(|c| *c -= 1)),
                button("+", on_click: move || count.update(|c| *c += 1)),
                button("Reset", on_click: move || count.set(initial),
                    disabled: move || count.get() == initial),
            },
            if is_big.get() { text("That's a big number!") },
        }
    }
}
```

- `head(args) { children }`: positional arguments go to the function, `name: value` calls
  `.name(value)`, the children (comma separated) are passed as the last argument.
- `style { padding: 8.0, hovered { … }, when(cond) { … } }` is a typed, reactive style.
- `"{expr}"` in a string is interpolated and follows the signals it reads.
- `if` / `else if` / `else`, `for x in items, key = *x.id { … }` and `match` replace
  `show`, `for_each` and `dynamic`; `{ expr }` and `..views` embed your own views.
- Components take `Children` to hold views: `fn card(content: Children) -> impl View`, used as
  `card { text("a"), text("b") }`.

rustfmt doesn't format inside `ui! { … }`, so keep blocks small and split them into
components.

### Layout

`row`, `column` (flex, `.flex(1.0)` to grow, `spacer()`), `grid` with `Px`, `Fr`,
`Percent` and `Auto` tracks and spans, `zstack` with `.align_self(UnitPoint::…)`,
`scroll`, `split`, `center`, `place(UnitPoint::…, view)` and `container`.

A child of a `row` or `column` is only as large as its content. To take the remaining space
give it `.flex(1.0)`: the page area next to a `sidebar` (for example a `scroll(..)`) needs it,
otherwise it gets only the width of its widest child.

Responsive layouts don't need the window width: `responsive(|class| view)` builds for the
`SizeClass` (`Compact`, `Regular`, `Wide`) of its own width, by the theme's `breakpoints`, and
`.on_width(|w| ..)` reports any view's laid-out width. `is_compact()` and `size_class()` are the
window's class by the same breakpoints. A content column is `fill_width().max_width(820.0)`.

### Widgets

Every widget is a function returning a `View`; the full signatures are in the rustdoc
(`cargo doc -p deltaui --open`), and the gallery shows each one running.

**Text and rich text**

| View | |
|---|---|
| `text` | Label; pass a closure for reactive text |
| `selectable_text` | Text that can be selected and copied |
| `rich_text` + `span` | Mixed styles in one wrapping paragraph, clickable links |
| `markdown` | Simple Markdown: headings, emphasis, code, links, lists, tables |
| `link`, `open_url` | Accent-colored clickable text; open a URL in the browser |

**Buttons and inputs** (all bind two-way to a signal)

| View | |
|---|---|
| `button` | Button with a label or any child view |
| `text_input`, `text_area` | Single- and multi-line text |
| `password_input` | Dots with a reveal button |
| `search_field` | Magnifier, clear button, Escape to clear |
| `number_input` | Stepper field with a range |
| `tag_input` | List of tags as removable chips |
| `key_value_editor` | Editable key/value rows (a field or a choice of keys, a value field, add and remove), bound to a `Signal<Vec<(String, String)>>` |
| `checkbox`, `switch` | Boolean; a checkbox can show a third, box state (see below) |
| `radio_group`, `segmented` | One of several options |
| `select`, `dropdown`, `dropdown_dynamic` | Dropdowns (by index, by value, options from a function) |
| `combobox` | Text field with completions |
| `slider`, `range_slider` | Value, or a low–high range |
| `date_picker`, `calendar`, `time_input` | Dates and times |
| `color_picker` | Area, hue, opacity, hex field, swatches |
| `field` | Label, help text and error around any input |
| `form_grid` | Rows of label and control with one row height; labels above on phones |

**Display**

| View | |
|---|---|
| `progress`, `circular_progress`, `segmented_progress` | Bar, ring, stepped bar (indeterminate with `None`) |
| `spinner`, `skeleton`, `skeleton_text`, `skeleton_circle` | Loading indicators and placeholders |
| `badge`, `badged`, `chip` | Pills, notification badge on a corner, removable/selectable chips |
| `avatar`, `avatar_group` | Picture or initials, overlapping with "+N" |
| `banner` | Message inside the page (info, success, warning, error) |
| `card` | A surface with the theme's border, radius and corner marks; `card_style` styles other views the same way |
| `terminal` | Terminal window: header with title, colored lines that follow the newest, a cursor or a command line (`on_submit`) |
| `divider`, `vertical_divider` | Separators |
| `image`, `image_async`, `image_viewer`, `lightbox`, `carousel` | Images: loading, zoom and pan, dialog, slides |
| `svg`, `svg_icon`, `svg_dynamic` | SVG in its own colors / in the text color |
| `icon`, `icon_sized`, `icon_dynamic` | Built-in vector icons |
| `canvas` | Custom drawing that re-runs when signals change |

**Layout**

| View | |
|---|---|
| `row`, `column`, `spacer`, `wrap` | Flex, with wrapping |
| `grid`, `uniform_grid` | Tracks and spans / equal cells |
| `zstack`, `container`, `center`, `place` | Stacking, wrapping, alignment |
| `cursor_area(icon)` | Empty area that shows a mouse cursor (drag handles) |
| `scroll`, `split` | Scrolling viewport, draggable divider |
| `collapsible`, `accordion` | One section / at most one open section |

**Navigation and structure**

| View | |
|---|---|
| `tabs`, `dynamic_tabs`, `switcher` | Fixed tabs, closable tabs over a list, bare switcher |
| `sidebar`, `toolbar`, `status_bar` | App chrome; the sidebar collapses to icons, the toolbar overflows into "⋯" |
| `breadcrumbs`, `pagination`, `stepper`, `load_more` | Paths, pages, steps, "Load more" |
| `menu_bar`, `menu_button`, `.context_menu(…)` + `menu`, `menu_item` | Menus with submenus, shortcuts, check and radio items |
| `table` + `table_column` | Sorting, column widths, selection, row menu |
| `tree` | Items with lazy children |
| `timeline` | Events joined by a line |
| `virtual_list`, `reorderable_list` | Only visible rows built (100 000+); drag to reorder |

**Overlays and dialogs**

| View | |
|---|---|
| `modal`, `drawer`, `popover`, `window` | Dialog, side panel, anchored panel, extra window |
| `.tooltip(…)`, `toast` | Hover hint, message at the bottom of the window |
| `confirm`, `alert`, `prompt` | `.await`able dialogs |

Gestures and drag and drop (`on_tap`, `draggable`, `drop_target`, …) are in the
[gestures](crates/deltaui/examples/gestures.rs) and
[drag_and_drop](crates/deltaui/examples/drag_and_drop.rs) examples.

### SVG

```rust
const SAVE: &str = include_str!("icons/save.svg");   // parsed once, cached

button(row((svg_icon(SAVE), text("Save"))));          // icon in the text color
svg(include_str!("logo.svg")).height(32.0).alt("Logo"); // image in its own colors
icon_dynamic(move || if playing.get() { Icon::svg(PAUSE) } else { Icon::svg(PLAY) });
```

SVGs are parsed with `usvg` and drawn as vector paths (fills, strokes, dashes, gradients,
transforms, clip paths, group opacity), so they're sharp at any size and DPI, also on the
web. `svg_icon` gives `currentColor` and black (the SVG default) the current text color, so
icon sets like Lucide, Tabler or Material Symbols follow the theme, hover and disabled
states; other colors stay. `svg` keeps the colors (only `currentColor` follows the text).
SVGs with filters, masks, patterns, embedded images or blend modes are drawn into an image at
the window's real resolution, on the CPU with the same Vello renderer (no second rasterizer).
Filters are drawn when they are a chain of `feGaussianBlur`, `feDropShadow`, `feOffset` and
`feFlood`; other filter primitives are left out (the content is drawn unfiltered). Text in SVGs only renders with fonts installed on the system (convert
text to paths for icons).

All inputs bind two-way to a signal.

**Checkbox groups.** A checkbox can show a third state, a filled box, for "some but not all":

```rust
let toppings = [signal(true), signal(false), signal(false)];
checkbox_group(toppings, "All toppings")   // checked: all, box: some, empty: none; a click sets all
checkbox(toppings[0], "Cheese")
```

For groups that change, such as the items of a list, drive the box state yourself:
`checkbox(all_done, "All").indeterminate(move || some_done() && !all_done.get()).on_toggle(move |v| set_all(v))`.
Screen readers are told the box state as "mixed".

### Files, clipboard, passwords

```rust
spawn_local(async move {
    if let Some(file) = FileDialog::new().filter("Images", &["png", "jpg"]).open_file().await {
        let bytes = file.read().await?;            // same type as dropped files
    }
    FileDialog::new().file_name("report.csv").save(csv_bytes).await;  // web: a download
});

clipboard::write_text("copied");
let text = clipboard::read_text().await;
clipboard::write_image(ClipboardImage::from_png(&png).unwrap()); // RGBA inside, PNG outside
let image = clipboard::read_image().await;

password_input(password).placeholder("Password").on_submit(login);
```

Dialogs are the system's (XDG portal on Linux, native on Windows, the browser's picker on
the web) and don't block the UI.

**Built-in file picker.** The system's dialog isn't always there: no portal or `zenity`, or a
dialog that opens on a display you can't see (waypipe, remote sessions). deltaui then shows its
own picker inside the window, with places, a path field, a sortable list (several files can be
selected for `open_files`), type filters, hidden files, a name field, and an overwrite
question when saving. In the default mode, `FileDialogMode::Auto`:

- a system dialog that closes at once without a choice didn't open, so the built-in picker
  takes over;
- a system dialog that is still pending after 1.5 s gets a toast with a "Use built-in picker"
  button (the dialog may be somewhere you can't see);
- a dialog the person closed later is a cancel, as before.

The picker adapts to the window. Below 640 px of width (a phone) it is a sheet filling the window:
places become a row of chips, the list has one column with the size and date under each name, and
rows are larger. A tap opens a folder and picks a file (when one file is wanted), or toggles it
when several are; Save fills in the name and waits for the button. With the on-screen keyboard up
(the window under ~520 px tall) the sheet drops the title, the places and the filter to leave
room for the list. The wide layout keeps a fixed 800×540 panel (smaller if the window is).

`FileDialog::new().builtin()` uses the picker for one dialog, `set_file_dialog_mode(…)` or the
`DELTAUI_FILE_DIALOG=native|builtin|auto` environment variable change the default. On the web
the browser's picker is always used.

The clipboard talks to Wayland directly (text fields
paste from it too). Password fields draw dots themselves, block copying, and have a
show/hide button. Virtual lists, tables and trees show an overlay scrollbar.

### Forms, dropdowns, search, images

```rust
let form = Form::new();
field("Email", text_input(email))
    .required()
    .help("We'll never share it.")
    .validate(&form, move || validate::email(&email.get()));
button("Sign up").on_click(move || if form.submit() { sign_up() });   // shows all errors

dropdown(plan, [(Plan::Free, "Free"), (Plan::Pro, "Pro")]);          // or DropdownOption with icons
combobox(city, |typed| cities_matching(typed)).placeholder("City");  // suggestions while typing
search_field(query).on_search(run_search);                            // debounced, Escape clears

image_async(move || ImageSource::load(path.clone())).fit(Fit::Cover);
let img = ImageSource::decode(&png_bytes)?;                           // PNG, JPEG, WebP, GIF
```

Errors appear once a field was left, or for all fields after `submit()` (which focuses
the first invalid one). Dropdowns support arrow keys while closed and type-ahead; combobox
suggestions are navigated with the arrow keys while the text field keeps the focus.

Every input (text fields, checkbox, switch, slider, dropdown, date and number inputs, …) takes
a `Binding<T>`: a `Signal<T>`, a part of a larger value, or a getter and a setter. No second
signal and no effect that copies back:

```rust
text_input(item.lens(|i| i.name.clone(), |i, name| i.name = name));   // a field of a struct
text_input(Binding::new(                                               // a number edited as text
    move || amount.get().to_string(),
    move |t: String| if let Ok(n) = t.parse() { amount.set(n) },
));
```

### Navigation, dialogs, text, dates and more

```rust
toolbar()                                         // items that don't fit go into a menu
    .button(Icon::svg(SAVE), "Save", save)
    .toggle(Icon::svg(BOLD), "Bold", bold)
    .spacer()
    .view(segmented(layout, [(Layout::List, "List"), (Layout::Grid, "Grid")]));
sidebar(page).item(Page::Inbox, Icon::svg(INBOX), "Inbox").section("Labels").collapsed(narrow);
sidebar(page).item(..).collapse_below(700.0);     // icons only while the window is narrower
sidebar_routed(router::<Page>()).item(..);         // follows and drives the router, no signal
router::<Page>().back_or(&Page::Users);            // back, or to the list when opened from a link
status_bar((text("Ready"), spacer(), text("UTF-8")));
breadcrumbs(move || path(), open_folder);         // long paths collapse into "…"
pagination(page, || page_count);

if confirm("Delete 3 files?").danger().confirm_label("Delete").await { delete() }
let name = prompt("Rename").default_text("notes.md").await;   // Option<String>
alert("Done").await;

rich_text([span("Read the "), span("docs").link_url("https://docs.rs"), span(" or "), span("Ctrl+K").code()]);
markdown("## Notes\n\nSome **bold** text and a [link](https://example.com).");
link("Privacy", || open_url("https://example.com/privacy"));

date_picker(due).min(Date::today());              // Date/Time types, keyboard navigation
time_input(at);
range_slider(low, high, 0.0..=100.0).step(1.0);
tag_input(tags);                                  // Enter or comma adds, Backspace removes
wrap((chip("Open").on_click(..), chip("Closed")));
reorderable_list(tasks, |t| t.id, |t| text(t.title));   // drag or Alt+Up/Down
dynamic_tabs(move || docs.get(), |d| d.id, |d| d.title.clone(), editor, current)
    .on_close(close_doc).on_add(new_doc).on_reorder(move_doc);   // .compact(): a lower strip
text_input(query).on_submit(find_next).on_shift_enter(find_previous);
// With `on_reorder`, a dragged tab can also be dropped elsewhere:
canvas_area.drop_target(move |tab: DraggedTab<DocId>| open_beside(tab.key));
show(move || dragged::<DraggedTab<DocId>>().is_some(), drop_zones);   // only while one is
// And the way back: the strip takes other drags, and shows the tab they are held over.
tabs.on_drop_into_strip(move |view: DraggedView, index| open_tab_at(view.id, index));
table(rows).multi_selection(selected);            // Ctrl/Shift+click, Shift+arrows, Ctrl+A

banner(BannerKind::Warning, "You're offline.").action("Retry", retry).on_dismiss(hide);
accordion(open).section("Shipping", shipping).section("Payment", payment);
stepper(step, ["Account", "Profile", "Done"]);
drawer(menu_open, Edge::Left, sidebar_content);
```

### Color, avatars, progress, carousel and more

```rust
color_picker(color).alpha().swatches([rgb(239, 68, 68), rgb(34, 197, 94)]);  // Signal<Color>

avatar("Ada Lovelace").size(40.0).image(photo);   // initials until/unless there is a picture
avatar_group(["Ada", "Grace", "Linus", "Alan"], 3);   // overlapping, "+1" for the rest
badged(button("Inbox")).count(move || unread.get());  // or .dot(|| has_news)

skeleton().width(180.0);  skeleton_circle(44.0);  skeleton_text(3);   // loading placeholders
circular_progress(move || Some(0.42)).label();    // None spins
segmented_progress(move || done.get(), 5);        // five separate steps

timeline([
    TimelineItem::new("Order placed").time("09:12").kind(BannerKind::Success),
    TimelineItem::new("Shipped").detail("DHL 12345").icon(Icon::Check),
]);

carousel(photos.len(), move |i| image(move || photos[i].clone()))
    .height(240.0).autoplay(Duration::from_secs(5));  // arrows, dots, arrow keys
image_viewer(move || photo.get());                    // drag, pinch/Ctrl+wheel, double-click
lightbox(open, move || photo.get());                  // the viewer in a dialog
```

### Translations

```rust
// Catalogs: `key = value`, `{name}` placeholders, `key.one` / `key.other` for plurals.
i18n::add_catalog("de", include_str!("../i18n/de.txt"));
i18n::use_system_locale();                      // or i18n::set_locale("de")

text(t("welcome").arg("name", user));           // follows set_locale at runtime
text(move || t("files").count(n.get()).get());  // "1 Datei" / "1.234 Dateien"
i18n::format_number(1234.5, 2);                 // 1,234.5 / 1.234,5 / 1 234,5
i18n::format_money(123450, "EUR");              // €1,234.50 / 1.234,50 € (cents in, yen without)
i18n::parse_money("1.234,50 €", "EUR");         // Some(123450); parse_number reads plain numbers
i18n::format_date(date, DateStyle::Long);       // October 15, 2026 / 15. Oktober 2026
```

Lookups try the full locale (`de-AT`), the language (`de`), the fallback (English) and finally
show the key. The library's own texts (tooltips, dialog buttons, month and weekday names, …)
are built in for English, German, French and Spanish; override or extend them with
`add_catalog`. Plural rules cover the common languages (CLDR), `i18n::is_rtl()` tells right-to-left
languages. Layouts aren't mirrored for them: right-to-left layout is out of scope for 0.x
(roadmap decision D-6).

### Dropdowns with changing options

```rust
dropdown_dynamic(city, move || cities.get().into_iter()
    .map(|c| DropdownOption::new(c.id, c.name)).collect());
```

### Menus, tooltips and toasts

```rust
// Menus are built when they open; the same builder serves context menus, menu buttons
// and menu bars. Arrow keys, Home/End, Enter and Escape work everywhere.
let wrap = signal(true);
let sort = signal(Sort::Name);
file_row
    .context_menu(move || {
        menu()
            .item(menu_item("Rename").icon(Icon::svg(EDIT)).shortcut(Shortcut::key(NamedKey::F2)), rename)
            .item(menu_item("Delete").disabled(move || read_only.get()), delete)
            .separator()
            .check("Word wrap", wrap)
            .submenu("Sort by", move || {
                menu().radio("Name", sort, Sort::Name).radio("Size", sort, Sort::Size)
            })
    })
    .tooltip("Right-click for options");

menu_bar()
    .menu("File", || menu().item("Open…", open).item("Quit", quit))
    .menu("Edit", || menu().item("Undo", undo));

toast("Saved");
toast(Toast::new("3 files deleted").action("Undo", restore));
toast(Toast::error("Couldn't reach the server"));
```

Overlays never leave the window: they flip to the other side of their anchor or shift
inward. Context menus open on right click, long press (touch), the Menu key and
Shift+F10. Shortcut hints are only labels; register the shortcut with `on_shortcut`.

### Tabs, tables and trees

```rust
tabs(selected_tab)
    .tab(Tab::General, "General", general)   // built the first time it's shown, then kept
    .tab(Tab::Network, "Network", network);

table(move || files.get())
    .column(table_column("Name", |f: &File| text(f.name.clone())).sort_by_key(|f| f.name.clone()))
    .column(table_column("Size", |f: &File| text(size(f))).width(90.0).sort_by_key(|f| f.size))
    .selection(selected)                 // Signal<Option<File>>
    .on_activate(open)                   // double click or Enter
    .row_menu(|f| menu().item("Delete", move || delete(&f)));

tree(roots, |dir: &Entry| list(dir), |e: &Entry| text(e.name.clone()))
    .has_children(|e| e.is_dir)          // children are only listed when expanded
    .selection(selected_entry)
    .on_activate(open);
```

Tables and trees are virtualized (only visible rows exist), keep the selection by value
when data changes or is re-sorted, and scroll the focused row into view during keyboard
navigation. Column headers sort on click; dragging the gap next to a fixed-width column
resizes it.

### Windows

```rust
let settings_open = signal(false);
column((
    button("Settings…").on_click(move || settings_open.set(true)),
    window(
        settings_open,
        WindowOptions::new(move || format!("Settings – {}", user.get())).size(420.0, 320.0),
        move || settings_page(),      // shares signals with the surrounding component
    ),
))
```

- A window is open while its signal is `true`. The OS close button sets the signal to
  `false`, and `close_window()` closes the window it is called in.
- Titles can be reactive. A window also closes when the component that declares it is
  removed.
- Modals and popovers open in the window of the component that opens them. Theme changes
  apply to all windows.
- The web has no OS windows, so a window is shown there as a floating panel with a title
  bar.

`use_window()` returns a handle to the window the component lives in:

```rust
let win = use_window();
// Asked before the window closes (desktop). `false` keeps it open, such as to ask first.
win.on_close_request(move || !unsaved.get() || { ask_to_discard(); false });
text(move || format!("{:.0} × {:.0}", win.width(), win.height()))   // reactive
button("Compact").on_click(move || win.set_size(420.0, 300.0))
```

| Reactive state | Controls |
|---|---|
| `size()`, `width()`, `height()` (logical px) | `set_size`, `set_min_size`, `set_max_size` |
| `scale_factor()` | `set_position` (not on Wayland) |
| `is_focused()` | `set_maximized`, `minimize`, `focus` |
| `is_maximized()` | `set_resizable`, `set_title`, `close` |
| `is_fullscreen()` | `set_fullscreen`, `set_decorations`, `set_level`, `set_icon` |
| `position()` (`None` on Wayland and the web) | `start_drag`, `start_resize(edge)` (for own title bars and borders) |
| `monitor()` (the screen it is on) | |

`WindowOptions` also takes `.position(x, y)`, `.min_size`, `.max_size`, `.maximized(true)`,
`.fullscreen(true)`, `.decorations(false)`, `.icon(WindowIcon::from_png(..)?)`,
`.level(WindowLevel::AlwaysOnTop)` and `.modal(true)`. A modal window blocks the input of the
window that declares it and stays above it where the platform allows (Windows, macOS; X11 gets
a dialog). A window without decorations draws its own title bar: `window_drag_area(bar)` moves
the window when pressed and maximizes it on a double press. `monitors()` lists the screens.
`App` takes `.decorations`, `.fullscreen` and `.icon` for the main window, and
`.quit_on(QuitOn::LastWindowClosed)` keeps the app running while any window is open (by default
closing the main window quits). On the web and on phones these do nothing.
The window manager has the last word, and `size()` always reports the actual size. On
Wayland, tiled windows can't resize themselves. Hyprland marks *every* window as tiled
(floating ones too), so `set_size` has no effect there. Use Hyprland's own resize
dispatchers or window rules instead.

### Gestures and drag & drop

```rust
canvas_view
    .on_drag(move |d| offset.update(|o| *o += d.delta))          // start / move / end
    .on_pinch(move |p| zoom.update(|z| *z *= p.scale))           // 2 fingers, touchpad, Ctrl+wheel
    .on_tap(move |t| if t.count == 2 { reset() })
    .on_long_press(move |pos| show_menu(pos))

// Typed drag & drop inside the app:
row_view.draggable(move || item.id).drag_preview(move || text(item.title.clone()))
trash.drop_target(move |id: ItemId| delete(id)).drag_over(hovering)

// Files from the OS (file manager, desktop, browser):
on_file_drop(move |files| for f in files { spawn_local(async move { let bytes = f.read().await; }) });
text(move || if use_window().is_file_hovering() { "Release to drop" } else { "Drop files here" })
```

Dragging data *out* to other apps:

```rust
export_button
    .drag_out(move || DragData::file_contents("report.csv", "text/csv", csv()).with_text(summary()))
    .on_drag_out_end(|dropped| …)
// or DragData::file(path), DragData::text("…")
```

Drag-out works on Wayland (files as `text/uri-list`; in-memory contents are written to a
temp file) and in the browser (text everywhere; files as downloads in Chromium). On
Windows, macOS and X11 it isn't implemented yet.

When a child handles the pointer itself (a button, slider or text field), the gesture
belongs to that child. Dragging a slider inside a draggable card moves the slider, not the
card. File drops work on Wayland (we implement `wl_data_device` ourselves, since winit
doesn't), on Windows, macOS and X11 (through winit), and in the browser, where `path()`
is `None` and `read()` uses the File API.

### Node editor

A canvas of nodes with typed ports (feature `node-editor`). The graph lives in a `NodeGraph`, a
`Copy` handle around signals, so the rest of the app reads and changes it like any other state.

```rust
let graph = NodeGraph::new();
let number = graph.add_node(
    NodeSpec::new("Number").at(0.0, 0.0).output(Port::typed("value", 1)),
);
let add = graph.add_node(
    NodeSpec::new("Add")
        .at(260.0, 0.0)
        .input(Port::typed("A", 1))
        .input(Port::typed("B", 1))
        .output(Port::typed("sum", 1)),
);
graph.connect(PortRef::output(number, 0), PortRef::input(add, 0)).unwrap();

node_editor(graph)
    .height(520.0)
    .snap(8.0)
    .on_context(move |e| {
        graph.add_node(NodeSpec::new("Number").at(e.position.x, e.position.y));
    })
```

Ports connect when their types match (type 0 matches everything); the type also picks the color.
Drag a node to move it, drag from a port to connect (or pull on a connected input to pick the
connection up), drag on the canvas to select with a box, scroll to zoom (a touchpad pans, Ctrl or a
pinch zooms; two fingers pan and zoom on a touch screen). Delete, Ctrl+A, Ctrl+D, Ctrl+Z and the
arrow keys work on the selection. The editor draws the grid, a minimap and zoom buttons itself, and
nodes grow to fit their texts. `graph.undo()` and `redo()` go through what the user did;
`graph.arrange()` puts the nodes in columns along their connections. `.on_context(..)` reports right
clicks and long presses; wrap the editor in `.context_menu(..)` to open a menu there, and use
`.on_connection_dropped(..)` to offer nodes when a connection is let go on empty canvas. The
"Node editor" page of the gallery shows all of it.

For a viewer driven from code (a read-only graph that changes while the user looks at it):

- **Viewport:** `graph.fit()`, `fit_selection()`, `center_on(id)`, `zoom_by(f)`, `set_zoom(z)` and
  the tracked `graph.viewport()`. Commands given before the editor has a size apply after its
  first layout. When the editor is resized, the graph point in its middle stays there.
- **Change in place:** `graph.update_node(id, |spec| ..)` / `replace_node(id, spec)` keep the id,
  the selection and every connection whose ports still exist; `NodeGraph::connect_labeled(..)`
  and `set_connection_label(..)` put a text on a connection (drawn near its target, cut at 180
  units). `Port::multi()` makes an input take any number of connections.
- **Look:** `NodeSpec::line(text)` adds body lines between title bar and ports, and
  `NodeSpec::style(NodeStyle::new().border_style(BorderStyle::Dashed).dim(true).ring(color)..)`
  sets border, background, text color, dimming and a highlight ring.
- **Sizes:** `HEADER_HEIGHT`, `ROW_HEIGHT`, `BODY_TOP`, `BODY_BOTTOM`, `LINE_HEIGHT`,
  `MIN_NODE_WIDTH` are exported, `Node::h()` is known as soon as a node is added, and
  `graph.node_size(id)` includes the width the texts need once the editor has laid out.
- **Events:** `.on_click(..)` fires on every click on a node, also on one that is selected
  already; `.select_nodes_only()` keeps connections from being selected.
- **Tests:** `Harness::click_at(pos)` and `double_click_at(pos)` click inside self-drawn widgets
  like this one.

`NodeEditorView::auto_fit(true)` keeps the view fitted while nodes come and go, until the user pans
or zooms (`graph.fit()` or the fit button hands it back). `graph.arrange_with(Arrange::tree(
ArrangeDirection::TopToBottom))` lays out a tree without overlaps, with parents centered over their
children, using the measured node sizes. A connection's label sits in the gap next to its target
and is cut with an ellipsis if the gap is too small.

Work that a dialog starts (from its body, an effect or a click) belongs to the dialog and is
cancelled when it closes. For work that must outlive it, use `spawn_detached(future)`, or
`spawn_in(owner, future)` with an owner you captured earlier. Entries of menus and the actions of
toasts run in the component that opened them, so their work goes on after they closed.

### Trees, forms and scroll areas

- `tree_async(roots, |item| async { load_children(item).await }, label)` is a `tree` that fetches
  the children of an item the first time it is expanded (a "Loading…" row meanwhile; the result is
  kept). `.expanded(signal)` from outside loads as well.
- `scroll(content).max_height(400.0)` is as tall as its content up to 400 px and scrolls beyond
  that, e.g. in a dialog.
- `tag_input_with(tags, |typed| suggestions)` is `tag_input` with suggestions under the field.
- Feature `schema-form`: `schema_form(schema, value)` renders a JSON Schema as a form that edits
  `value` (a `serde_json::Value` signal): objects, arrays with add and remove, strings, numbers,
  booleans, enums, `oneOf`/`anyOf` variants, local `$ref`, `required`, `minimum`, `maxLength` and
  friends. `.errors(signal)` collects what is wrong (also for untouched fields) and
  `validate_schema(&schema, &value)` runs the same checks without a widget. Tuple arrays and
  objects without `properties` are edited as JSON text; `pattern` and `format` are not checked.
- Modifiers (`.style(..)`, `.flex(..)`, `.disabled(..)`, `.tooltip(..)`, `.accessible_name(..)`,
  `.context_menu(..)`, …) keep the type of the library's widgets, so their own methods work
  after them, in any order: `slider(v, 0.0..=1.0).style(..).step(0.1)`, and
  `fn muted(s: &'static str) -> TextView { text(s).style(..) }` can be chained with
  `.ellipsis()`. On other views (a component returning `impl View`, `show`) they return
  `Modified<V>`.

### Keyboard shortcuts

```rust
on_shortcut(Shortcut::cmd_or_ctrl("s"), move || save());      // Ctrl+S, or Cmd+S on macOS
on_shortcut(Shortcut::key(NamedKey::Escape), move || close());
```

Shortcuts belong to the component that registers them, and they only fire for keys that no
focused widget handled. For example, typing "s" in a text field doesn't trigger
`Shortcut::key("s")`.

### Testing

Enable the `testing` feature:

```rust
use deltaui::testing::Harness;

let mut h = Harness::new(counter);
h.click_text("+");
assert!(h.find_text("Count: 1").is_some());
h.render().save("counter.png")?;          // CPU rasterizer, no GPU needed
```

Any app can render a screenshot headlessly, which is useful for docs and CI:

```sh
DELTAUI_SCREENSHOT=out.png DELTAUI_SCRIPT="click:Inputs;input:0;type:Hi;enter" \
  cargo run -p gallery --features testing
```

### Debug overlay

With the `debug-overlay` feature, F12 lays an overlay over the app (Shift+F12 in the browser,
`?debug-overlay` in the URL, `DELTAUI_DEBUG_OVERLAY=1` on the desktop, or
`deltaui::debug::set_overlay(true)`): the box of every node, colored by depth; a magenta flash
where a node's drawing was built anew (one that flashes on every frame redraws more than it
changes); the node under the pointer with its content box, role, state, text, style layers and
ancestors; and per-frame counters for layout passes, drawings built, effects and memos run, and
the reactive nodes alive (`deltaui_reactive::stats()`).

```sh
cargo run -p gallery --features debug-overlay
```

### Performance

- **Where did the time go?** `DELTAUI_FRAME_STATS=1 cargo run -p gallery` prints once per second
  how many redraws, wheel events and pointer moves the event loop handled, and how long they
  took (in total and the slowest one). Lag with few redraws means the event handlers are slow;
  lag with many redraws means building or drawing the scene is.
- **How fast is it right now?** `deltaui::frames_painted()` counts the frames the window has
  drawn. Windows only redraw when something changed, so sampling it at a fixed rate gives the
  frame rate while the UI is busy and no change while it is idle. The gallery's sidebar has an
  FPS switch built on it.
- **Timings without a window.** `crates/gallery/tests/perf.rs` measures interactions on the real
  gallery with the test harness: `cargo test --release -p gallery --features testing --test perf
  -- --nocapture`. Dependencies are compiled with optimizations even in dev builds, but your own
  code is not, so dev numbers are two to four times higher.
- **Measure on every platform, compare over time.** `scripts/perf.py run headless|desktop|web|android`
  stores one result format (`perf/results/`), `perf.py compare` holds a run against the committed
  baseline in `perf/baselines/` and flags regressions. See `docs/performance.md`.
- **A page that is hard to keep fast.** The gallery's "Benchmark" page, behind the `bench`
  feature (`cargo run --release -p gallery --features bench`, `trunk serve --features bench`,
  `android/build.sh --bench`), is a dense dashboard: KPI tiles with sparklines, a chart of
  4800 points, a virtual list of up to 100 000 rich rows with search and sort, a 20 000-row
  table, a deep tree, a heat map of up to 3000 reactive cells and an event log, all fed by live
  data at a chosen rate. `DELTAUI_PAGE=bench` starts on it (with `scripts/bench-desktop.py bench`
  the live data is on), and `tests/bench_page.rs` times it headlessly (`--features
  testing,bench`).
- **Build profiles for your app.** Vello and Parley are far too slow without optimizations, and a
  release build gains from whole-program optimization (about 15% smaller and faster in the
  gallery). Put this in your app's `Cargo.toml`:

  ```toml
  # Dev builds: dependencies optimized (your own crate stays debuggable), without their debug info.
  [profile.dev.package."*"]
  opt-level = 2
  debug = false

  # Release builds (an Android APK is one): whole-program optimization.
  [profile.release]
  lto = "fat"
  codegen-units = 1
  # Keep panic = "unwind" (the default): the Android glue catches panics instead of aborting.
  ```

  For the browser use a size-optimized profile as described below.
- **Expensive work on high-rate input.** Mice send hundreds of moves per second but frames are
  drawn about 60 times per second. Do the expensive part of a drag once per frame (record the
  latest position in the pointer handler and apply it in the widget's `on_anim_frame`), like the
  list scrollbar does.
- **Styles.** A style with state variants (`hovered { … }`, `focused { … }`) lives in a shared
  property stack. Many distinct stacks make theme changes slower, and a style that is different on
  every change (a color while dragging) is cheaper without variants.
- Layout runs (through Taffy) only for the subtrees whose size inputs changed, and every node
  keeps its drawn scene until a signal it reads fires, so a frame after a small update
  re-records only the changed nodes.

### Saving state

`persisted` is a signal that starts with the value it had last time; `persist` binds an existing
signal. Values are saved shortly after they change, and again when the app goes to the background
or exits, so even a process that Android kills in the background loses nothing.

```rust
let name = persisted("name", String::from("Ada"));   // String, bool, numbers, Option<T>, …
let tab = signal(0usize);
persist("tab", tab);
```

Your own types implement `Persist` (`encode` to text, `decode` back; a value that no longer
decodes is ignored). Storage: a file named after the app's title in `$XDG_STATE_HOME` (Linux),
`%APPDATA%` (Windows), Application Support (macOS) or the app's internal storage (Android), and
`localStorage` on the web. The gallery keeps the page you were on and the counter this way.

## Platforms

Linux on Wayland, Android and the web are the main targets; Windows comes next, X11 and macOS
after it. What has been run where (✅ verified, ◐ implemented but not exercised, △ partial,
✗ missing, ? unknown):

| | Linux (Wayland) | Android | Web | Windows | Linux (X11) | macOS |
|---|---|---|---|---|---|---|
| Last run | 2026-11 (Hyprland) | 2026-11 (OnePlus 9 Pro, Android 14) | 2026-11 (headless Chromium) | 2026-11 (MinGW build under Wine) | 2026-11 (Xwayland) | never |
| Runs and draws | ✅ | ✅ | ✅ | ✅ under Wine with the CPU renderer or Vulkan; the default (DX12) path panics there | ✅ | ? |
| GPU renderer | ✅ Vello (`vello_gpu`) on wgpu | ✅ Vulkan | ✅ WebGPU, ◐ WebGL2 | ◐ | ✅ | ? |
| CPU renderer | ✅ | ◐ | ✅ | ✅ | ✅ | ? |
| Falls back when the GPU fails | △ only when no adapter is found | △ | ✅ | △ | △ | ? |
| Idle without CPU use | ✅ | ✅ | ◐ | ◐ | ✅ | ? |
| Pointer, touch, wheel | ◐ | ✅ touch, fling | ◐ | ◐ | ◐ | ? |
| Text input | ◐ | ✅ typing, autocorrect | ◐ hidden textarea | ◐ | ◐ | ? |
| IME composition | △ underlined, candidate window not placed | △ underline not seen on the phone | △ candidate window at the page corner | △ | ? | ? |
| Clipboard (text) | ◐ | ◐ | ◐ | ◐ | ◐ | ◐ |
| Clipboard (images) | ◐ data-control (not GNOME) | ✗ in the app only | ◐ | ◐ | ◐ | ◐ |
| Notifications | ◐ freedesktop service | ✅ | ◐ Notification API | ✗ | ◐ freedesktop service | ✗ |
| Dark mode, accent, contrast, reduced motion, text scale | ◐ settings portal (read on Hyprland) | ◐ dark, text scale | ◐ dark, contrast, reduced motion | ◐ dark | ◐ settings portal | ◐ dark |
| File drop / drag out | ◐ / ◐ (own data device) | ◐ share intents / ✗ | ◐ / ◐ | ◐ / ✗ | ◐ / ✗ | ◐ / ✗ |
| Several windows | ◐ | ✗ | ✗ | ◐ | ◐ | ◐ |
| Screen reader | ◐ AT-SPI | ◐ TalkBack | ◐ ARIA mirror | ◐ | ◐ | ◐ |
| Automated tests | ✅ headless suite | ✗ | ✗ | ✗ | ✗ | ✗ |
| CI | fmt, clippy, tests | clippy (manual / cron) | clippy | clippy (MinGW) | – | – |

Blurred transparent windows use the Windows 11 acrylic backdrop on Windows, KDE's blur on
Plasma, `backdrop-filter` on the web. On X11 the Wayland-only parts (file drops through our own
data device, `wl-clipboard-rs`) step aside when there is no Wayland connection.

**Android.** The app is a `cdylib` with an `android_main` entry point, packaged with Gradle
around `GameActivity` (AndroidX `games-activity` 4.4.0), which gives a real soft keyboard. The
app's activity extends `dev.hibas.deltaui.DeltauiActivity` (`crates/deltaui/android/java`, added to
the Gradle `sourceSets`), a `GameActivity` that can also show the system's document pickers:

```rust
#[unsafe(no_mangle)]
fn android_main(app: deltaui::android::AndroidApp) {
    deltaui::android::init(app);
    deltaui::App::new("My app").run(my_app).unwrap();
}
```

Screen readers: the node tree is exposed through AccessKit (`a11y.rs`): roles, names, checked / selected / expanded state, values, bounds, focus, and the Click, Focus, scroll and set-value actions. Sliders, number inputs and progress bars give their number, range and step (Increment and Decrement step them); text fields give their caret and selection and take SetTextSelection; toasts, field errors and `text(..).live()` are live regions. `low_level::accessibility_node(id)` shows what a screen reader gets for a node, and the gallery's Accessibility page shows it under each widget. TalkBack works through AccessKit's Android adapter (`accesskit_winit` with its `accesskit_android` feature, patched in our `accesskit` fork  so a Java exception while sending events can't abort the app). The widget tree is exposed as it is on the desktop (roles, names, checked / selected state, values); icon-only buttons take a name with `button(icon(..)).label("Close")`, any other view with `.accessible_name(..)` (a switch next to its caption) (the library's own close, clear, previous / next buttons have one); `field(label, control)` and `labelled(label, control)` make the label the control's name.

Notifications: `request_notification_permission().await` (the system prompt on Android 13+, the manifest declares `POST_NOTIFICATIONS`), then `notify(Notification::new("Title").body("Text").id(1))` shows a system notification that brings the app back when tapped; `cancel_notification(id)` removes it. On the Linux desktop notifications go to the freedesktop notification service (no permission needed; `notifications_allowed()` tells whether one runs), in browsers through the Notification API (`request_notification_permission()` from a click shows the browser's prompt). Windows and macOS return `Error::Unsupported` for now. In the test harness notifications never reach the system: `Harness::notifications()` lists them.

Sharing: `on_incoming(|content| ..)` receives what other apps send (`Incoming::Text`, `Url` or `Files`, the files readable like dropped ones) from Android's share sheet and "open with"; content that arrives before the first handler exists (the app was started by the share) is delivered to it when it registers. The app declares what it accepts as `intent-filter`s in its manifest (the gallery takes any shared text, link or file, and plain text files to open); `DeltauiActivity` collects the intents, `launchMode="singleTask"` makes a running app receive them.

Touch gestures: dragging a finger scrolls with a fling; `scroll(..).pull_to_refresh(on_refresh, refreshing)` adds pull-to-refresh (rubber band, spinner, the callback past 72px; the spinner stays while `refreshing()` is true); an open `drawer` follows a finger dragged toward its edge, and `drawer(..).swipe_open()` opens it by a swipe from the screen edge (on Android the activity asks the system to leave a strip of that edge, 200dp tall in the middle, out of its Back gesture).

System settings: `follow_system_theme()` switches between `Theme::dark()` and `Theme::light()` with the system's dark mode (winit's theme on the desktop, the activity's `Configuration` on Android, `prefers-color-scheme` on the web; it does nothing where the platform doesn't say), and `follow_system_font_scale()` scales the theme's font size by Android's font size setting. `prefers_dark()` and `font_scale()` are the underlying signals. On the Linux desktop they come from the XDG settings portal, with the accent color (`accent_color()`, applied by `follow_system_accent()` through `Theme::with_accent`), high contrast (`prefers_high_contrast()`), reduced motion (`reduced_motion()`) and GNOME's text scaling factor, followed while the app runs; browsers report dark mode, `prefers-contrast` and `prefers-reduced-motion`. `haptic(Haptic::LongPress | Toggle)` vibrates on Android (long presses in text fields, context menus and gestures and switches, checkboxes and radio buttons do it by themselves) and does nothing elsewhere. The gallery follows the system and works in landscape (the layouts react to the window size; the activity handles rotation itself, so nothing is rebuilt).

The gallery is laid out for phones too: below ~520px its pages stack their cards, cap fixed widths to the room, and wrap text and button rows (`wrap(gap: ..)`); a test (`crates/gallery/tests/mobile.rs`) opens every page at 320, 360 and 412px and fails if anything reaches past the right edge.

**Rendering performance.** Frames are drawn with Vello's sparse-strips GPU renderer (`vello_gpu`, formerly Vello Hybrid: the CPU prepares the paths, the GPU only composites them) instead of full Vello, whose compute shaders took 23 ms of GPU time per frame at the phone's 1440x3216 (Adreno 660): scrolling a long list went from 28 to a locked 60 fps, and with the refresh rate request below to 117 fps on a 120 Hz panel. The CPU no longer waits for the GPU after every frame, so preparing frame N+1 overlaps with drawing frame N. Text is drawn from a glyph cache: each glyph is rasterized once (with the same hinting) and drawn as a tinted image rectangle, which took the CPU time per frame of a scrolling text list from 5.5 to 4.0 ms . Clips are pushed lazily (a draw that is off-screen is skipped, one inside its clip is drawn without it): on the phone this took the encode time of the long list from 4.0 to 2.6 ms per frame together with a faster hasher (`DELTAUI_LAZY_CLIPS=off` to compare). Box and text shadows are blurred on the GPU as on the CPU. On Android the activity asks for the display's highest refresh rate only while something moves (a burst of redraws; `refresh.rs`) and for no preference otherwise, so an idle app lets the panel drop to 60 Hz (`Surface.setFrameRate` and the window's `preferredRefreshRate`: some vendors cap apps they don't know at 60 Hz, and the panel then stays there). `scripts/bench-desktop.py` benchmarks the gallery on a desktop: every page, with forced redraws (`DELTAUI_BENCH=<seconds>`, `DELTAUI_PAGE=<page>`; no real input), and prints frames per second, time per phase and CPU time per frame. On a 240 Hz display every page runs at the display's rate with 0.6-2 ms of work per frame. On a tiling compositor the window gets its own size; `--hypr-workspace N --size WxH` (Hyprland 0.56 and later) opens it floating at that size on a workspace (nothing else changes). At 2560x1440 and 3840x2160 every page still holds a 144 Hz display with 1.2-3.4 ms of work per frame. `DELTAUI_FRAME_STATS=1` prints once a second where a frame went (building the scene, rendering it, the gap between frames, and which renderer and adapter draw); for an Android build set it when building: `DELTAUI_FRAME_STATS=1 android/build.sh --release --install`, and read it in logcat. An app chooses the renderer with `App::renderer(Renderer::Cpu)` (a "software rendering" setting) and turns off vsync with `App::vsync(false)`; `DELTAUI_RENDERER=cpu|gpu` and `DELTAUI_NOVSYNC=1` override both.

**Release builds.** `android/build.sh --release` builds an optimized APK (whole-program LTO; the Java side is shrunk and obfuscated by R8, deltaui's rules are in `crates/deltaui/android/proguard-rules.pro`, the gallery's own in `android/app/proguard-rules.pro`; resources are shrunk), `--aab` a bundle for Google Play, `--abis arm64-v8a,x86_64` picks the CPU architectures (x86_64 is for emulators). Version code and name come from the commit count and the gallery crate's version. Signing uses a key from the environment, never from the repository: create one with `android/make-keystore.sh` (once, and keep it: an app can only be updated with the key it was published with), then `DELTAUI_KEYSTORE=... DELTAUI_KEYSTORE_PASSWORD=... android/build.sh --release`; without a keystore the release is signed with the debug key. The app has an adaptive launcher icon (also themed), a flat notification icon, the system splash screen in the app's background color, and no backups (`allowBackup` off, with data extraction rules for Android 12+). `gradle lintRelease` (Android Lint, in `android/`) runs clean. Tested on a phone (Android 14, arm64) and on an Android 15 emulator (x86_64): from Android 15 on the app draws behind the system bars, so their icons follow the theme's brightness (dark icons on a light app). A release APK is about 21 MB for arm64 (the native library is stored uncompressed and page-aligned, which Play compresses on delivery).

`android/build.sh [--release] [--install]` builds the gallery as an APK and installs it on a
connected device (needs the Android SDK + NDK, JDK 21 and Gradle; see the script's header). What
works: rendering, touch (including scrolling by dragging, with fling), the soft keyboard (composition and deletion through GameActivity and DeltaUI’s input connection), the Back button (it acts as Escape, so it closes a drawer, dialog or popup first and only then moves the app to the background), going to the background and back (the process keeps its state while Android lets it live), the system clipboard (`clipboard::write_text` / `read_text` use Android's `ClipboardManager`), touch text selection (a tap shows a drop handle under the caret: drag it to move the caret, tap it for Paste / Select all; a long press or double tap selects a word, with draggable handles and a Cut / Copy / Paste / Select all toolbar that keeps the keyboard open; the same in password fields, which only offer Paste and Select all; `text(..).selectable()` makes a label selectable and copyable, with the mouse and by touch; multi-line fields get an Enter key that inserts a newline; the keyboard gets the text before the caret as context, so predictions and autocorrect use what is already in the field), the system's file dialogs (`FileDialog::open_file(s)` and `save(bytes)` use Android's document picker, so files from any app's storage can be opened and written; folder choice and `save_file` use the built-in picker), system-bar insets (the root keeps content out of them,
`use_window().safe_area()` reports them, drawers respect them) and the built-in file picker.
The build defaults to arm64 and also supports x86_64. The gallery switches to a drawer layout below 700 px, and its pages fit down to
320 px (`crates/gallery/tests/phone_dump.rs` renders every page at phone width to look at).

**GPU rendering on the web.** On by default: `deltaui`'s `web-gpu` feature is a default feature, so
every web build draws the canvas with `vello_gpu`
on WebGPU, or on WebGL2 where WebGPU is missing (the `web-webgl` feature), with the CPU rasterizer
as the fallback when neither is available. `default-features = false` leaves the GPU out, see
"Size of the web build" for what each part costs. `?gpu=webgpu`,
`?gpu=webgl` or `?gpu=off` in the URL picks one, and `?deltaui-bench` repaints every frame and
logs the cost per frame to the console. On a 240 Hz display the gallery ran at about 30 FPS
with the CPU rasterizer and 140-170 FPS with the GPU, in Chrome and Firefox. The gallery also opens the page named in the URL (`#canvas`).
Measured in headless Chromium on a Radeon RX 7900 XTX, repainting the Visuals page every frame
(main-thread time per frame):

| Canvas size | CPU rasterizer | WebGL2 | WebGPU |
|---|---|---|---|
| 1280 × 800 | 6.2 ms | 4.5 ms | 4.7 ms |
| 3840 × 2160 | 18.2 ms | 6.0 ms | 6.2 ms |

With the glyph cache, lazy clips and scene reuse the Visuals page costs 3.0 ms (WebGL2) and 3.1 ms
(WebGPU) of main-thread time at 1280 × 800, with 18.5 ms / 6-9 ms of GPU time per frame (headless,
software-timed). The output matches the CPU rasterizer: WebGPU differs from it in 84 pixels of
the Visuals page (text edges), WebGL only where animations ran at different moments (carousel
slide, progress percentage). `scripts/web-check.py` drives the build in headless Chromium (clicks, screenshot, console);
note that headless WebGPU screenshots only show a new frame after the layout changed (`--resize`).
Input,
resizing and page zoom work in Chrome, Firefox, Vivaldi and Safari. If the browser takes the GPU
away (a lost WebGL context or WebGPU device), the CPU rasterizer draws at once, so the page never
goes blank, and the GPU is started again on a fresh canvas after 0.25, 1, 3, 10 and 30 seconds
(after that, or if the first start fails, the CPU keeps drawing); `scripts/web-check.py
--init-script` can capture the device to destroy it in a test. Not checked yet: transparent
canvases.

**Size of the web build.** Build for deployment with `trunk build --release --cargo-profile web`
(in `crates/gallery`). The `web` profile in the workspace `Cargo.toml` optimizes for size
(`opt-level = "z"`) but keeps the rasterizer crates at `opt-level = 3`, because they run every
frame; `trunk` then runs `wasm-opt -Oz`. A plain `--release` build is about 50% larger (11.7 MB)
and the Android and desktop builds are not affected. **Build your app for the browser with
WebAssembly SIMD** (`RUSTFLAGS="-C target-feature=+simd128"`, or `rustflags` for
`wasm32-unknown-unknown` in `.cargo/config.toml`, as `crates/gallery/.cargo/config.toml` does):
the rasterizer's coverage code is written with SIMD and runs scalar without it, which made the
benchmark page 40-70% slower and the wasm 5% larger. Every current browser supports it (Chrome
91, Firefox 89, Safari 16.4); an older one can't load the wasm. Serve the `.wasm` compressed (brotli is about
25% smaller than gzip). The gallery, with its default features:

| Features of `deltaui` | wasm | gzip | brotli |
|---|---|---|---|
| default (`web-gpu`, `web-webgl`, `web-bold-font`, image codecs) | 7.6 MB | 3.0 MB | 2.2 MB |
| without `image-jpeg`, `image-webp`, `image-gif` | 7.4 MB | 3.0 MB | 2.2 MB |
| without `web-webgl` (WebGPU only) | 6.0 MB | 2.4 MB | 1.8 MB |
| without `web-webgl` and the image codecs | 5.8 MB | 2.4 MB | 1.8 MB |
| without `web-gpu` (CPU rasterizer only) | 5.5 MB | 2.3 MB | 1.7 MB |

An app sets them in its own `Cargo.toml`:
`deltaui = { version = "…", default-features = false, features = ["web-gpu", "web-bold-font"] }`.
`web-webgl` is the expensive one (1.6 MB: wgpu's GL backend and naga's GLSL writer), and the only
cost of leaving it out is that browsers without WebGPU (older Firefox and Safari) draw with the
CPU rasterizer. WebGPU itself costs only about 0.3 MB. PNG always works; JPEG, WebP and GIF are
the `image-*` features (`ImageSource::decode` returns an error for a format that is left out).
Where the 7.25 MB of the default build come from (`scripts/wasm-size.py` prints this; needs
`cargo install twiggy`):

| | Size | |
|---|---|---|
| deltaui, the gallery, reactive | 1.1 MB | the widgets alone are 0.4 MB, the gallery's pages 0.2 MB |
| text (parley, harfrust, skrifa, fonts) | 0.9 MB | shaping and font parsing, needed for any text |
| SVG (usvg) | 0.34 MB | parsing, and text in SVGs as paths; the icons are SVGs, so it is always in. Drawing is Vello's |
| wgpu, vello_gpu | 0.6 MB | the GPU renderer |
| naga | 0.5 MB | WGSL parser, GLSL writer for WebGL |
| core, alloc, std, hashbrown | 0.6 MB | |
| image codecs | 0.3 MB | `png`, `zune-jpeg`, `image-webp` |
| vello_cpu, kurbo | 0.3 MB | the CPU rasterizer |
| data (fonts 0.33 MB, shaders, tables) | 1.5 MB | not attributed to a crate |

Function sizes are what remains after inlining, so the numbers are for orientation, not exact.

**Page zoom.** The browser's zoom (Ctrl +, Ctrl −, Ctrl 0, Ctrl+wheel, pinch) changes the page's
device pixel ratio, and the canvas follows it: the app is laid out in the new, smaller or
larger, number of logical pixels and drawn at the device resolution. The browser's own keys
(zoom, reload, F5, developer tools) are not swallowed by the app. A Ctrl+wheel only goes to the
app when a widget uses it (a zoomable image or canvas); anywhere else it zooms the page.
`scripts/web-check.py --zoom 1.35` checks a page at a zoom level in headless Chromium.

On the web only bundled fonts exist (Roboto is built in). Add more with
`App::font(include_bytes!("…"))`. Registered fonts also act as fallback for missing
glyphs (symbols, CJK, emoji).

**Which fonts you get.** Text uses the system's fonts on the desktop and Android; only Roboto
(Regular, and Bold on the web) is bundled, for the web and as the default. Roboto has no
arrows or triangles (`◀ ▶ ▸ ▾ ← →` show as boxes unless a system font or a registered font
covers them; `› …` and the usual punctuation work), and no monospace face. `Span::code()` asks
for the generic monospace family: the system's monospace font on the desktop, and proportional
Roboto where there is none (the web, and the headless `Harness`, which has no system fonts).
So for text that must line up (a hex dump) or that must look the same everywhere, bundle fonts:

```rust
App::new(..)
    .monospace_font(include_bytes!("DejaVuSansMono.ttf"))   // used by .code(), ahead of the system's
    .font(include_bytes!("DejaVuSans.ttf"))                 // arrows and triangles, as glyph fallback
```

In a test, `harness.register_monospace_font(..)` and `harness.register_font(..)` do the same.
Any registered font fills in glyphs other fonts lack, so one font with arrows and triangles
fixes the boxes everywhere.

### Custom widgets

A view is anything that builds an `Element`, a node of the tree. The tree is in
`deltaui::low_level`, which changes with the internals and is less stable than the rest:
`with_tree(|t| t.new_custom(Custom { measure, draw, inherit }))` makes a leaf that reports its
own size and draws itself, `t.set_on_click`, `t.handlers_mut(node)` and the other setters
attach behavior, and `Element::new(node)` makes it a view. `canvas(|painter, size| ..)` covers
the common case of custom drawing; see the `custom_widget` example.

Most apps don't need the tree: `.clip()` cuts off what a view draws outside its box, and
`.node_ref(&r)` with a `NodeRef` tells where a view is (`r.rect()`, in window coordinates).

## Known gaps

- Screen readers: a test with a real screen reader (Orca, TalkBack, NVDA) is missing; text runs carry no per-character positions yet, so a screen reader's caret highlight covers the whole line.
- Browsers and the Linux settings portal report reduced motion. On Android an app can set `set_reduced_motion` explicitly.
- Drag out of the app into the OS works on Wayland and the web; Windows (OLE), macOS and X11 are missing.
- Android has no touch-specific styling preset.
- Background blur on Windows (acrylic) and in the browser (`backdrop-filter`) is compiled but not visually checked; the web canvas cannot be transparent yet.
- The desktop GPU window is only tested by hand; the automated tests use the headless harness.

## Workspace

| Crate | |
|---|---|
| `crates/reactive` | `deltaui_reactive`: signals, stores, executor. No GUI dependency. |
| `crates/macros` | `#[derive(Store)]` |
| `crates/deltaui` | Node tree, layout, text, views, styles, themes, desktop/web/Android hosts, test harness |
| `crates/gallery` | Showcase app (desktop + web) |

`scripts/screenshots.sh` regenerates the screenshots above.

More documentation: the book in [`docs/book`](docs/book/src/SUMMARY.md) (a guide through the
concepts, widgets and platforms; `mdbook
serve docs/book` shows it as a site), [`docs/theming.md`](docs/theming.md) (themes, styles, writing a theme),
[`docs/forks.md`](docs/forks.md) (the Vello fork and how it is released),
[`docs/ci.md`](docs/ci.md) (Woodpecker pipelines and running the same checks locally),
[`docs/performance.md`](docs/performance.md) (measuring and comparing performance, the HTML parity runs),
[`docs/conventions.md`](docs/conventions.md) (API conventions).
