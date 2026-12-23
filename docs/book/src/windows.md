# Windows, dialogs and overlays

## Dialogs

`confirm`, `alert` and `prompt` are dialogs that can be awaited:

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
spawn_local(async {
    if confirm("Delete 3 files?").danger().confirm_label("Delete").await {
        println!("deleted");
    }
    let name = prompt("Rename").default_text("notes.md").await;   // Option<String>
    alert("Done").await;
});
# }
```

From an event handler, `.then(f)` runs `f` once the user confirmed, without a task of your own:
`confirm("Delete?").then(move || delete.dispatch(id))`.

`modal` shows your own view as a dialog while a signal is true, `drawer` slides a panel in from
an edge:

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let open = signal(false);
let menu_open = signal(false);
let page = ui! {
    column {
        button("Settings…", on_click: move || open.set(true)),
        modal(open, move || ui! {
            column {
                style { gap: 12.0 },
                text("Settings").bold(),
                button("Close", on_click: move || open.set(false)),
            }
        }),
        drawer(menu_open, Edge::Left, || text("Menu")),
    }
};
# }
```

Overlays never leave the window: they flip to the other side of their anchor or move inward.

## Toasts and tooltips

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
toast("Saved");
toast(Toast::new("3 files deleted").action("Undo", || println!("restore")));
toast(Toast::error("Couldn't reach the server"));
let b = button("?").tooltip("Help");
# }
```

## More windows

On the desktop a `window` is a second OS window, open while its signal is true. Its content shares
signals with the component around it. The OS close button sets the signal to false.

```rust,no_run
# use deltaui::prelude::*;
# fn settings_page() -> impl View { text("") }
# fn main() {
let settings_open = signal(false);
let user = signal(String::from("Ada"));
let page = column((
    button("Settings…").on_click(move || settings_open.set(true)),
    window(
        settings_open,
        WindowOptions::new(move || format!("Settings – {}", user.get())).size(420.0, 320.0),
        settings_page,
    ),
));
# }
```

The web and Android have no OS windows; there a `window` is a floating panel with a title bar.

`use_window()` is a handle to the window a component lives in: its size, scale, focus and
maximized state are signals, and `set_size`, `set_title`, `minimize` or `close` change it.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let win = use_window();
let size = text(move || format!("{:.0} × {:.0}", win.width(), win.height()));
let compact = button("Compact").on_click(move || win.set_size(420.0, 300.0));
# }
```

## Native window handle on Windows

The view is built before Windows creates its native window. Read `hwnd()` in an effect
to get the handle as soon as the window is ready. It returns `None` before creation and
after close. The window owns the handle. Only use it while the window is open.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
#[cfg(windows)]
{
    let win = use_window();
    Effect::new(move || {
        if let Some(hwnd) = win.hwnd() {
            let raw: isize = hwnd.get();
            // Pass the handle to the Win32 integration here.
        }
    });
}
# }
```

## Title bar in the app's theme

`App::custom_decorations(true)` (and `WindowOptions::custom_decorations(true)` for other
windows) replaces the system's title bar and borders with ones deltaui draws in the app's theme:
the icon (`App::icon`) and the title, the minimize, maximize and close buttons, and borders to
resize the window from. Dragging the bar moves the window and a double click maximizes it.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
# fn app() -> impl View { text("") }
App::new("Editor").custom_decorations(true).run(app).unwrap();
# }
```

It is drawn on Windows only; Linux, macOS, the web and Android keep the system's decorations.
For a title bar of your own (without the frame) use `App::decorations(false)` with
`window_drag_area`, `use_window().start_drag()` and `start_resize(edge)`.

## Files and the clipboard

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
spawn_local(async {
    if let Some(file) = FileDialog::new().filter("Images", &["png", "jpg"]).open_file().await {
        let bytes = file.read().await;
    }
    FileDialog::new().file_name("report.csv").save(b"a,b\n1,2\n".to_vec()).await;
    clipboard::write_text("copied");
    let text = clipboard::read_text().await;
});
# }
```

The dialogs are the system's (an XDG portal on Linux, native on Windows, the document picker on
Android, the browser's picker on the web). Where there is none, or it doesn't open, deltaui shows
a built-in picker in the window.

To open a file in the program the user has set for its type (an attachment, an export), use
`open_with_default(name, mime, bytes)` or, for a file on disk, `open_path_with_default(path, mime)`;
`share_file(..)` shows the share sheet (Android, browsers that can share files) and otherwise lets the user save the file. The error tells "no program for this type"
(`OpenError::NoProgram`) from a refused program or script (`Blocked`, see `is_blocked_name`):

```rust,no_run
# use deltaui::prelude::*;
# use deltaui::{OpenError, open_with_default};
# fn main() {
spawn_local(async {
    match open_with_default("report.pdf", None, b"%PDF-1.4".to_vec()).await {
        Ok(()) => {}
        Err(OpenError::NoProgram) => println!("No app can open this file"),
        Err(e) => println!("{e}"),
    }
});
# }
```

On the web the file opens in a new tab (or downloads); on Android the app's manifest needs the
provider shown in [Platforms](platforms.md).
