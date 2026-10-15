//! Styles, interaction variants and themes.
//!
//! `cargo run -p nativegui --example styling`

use nativegui::prelude::*;

fn card(title: &'static str, body: &'static str) -> impl View {
    column((
        text(title).font_size(18.0).bold(),
        text(body).style(|s| s.color(theme().text_muted)),
    ))
    .style(|s| {
        s.padding(16.0)
            .gap(6.0)
            .width(240.0)
            .radius(10.0)
            .background(theme().surface)
            .border(1.0, theme().border)
            // Variants: applied while hovered, pressed, focused or disabled.
            .hovered(|s| s.border_color(theme().accent))
    })
}

fn app() -> impl View {
    let selected = signal(0);
    let chip = move |i: usize, label: &'static str| {
        button(label)
            .on_click(move || selected.set(i))
            .style(move |s| {
                // Reactive style: reads `selected`, so it updates when the selection changes.
                s.radius(999.0).when(selected.get() == i, |s| {
                    s.background(theme().accent)
                        .border_color(theme().accent)
                        .color(theme().on_accent)
                })
            })
    };
    column((
        row((chip(0, "Small"), chip(1, "Medium"), chip(2, "Large"))),
        row((
            card("Cards", "Hover me."),
            card("Colors", "Text color is inherited."),
        )),
        button("Danger").style(|s| {
            s.background(hex(0xdc2626))
                .border_color(hex(0xdc2626))
                .color(rgb(255, 255, 255))
                .hovered(|s| s.background(hex(0xef4444)))
                .pressed(|s| s.background(hex(0xb91c1c)))
        }),
        button(text(move || {
            if theme().is_dark {
                "Switch to light"
            } else {
                "Switch to dark"
            }
        }))
        .on_click(|| {
            set_theme(if theme().is_dark {
                Theme::light()
            } else {
                Theme::dark()
            })
        }),
    ))
    .style(|s| s.padding(24.0).gap(16.0))
}

fn main() {
    App::new("Styling").size(560.0, 360.0).run(app).unwrap();
}
