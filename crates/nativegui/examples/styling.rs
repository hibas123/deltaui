//! Styles, interaction variants and themes.
//!
//! `cargo run -p nativegui --example styling`

use nativegui::prelude::*;

fn card(title: &'static str, body: &'static str) -> impl View {
    ui! {
        column {
            style {
                padding: 16.0,
                gap: 6.0,
                width: 240.0,
                radius: theme().radius_large(),
                background: theme().surface,
                border: (1.0, theme().border),
                // Variants: applied while hovered, pressed, focused or disabled.
                hovered { border_color: theme().accent },
            },
            text(title).font_size(18.0).bold(),
            text(body, style: { color: theme().text_muted }),
        }
    }
}

fn app() -> impl View {
    let selected = signal(0);
    let chip = move |i: usize, label: &'static str| {
        ui! {
            button(label,
                on_click: move || selected.set(i),
                // Reactive style: reads `selected`, so it updates when the selection changes.
                style: {
                    radius: 999.0,
                    when(selected.get() == i) {
                        background: theme().accent,
                        border_color: theme().accent,
                        color: theme().on_accent,
                    },
                },
            )
        }
    };
    let toggle_theme = || {
        set_theme(if theme().is_dark {
            Theme::light()
        } else {
            Theme::dark()
        })
    };

    ui! {
        column {
            style { padding: 24.0, gap: 16.0 },
            row { chip(0, "Small"), chip(1, "Medium"), chip(2, "Large") },
            row {
                card("Cards", "Hover me."),
                card("Colors", "Text color is inherited."),
            },
            button("Danger", style: {
                background: hex(0xdc2626),
                border_color: hex(0xdc2626),
                color: rgb(255, 255, 255),
                hovered { background: hex(0xef4444) },
                pressed { background: hex(0xb91c1c) },
            }),
            button(text(move || if theme().is_dark { "Switch to light" } else { "Switch to dark" }),
                on_click: toggle_theme,
            ),
        }
    }
}

fn main() {
    App::new("Styling").size(560.0, 360.0).run(app).unwrap();
}
