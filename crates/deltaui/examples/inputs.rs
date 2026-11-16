//! Form controls, all bound two-way to signals.
//!
//! `cargo run -p deltaui --example inputs`

use deltaui::prelude::*;

fn app() -> impl View {
    let name = signal(String::new());
    let volume = signal(0.5);
    let dark = signal(true);
    let size = signal("M");
    let color = signal(0usize);
    let amount = signal(1u32);
    let notes = signal(String::new());
    let agree = signal(false);

    let theme_name = move || if dark.get() { "dark" } else { "light" };
    let color_name = move || ["red", "green", "blue"][color.get()];
    let agreed = move || if agree.get() { " · agreed" } else { "" };

    ui! {
        column {
            style { padding: 20.0, gap: 10.0, width: 380.0 },
            text_input(name, placeholder: "Name"),
            slider(volume, 0.0..=1.0, step: 0.1),
            row { switch(dark), text("Dark mode") },
            radio_group(size, [("S", "Small"), ("M", "Medium"), ("L", "Large")]).horizontal(),
            dropdown(color, DropdownOption::indexed(["Red", "Green", "Blue"])),
            number_input(amount, 1..=10),
            text_area(notes, placeholder: "Notes", style: { height: 70.0 }),
            checkbox(agree, "I agree"),
            text("{name} · {volume.get() * 100.0:.0}% · {theme_name()} · {size} · {amount} × {color_name()}{agreed()}"),
        }
    }
}

fn main() {
    App::new("Inputs").size(420.0, 520.0).run(app).unwrap();
}
