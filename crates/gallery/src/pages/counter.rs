//! Counter.

use super::*;

pub fn counter() -> impl View {
    // Named signals and memos show their values in the devtools (Ctrl+Shift+I with the
    // `devtools` feature); without it, naming costs nothing.
    let count = persisted("counter", 0i32).named("count");
    let doubled = memo(move || count.get() * 2).named("doubled");
    let big = memo(move || count.get().abs() >= 10).named("big");
    ui! {
        page("Counter", "Components run once. Only the text that depends on `count` updates.") {
            card {
                column(align: Align::Center) {
                    style { gap: 10.0, padding_xy: (24.0, 0.0) },
                    text("{count}").font_size(48.0).bold(),
                    text("doubled: {doubled}", style: { color: theme().text_muted }),
                    row {
                        button("−1", on_click: move || count.update(|c| *c -= 1)),
                        button("+1", on_click: move || count.update(|c| *c += 1), style: primary_style),
                        button("Reset", on_click: move || count.set(0), disabled: move || count.get() == 0),
                    },
                    if big.get() {
                        text("That's a big number!", style: { color: theme().warning })
                    },
                }
            }
        }
    }
}
