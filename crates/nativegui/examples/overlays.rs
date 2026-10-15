//! A modal dialog and an anchored popover menu.
//!
//! `cargo run -p nativegui --example overlays`

use nativegui::prelude::*;

/// A card with a shadow; the views written inside `panel { … }` are its content.
fn panel(content: Children) -> impl View {
    ui! {
        container {
            style {
                padding: 16.0,
                radius: theme().radius_large(),
                background: theme().surface,
                border: (1.0, theme().border),
                shadow: (0.0, 8.0, 24.0, rgba(0, 0, 0, 120)),
            },
            column { ..content },
        }
    }
}

fn app() -> impl View {
    let dialog = signal(false);
    let menu_open = signal(false);
    let last = signal(String::from("—"));

    // A popover needs the id of the widget it is anchored to.
    let menu_button =
        ui! { button("Menu", on_click: move || menu_open.update(|o| *o = !*o)) }.build();
    let anchor = menu_button.id();

    ui! {
        column {
            style { padding: 20.0, gap: 12.0 },
            row {
                button("Open dialog", on_click: move || dialog.set(true)),
                menu_button,
            },
            text("Last action: {last}"),
            modal(dialog, move || ui! {
                panel {
                    text("Discard changes?").bold(),
                    row {
                        button("Cancel", on_click: move || dialog.set(false)),
                        button("Discard", on_click: move || {
                            last.set("discarded".into());
                            dialog.set(false);
                        }),
                    },
                }
            }),
            popover(menu_open, anchor, move || {
                let item = move |label: &'static str| ui! {
                    button(label, on_click: move || {
                        last.set(label.to_lowercase());
                        menu_open.set(false);
                    })
                };
                ui! { panel { item("Copy"), item("Paste") } }
            }),
        }
    }
}

fn main() {
    App::new("Overlays").size(420.0, 300.0).run(app).unwrap();
}
