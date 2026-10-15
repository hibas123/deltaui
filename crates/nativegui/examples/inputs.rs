//! Form controls, all bound two-way to signals.
//!
//! `cargo run -p nativegui --example inputs`

use nativegui::prelude::*;

fn app() -> impl View {
    let name = signal(String::new());
    let volume = signal(0.5);
    let dark = signal(true);
    let size = signal("M");
    let color = signal(0usize);
    let amount = signal(1u32);
    let notes = signal(String::new());
    let agree = signal(false);

    column((
        text_input(name).placeholder("Name"),
        slider(volume, 0.0..=1.0).step(0.1),
        row((switch(dark), text("Dark mode"))),
        radio_group(size, [("S", "Small"), ("M", "Medium"), ("L", "Large")]).horizontal(),
        select(color, ["Red", "Green", "Blue"]),
        number_input(amount, 1..=10),
        text_area(notes)
            .placeholder("Notes")
            .style(|s| s.height(70.0)),
        checkbox(agree, "I agree"),
        text(move || {
            format!(
                "{} · {:.0}% · {} · {} · {} × {}{}",
                name.get(),
                volume.get() * 100.0,
                if dark.get() { "dark" } else { "light" },
                size.get(),
                amount.get(),
                ["red", "green", "blue"][color.get()],
                if agree.get() { " · agreed" } else { "" }
            )
        }),
    ))
    .style(|s| s.padding(20.0).gap(10.0).width(380.0))
}

fn main() {
    App::new("Inputs").size(420.0, 520.0).run(app).unwrap();
}
