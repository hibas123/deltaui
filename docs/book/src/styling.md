# Styling, themes and text

## Styles

A style is a closure over a `Style` value. It is typed: `padding`, `background`, `border`,
`radius`, `shadow`, `width`, `height`, `gap`, `color` and the rest are methods, and the state
variants (`when_hovered`, `when_pressed`, `when_focused`, `when_disabled`) take a closure of their
own.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let save = button("Save").style(|s| {
    s.background(theme().accent)
        .color(theme().on_accent)          // labels inside inherit the text color
        .radius(8.0)
        .when_hovered(|s| s.background(theme().accent_hover))
        .when_pressed(|s| s.background(theme().accent_active))
        .when_disabled(|s| s.background(theme().control_disabled))
});
# }
```

To show a hint elsewhere when a button is hovered or focused, bind each state to a
signal. `bind_hovered` includes the view's children. `bind_focused` tracks the view
itself. Use `bind_focus_within` to include descendants, for example to highlight a
group while editing any of its fields.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let over = signal(false);
let focused = signal(false);
let actions = row((
    button("Save").bind_hovered(over).bind_focused(focused),
    text(move || if over.get() || focused.get() { "Ctrl+S" } else { "" }),
));
# }
```

A style that reads signals is reactive. It is applied again when they change.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let selected = signal(false);
let row = text("Inbox").style(move |s| {
    s.padding(8.0).when(selected.get(), |s| s.background(theme().control_active))
});
# }
```

In `ui!` the same is written as a `style { .. }` block:

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let selected = signal(false);
let row = ui! {
    text("Inbox", style: {
        padding: 8.0,
        hovered { background: theme().control_hover },
        when(selected.get()) { background: theme().control_active },
    })
};
# }
```

Gradients, borders per side, margins, height limits, aspect ratio and absolute placement are
styles too:

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let header = container(text("Inbox")).style(|s| {
    s.linear_gradient(90.0, [hex(0x6366f1), hex(0xec4899)])
        .border_each(0.0, 0.0, 1.0, 0.0, theme().border)
        .margin_xy(0.0, 8.0)
});
let video = container(empty()).style(|s| s.fill_width().aspect_ratio(16.0 / 9.0).max_height(360.0));
let card = column((
    text("Photo"),
    text("New").style(|s| s.absolute(Inset::new().top(8.0).right(8.0))),
));
# }
```

## Motion

State changes move instead of snapping. Styles with hover, press or focus states fade between
them over the theme's `motion.state` (120 ms). Other changes move when the style asks for a
`transition`, and `enter` and `exit` give the looks a node comes in from and goes out to (a
removed node stays painted where it was until it gets there). Colors, opacity, the transform,
the corner radius and the shadow move; sizes snap, `motion_tween` animates them.

```rust,no_run
# use deltaui::prelude::*;
# use deltaui::motion_tween;
# fn main() {
let selected = signal(false);
let open = signal(false);
let row = text("Inbox").style(move |s| {
    s.background(if selected.get() { theme().accent } else { theme().surface })
        .transition(theme().motion.state)
});
let saved = card(text("Saved")).style(|s| {
    s.enter(|s| s.opacity(0.0).translate(0.0, 8.0)).exit(|s| s.opacity(0.0))
});
let width = motion_tween(|| theme().motion.movement, move || if open.get() { 240.0 } else { 0.0 });
let panel = container(empty()).style(move |s| s.width(width.get()));
# }
```

With `reduced_motion()` on (the browser's setting, `DELTAUI_REDUCED_MOTION=1` or
`set_reduced_motion(true)`) everything snaps.

## Themes

A `Theme` holds the design tokens: colors, the base radius, text size and spacing, shadows, the
shape of corners and borders, and a style per widget. `Theme::dark()`, `Theme::light()` and
`Theme::cybercore()` are built in. A theme sets only what differs from another:

```rust,no_run
# use deltaui::prelude::*;
# fn app() -> impl View { text("") }
# fn main() {
let theme = Theme { accent: rgb(220, 38, 38), ..Theme::dark() };
App::new("Red").theme(theme).run(app).unwrap();
# }
```

`set_theme(..)` switches the theme at run time; every widget and every style that read `theme()`
follows. `follow_system_theme()` switches between dark and light with the system.

- `font_size` is the base text size. `text(..).font_small()`, `.font_xsmall()` and
  `.font_large()` follow it.
- `spacing` is the density: the padding of buttons, inputs and badges and the default gaps scale
  with it. `space(8.0)` gives a size that follows it in your own styles.
- The gallery's "Theme editor" page edits every token live, and `theme().to_rust()` prints the
  result as code.

The full model (what a theme can change, how it stacks with `.style(..)`, writing your own) is in
`docs/theming.md` in the repository.

## Text

`text` takes a string, a closure or a translation. Labels wrap at the width they get; `.ellipsis()`
cuts a label to one line with "…", `.max_lines(n)` after `n` lines, and `.align(..)` aligns its
lines.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let title = text("A long title that may not fit").bold().ellipsis();
let summary = text("A summary of several lines …").max_lines(3).align(TextAlign::Justify);
let code = text("let x = 1;").mono();
# }
```

`rich_text` mixes styles in one paragraph, `markdown` renders simple Markdown, and both can be
made selectable:

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let note = rich_text([
    span("Read the "),
    span("docs").link_url("https://docs.rs"),
    span(" or press "),
    span("Ctrl+K").code(),
]);
let readme = markdown("## Notes\n\nSome **bold** text and a [link](https://example.com).");
# }
```

## Fonts

Text uses the system's fonts on the desktop and Android; Roboto is bundled for the web and as
the default. Register more fonts on the app, by bytes; they also fill in glyphs other fonts lack:

```rust,no_run
# use deltaui::prelude::*;
# fn app() -> impl View { text("") }
# fn main() {
# let mono: &'static [u8] = &[];
# let symbols: &'static [u8] = &[];
App::new("Fonts")
    .monospace_font(mono)    // used by `.mono()` and `.code()`
    .font(symbols)           // arrows, triangles, CJK: anything Roboto lacks
    .run(app)
    .unwrap();
# }
```

`family("Name")` on a label or text field picks a family by name, also a name read at run time.

## Translations

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let user = signal(String::from("Ada"));
let n = signal(3_u32);
i18n::add_catalog("de", "welcome = Willkommen, {name}!\nfiles.one = {count} Datei\nfiles.other = {count} Dateien");
i18n::use_system_locale();
let greeting = text(t("welcome").arg("name", user));
let count = text(move || t("files").count(n.get()).get());
# }
```

Lookups try the full locale (`de-AT`), the language (`de`), English and finally show the key.
The library's own texts are built in for English, German, French and Spanish.
