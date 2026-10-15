//! The classic counter: one signal, a derived memo and reactive styles.

use nativegui::prelude::*;

fn counter(initial: i32) -> impl View {
    let count = signal(initial);
    let is_big = memo(move || count.get().abs() >= 10);

    ui! {
        column(align: Align::Center) {
            // Reactive style: the border turns red once the count is big.
            style {
                padding: 24.0,
                gap: 16.0,
                radius: 12.0,
                border: (2.0, if is_big.get() { rgb(239, 68, 68) } else { rgb(63, 63, 70) }),
            },
            text("Count: {count}").font_size(32.0).bold(),
            row {
                style { gap: 8.0 },
                button("−", on_click: move || count.update(|c| *c -= 1)),
                button("+", on_click: move || count.update(|c| *c += 1)),
                button("Reset",
                    on_click: move || count.set(initial),
                    disabled: move || count.get() == initial,
                ),
            },
            if is_big.get() {
                text("That's a big number!",
                    style: { padding: 8.0, background: rgb(120, 53, 15), radius: 6.0 },
                )
            },
        }
    }
}

fn main() {
    App::new("Counter")
        .size(420.0, 320.0)
        .run(|| counter(0))
        .unwrap();
}
