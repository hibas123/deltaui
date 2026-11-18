//! Big lists.

use super::*;

pub fn lists() -> impl View {
    let count = signal(100_000usize);
    ui! {
        page("Big lists", "virtual_list only builds the rows that are visible.") {
            column {
                wrap(gap: 8.0) {
                    button("10", on_click: move || count.set(10)),
                    button("1 000", on_click: move || count.set(1_000)),
                    button("100 000", on_click: move || count.set(100_000)),
                    text("{count} rows"),
                },
                card {
                    virtual_list(
                        move || count.get(),
                        |i| ui! {
                            row {
                                style { padding_xy: (8.0, 6.0) },
                                text("#{i}", style: { width: 80.0, color: theme().text_muted }),
                                text("Row number {i}"),
                            }
                        },
                        // As wide as the card, so the scroll bar sits at its edge.
                        style: { fill_width, height: 360.0 },
                    )
                },
            }
        }
    }
}
