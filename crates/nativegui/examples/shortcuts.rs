//! Keyboard shortcuts that belong to a component.
//!
//! `cargo run -p nativegui --example shortcuts`

use nativegui::prelude::*;

fn app() -> impl View {
    let count = signal(0);
    let saved = signal(0);
    let show_help = signal(true);

    // Ctrl+S (Cmd+S on macOS), +/−, and Escape. Shortcuts only fire for keys no focused
    // widget handled: typing in the text field below doesn't trigger them.
    on_shortcut(Shortcut::cmd_or_ctrl("s"), move || {
        saved.update(|n| *n += 1)
    });
    on_shortcut(Shortcut::key("+"), move || count.update(|c| *c += 1));
    on_shortcut(Shortcut::key("-"), move || count.update(|c| *c -= 1));
    on_shortcut(Shortcut::key(NamedKey::Escape), move || {
        show_help.update(|h| *h = !*h)
    });

    let notes = signal(String::new());
    column((
        text(move || format!("count = {} · saved {} times", count.get(), saved.get()))
            .font_size(20.0),
        show(
            move || show_help.get(),
            || {
                text("Press + / − to count, Ctrl+S to save, Escape to hide this help.")
                    .style(|s| s.color(theme().text_muted))
            },
        ),
        text_input(notes).placeholder("Typing here doesn't trigger shortcuts"),
    ))
    .style(|s| s.padding(20.0).gap(12.0))
}

fn main() {
    App::new("Shortcuts").size(480.0, 220.0).run(app).unwrap();
}
