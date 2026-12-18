# Themes and styles

A theme says how every widget looks. An app sets one with `App::theme(..)` or `set_theme(..)`
(which restyles a running app), and styles that read `theme()` follow it. This page is the
whole model: what a theme holds, how a widget's look is put together, and how to write a theme
of your own without setting everything.

## What a theme holds

`Theme` has four kinds of values. Start from `Theme::dark()`, `Theme::light()` or
`Theme::cybercore()` and change what you want:

```rust
let theme = Theme {
    accent: rgb(16, 185, 129),
    accent_hover: rgb(52, 211, 153),
    radius: 2.0,
    ..Theme::dark()
};
```

| Kind | Fields | |
|---|---|---|
| **Colors** | `background`, `surface`, `control`, `control_hover`, `control_active`, `control_disabled`, `border`, `border_hover`, `border_input`, `input_background`, `text`, `text_muted`, `text_disabled`, `placeholder`, `accent`, `accent_hover`, `accent_active`, `on_accent`, `focus`, `danger`, `success`, `warning`, `is_dark` | Every widget is built from these. |
| **Size** | `radius` (base corner radius), `font_size` (base text size, 15), `spacing` (density, 4) | `font_small()`, `font_large()`, `radius_small()`, `radius_large()` and `space(px)` derive from them. |
| **Shape** | `shape: Shape` | Border width, the small, large and pill radii, and which corners are rounded. |
| **Extras** | `shadows`, `scrim`, `terminal`, `components` | See below. |

Everything that isn't a color or a size is optional (`Option`, or a struct whose `Default`
changes nothing). **A theme only sets what should differ**; the rest follows from the
tokens above it.

### Shape

```rust
Shape { border_width: Some(2.0), ..Default::default() }
```

- `border_width`: 1 px unless set.
- `radius_small` (list items, tabs, checkboxes): two thirds of `radius`.
  `radius_large` (cards, dialogs, menus, popups): one and a half times `radius`.
  `radius_pill` (chips, badges): fully round.
- `corners: Corners`: how much of the radius each corner gets, as a factor (1 = the whole
  radius, 0 = square). Cybercore rounds only two opposite corners with
  `Corners { top_left: 0.0, bottom_right: 0.0, ..Corners::default() }`. Every rounded widget
  follows it, because the radius is applied per corner.

### Shadows

`Shadows { small, medium, large, glow }`, each an `Option<Shadow>`. `small` is for tooltips
and handles, `medium` for menus, dropdown lists, toasts and date pickers, `large` for dialogs
and windows. `glow` lights the active indicator of tabs and navigation (none by default).
`Shadow::glow(blur, color)` is a shadow with no offset. Unset shadows are the built-in black
ones.

### Scrim and terminal

`scrim` is the dimmed layer behind dialogs (translucent black by default).
`terminal: TerminalColors` sets the colors of the `terminal` widget; every unset one is taken
from the theme's other colors, so Cybercore sets only its greens.

### Motion

`motion: Motion { state, movement, presence }`, each a `Transition` (a duration and an
easing). `state` is used by every style with hover, press or focus states that has no
transition of its own and by the color changes of the built-in widgets (120 ms); `movement` by
things that move or change size, such as a switch's knob (200 ms); `presence` by enter and exit
looks: dialogs, menus, toasts (160 ms). `Motion::NONE` makes a theme without motion. Under
`reduced_motion()` everything snaps, whatever the theme says.

### Components: a style per widget

`Theme::components` holds one `Style` for each widget that has a name in it: `button`,
`checkbox`, `radio_button`, `switch`, `dropdown`, `text_input`, `step_input`, `progress`,
`slider`, `badge`, `scroll_bar`, `tab`, `tab_selected`, `tab_list`, `popup`, `popup_item`,
`popup_item_active`, `card`, `dialog` and `dialog_title`. An unset `Style` (the default)
changes nothing:

```rust
Theme::dark().component(|c| {
    c.button = Style::default()
        .radius(0.0)
        .border(1.0, neon)
        .when_hovered(|s| s.background(neon).color(black).shadow(0.0, 0.0, 8.0, neon));
    c.card = Style::default().corner_marks(30.0, 2.0, neon);
})
```

A component style is applied on top of what the tokens give. Its plain values replace the
tokens' values for that widget; its `hovered`, `pressed`, `focused` and `disabled` parts
come after the theme's own states, so they win.

## How a widget's look is put together

From the bottom up:

1. **The defaults** for the widget type, built from the tokens (the theme's
   `build()`): control colors, borders, radii, the hover, focus and disabled states.
2. **The theme's component style** for that widget (`Components`).
3. **The widget's own base style**, for views that bring a look of their own (a `card`'s
   surface, a `banner`'s tint, a `toolbar`'s bar).
4. **Your `.style(..)`**, merged over the base style, so one style manages the widget.

Every `.style(..)` chained on a view is merged into one before it is applied, and the whole
is re-run when a signal or the theme it reads changes. That is why a `.style(..)` keeps
winning after `set_theme`: nothing else writes the widget's properties afterwards.

### Hover colors

The theme gives a widget's hover background together with a hover text color that reads on
it (a button that fills with the accent on hover gets dark text). If your style sets a hover
background and no hover text color, the text keeps its normal color instead of taking the
theme's, because the theme's color was chosen for a different background.

### Text color is inherited

`.color(c)` on a widget sets the text color of everything inside it that doesn't set its own
(labels, icons, rich text). A label's own `.color(..)` still wins. Colors set in a theme's
`components` are inherited the same way.

