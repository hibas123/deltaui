# Widgets

This chapter is a map. Every widget's options are in the API reference, and the gallery shows
each one running.

| Group | Widgets |
|---|---|
| Text | `text`, `rich_text` + `span`, `markdown`, `link`, `markdown_editor` (feature `markdown-editor`) |
| Buttons and inputs | `button`, `text_input`, `text_area`, `password_input`, `search_field`, `number_input`, `tag_input`, `checkbox`, `checkbox_group`, `switch`, `radio_group`, `segmented`, `dropdown`, `combobox`, `slider`, `range_slider`, `date_picker`, `calendar`, `time_input`, `color_picker`, `field`, `form_grid`, `key_value_editor` |
| Display | `progress`, `circular_progress`, `segmented_progress`, `spinner`, `skeleton`, `badge`, `badged`, `chip`, `avatar`, `avatar_group`, `banner`, `card`, `terminal`, `divider`, `timeline` |
| Pictures | `image`, `image_async`, `image_viewer`, `lightbox`, `carousel`, `svg`, `svg_icon`, `icon`, `canvas` |
| Navigation | `tabs`, `dynamic_tabs`, `switcher`, `sidebar`, `toolbar`, `status_bar`, `breadcrumbs`, `pagination`, `stepper`, `menu_bar`, `menu_button` |
| Data | `table` + `table_column`, `tree`, `tree_async`, `virtual_list`, `reorderable_list` |
| Overlays | `modal`, `drawer`, `popover`, `window`, `.tooltip(..)`, `.context_menu(..)`, `toast`, `confirm`, `alert`, `prompt` |

## Tabs and sidebars

```rust,no_run
# use deltaui::prelude::*;
# fn general() -> impl View { text("") }
# fn network() -> impl View { text("") }
# const INBOX: &str = "<svg xmlns='http://www.w3.org/2000/svg'/>";
# const SEND: &str = INBOX;
#[derive(Clone, Copy, PartialEq)]
enum Page { Inbox, Sent }

# fn main() {
let tab = signal(0);
let settings = tabs(tab)
    .tab(0, "General", general)     // built when first shown, then kept
    .tab(1, "Network", network);

let page = signal(Page::Inbox);
let nav = sidebar(page)
    .item(Page::Inbox, Icon::svg(INBOX), "Inbox")
    .item(Page::Sent, Icon::svg(SEND), "Sent")
    .collapse_below(700.0);          // icons only in a narrow window
# }
```

## Tables and trees

Tables and trees build only the visible rows, keep the selection by value when the data changes,
and work with the keyboard.

```rust,no_run
# use deltaui::prelude::*;
#[derive(Clone, PartialEq)]
struct File { name: String, size: u64 }

# fn main() {
let files = signal(Vec::<File>::new());
let selected = signal(None::<File>);
let list = table(move || files.get())
    .column(table_column("Name", |f: &File| text(f.name.clone())).sort_by_key(|f| f.name.clone()))
    .column(table_column("Size", |f: &File| text(f.size.to_string())).width(90.0).sort_by_key(|f| f.size))
    .selection(selected)
    .on_activate(|f| println!("open {}", f.name))     // double click or Enter
    .row_menu(|f| menu().item("Delete", move || println!("delete {}", f.name)));
# }
```

## Menus

The same menu builder serves context menus, menu buttons and menu bars. Menus are built when they
open.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let wrap = signal(true);
let file_row = text("notes.md").context_menu(move || {
    menu()
        .item(menu_item("Rename").shortcut(Shortcut::key(NamedKey::F2)), || println!("rename"))
        .item("Delete", || println!("delete"))
        .separator()
        .check("Word wrap", wrap)
});
let bar = menu_bar()
    .menu("File", || menu().item("Open…", || {}).item("Quit", || {}))
    .menu("Edit", || menu().item("Undo", || {}));
# }
```

Shortcut labels in menus are only hints; register the shortcut itself with `on_shortcut`:

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
on_shortcut(Shortcut::cmd_or_ctrl("s"), || println!("save"));   // Ctrl+S, or Cmd+S on macOS
# }
```

Shortcuts belong to the component that registered them and fire only for keys no focused widget
handled: typing "s" in a text field doesn't trigger `Shortcut::key("s")`.

## Pictures and icons

```rust,no_run
# use deltaui::prelude::*;
# const SAVE: &str = "<svg xmlns='http://www.w3.org/2000/svg'/>";
# fn main() {
let save = button(row((svg_icon(SAVE), text("Save"))));   // the icon takes the text color
let logo = svg(SAVE).height(32.0).alt("Logo");            // an SVG in its own colors
let photo = image_async(|| ImageSource::load("photo.jpg")).fit(Fit::Cover);
# }
```

SVGs are drawn as vector paths, so they are sharp at any size. `svg_icon` gives `currentColor`
and black the current text color, so icon sets like Lucide or Material Symbols follow the theme.

## Drawing

`canvas` draws with a painter and draws again when a signal it read changes:

```rust,no_run
# use deltaui::prelude::*;
use deltaui::kurbo::Rect;

# fn main() {
let level = signal(0.6);
let meter = canvas(move |p, size| {
    let w = size.width * level.get();
    p.fill_rect(Rect::new(0.0, 0.0, w, size.height), theme().accent);
})
.style(|s| s.height(12.0).fill_width());
# }
```
