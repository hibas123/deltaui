//! A modal dialog and an anchored popover menu.
//!
//! `cargo run -p nativegui --example overlays`

use nativegui::prelude::*;

fn panel(content: impl View) -> impl View {
    container(content).style(|s| {
        s.padding(16.0)
            .radius(10.0)
            .background(theme().surface)
            .border(1.0, theme().border)
            .shadow(0.0, 8.0, 24.0, rgba(0, 0, 0, 120))
    })
}

fn app() -> impl View {
    let dialog = signal(false);
    let menu_open = signal(false);
    let last = signal(String::from("—"));

    // A popover needs the id of the widget it is anchored to.
    let menu_button = button("Menu")
        .on_click(move || menu_open.update(|o| *o = !*o))
        .build();
    let anchor = menu_button.id();

    column((
        row((
            button("Open dialog").on_click(move || dialog.set(true)),
            menu_button,
        )),
        text(move || format!("Last action: {}", last.get())),
        modal(dialog, move || {
            panel(column((
                text("Discard changes?").bold(),
                row((
                    button("Cancel").on_click(move || dialog.set(false)),
                    button("Discard").on_click(move || {
                        last.set("discarded".into());
                        dialog.set(false);
                    }),
                )),
            )))
        }),
        popover(menu_open, anchor, move || {
            let item = move |label: &'static str| {
                button(label).on_click(move || {
                    last.set(label.to_lowercase());
                    menu_open.set(false);
                })
            };
            panel(column((item("Copy"), item("Paste"))))
        }),
    ))
    .style(|s| s.padding(20.0).gap(12.0))
}

fn main() {
    App::new("Overlays").size(420.0, 300.0).run(app).unwrap();
}