`theme().text_on(background)` picks a readable text color for any background (the theme's
`text` or `on_accent` if one has a contrast of at least 4.5, else the best of those, black
and white). The progress bar uses it to color each letter of its label by what is behind it.

## Writing a theme

1. Start from the closest built-in theme and use `..` for the rest.
2. Set the colors that make up the look (`accent` and its hover and active shades,
   `background`, `surface`, `border`, `text`).
3. Set `shape`, `shadows` and `scrim` only if the look needs them.
4. Use `components` for what the tokens can't say: Cybercore's outlined buttons, corner marks
   on cards, the dialog title color.
5. In your own widgets read `theme()` inside a style closure, so they follow theme changes.

`Theme::cybercore()` in `crates/deltaui/src/theme.rs` is a full example of all of it: neon
outlines, two rounded corners, glow shadows, corner marks on cards and dialogs, and a green
terminal.

### Tools

- The gallery's **Theme editor** page edits every color and size live. Its "Copy theme"
  button (`theme().to_rust()`) gives the result as Rust to paste into your app.
- **Theme Studio** (`cargo run -p theme-studio -- my-theme.json`, see
  [theme-studio.md](theme-studio.md)) is a window made for the job: colors, sizes and a preview
  of several scenes, a contrast check, undo, and a theme file that is saved as you edit. It is
  also an MCP server, so an assistant can set parameters and look at previews.
- `set_theme(theme)` replaces the theme, `update_theme(|t| ..)` changes it in place.
- **Tests** can check a theme's effect on real widgets with the headless `Harness`:
  `h.property::<Background>(id)` reads a widget's resolved background, and
  `h.inherited_property::<ContentColor>(id)` the text color a label draws with (see
  `crates/deltaui/tests/theme_tokens.rs`).

### Following the system

`follow_system_theme()` and `follow_system_font_scale()` (call them at startup) make the app
follow the platform's dark mode and text size: Android, Windows, the web
(`prefers-color-scheme`) and desktops that report it. The gallery's dark switch and
Cybercore switch show the combination: Cybercore wins over dark and light.

When the person asked their system for more contrast (`prefers_high_contrast()`: the Linux
settings portal, `prefers-contrast: more` on the web), `follow_system_theme()` picks
`Theme::high_contrast_dark()` or `Theme::high_contrast_light()`: text at least 7:1 on every
surface, borders, tracks and focus at least 3:1, 2 px borders. `follow_system_accent()` uses
the desktop's accent color through `Theme::with_accent`, except in high contrast.

## A theme in a file

With the `serde` feature a theme can be data: one JSON file that several apps (or several
versions of one app) share, with no shared crate and no rebuild.

```json
{
  "base": "dark",
  "colors": { "accent": "#10b981", "accent_hover": "#34d399" },
  "radius": 2,
  "components": {
    "button": { "border_width": 1, "border_color": "#10b981",
                "hovered": { "background": "#10b981", "color": "#000" } }
  }
}
```

```rust,ignore
set_theme(Theme::from_json(&std::fs::read_to_string("my-theme.json")?)?);
```

- The file is an overlay: it starts from `base` (`dark`, `light`, `high_contrast_dark`,
  `high_contrast_light`, `cybercore`; default `dark`) and sets only what it lists.
- Colors are `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`. Unknown keys and bad colors are errors.
- `Theme::to_json()` writes a complete file from a theme (the gallery's theme editor can feed
  it). `ThemeSpec` (`deltaui::theme_serde`) is the serde type, so TOML, RON and the like work too.
- As one line of text (an environment variable, a command line argument): `to_base64()` and
  `Theme::from_base64(..)` wrap the compact JSON in base64; `Theme::from_encoded(..)` takes
  either form and `Theme::from_env("MYAPP_THEME")` reads a variable (`None` when unset), e.g.
  `MYAPP_THEME=$(base64 -w0 my-theme.json) ./server`.
- The gallery's **Theme editor** has a "Theme file" card: save and open `theme.json`, copy
  the JSON or the base64, or paste either from the clipboard.
- Component styles hold background, text color, border, radius (one or four), shadow, accent
  bar, corner marks and opacity, and the same for `hovered`, `focused`, `pressed`, `disabled`.
  Gradients, layout, transforms and transitions need Rust code and are not written.

## A theme for part of the app

`themed(|outer| theme, view)` gives a subtree a theme of its own: a dark sidebar in a light
app, a red accent around a danger zone, a preview of another theme. Inside, `theme()` is the
scoped one: styles, widgets, custom drawing (`canvas`), and menus and dialogs opened from
inside follow it. The closure gets the theme around it and runs again when that changes, so
`themed(|t| t.clone().with_accent(red), ..)` keeps following the app's dark mode.

```rust,ignore
row((
    themed(|_| Theme::dark(), sidebar_content()),
    page(),
))
```

The area gets the scoped background and text color; `.transparent()` leaves the background
to the view inside (style it there to round it). `set_theme` and `update_theme` change the
app's theme, not a scope's. The gallery's Theme page shows the built-in themes side by side
this way.

## Making your own widgets themeable

- Build the widget from existing widgets and let them carry the theme. Nothing else is
  needed.
- If a view has a look of its own (a box, a tint), implement `View::base_style` and
  `build_unstyled` instead of styling its root in `build`: the base style is then merged with
  the user's `.style(..)` and managed once. Look at `card` (`widgets/layout.rs`) or `banner`
  (`widgets/extras.rs`). Styling the root inside `build` makes two style managers fight over
  one widget, and the widget's own can overwrite the user's after a theme change.
  `crates/deltaui/tests/user_style.rs` checks this for every widget that brings a look.
