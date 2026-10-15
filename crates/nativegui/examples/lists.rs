//! Keyed lists (`for_each`) and huge virtualized lists (`virtual_list`).
//!
//! `cargo run -p nativegui --example lists`

use nativegui::prelude::*;

fn app() -> impl View {
    let items = signal(vec!["Apple", "Banana", "Cherry"]);
    let next = StoredValue::new(0usize);
    const MORE: [&str; 5] = ["Date", "Elderberry", "Fig", "Grape", "Honeydew"];

    let keyed = ui! {
        column {
            style { gap: 8.0 },
            row {
                button("Add", on_click: move || {
                    let i = next.update_value(|n| std::mem::replace(n, (*n + 1) % MORE.len()));
                    items.update(|l| l.push(MORE[i]));
                }),
                button("Reverse", on_click: move || items.update(|l| l.reverse())),
                button("Remove first", on_click: move || {
                    items.update(|l| {
                        if !l.is_empty() {
                            l.remove(0);
                        }
                    })
                }),
            },
            // Items keep their widgets (and state) when the list is reordered.
            for item in items.get(), key = *item, style { gap: 4.0 } {
                text(item)
            },
        }
    };

    // Only the visible rows of the 1 000 000 exist as widgets.
    let huge = ui! {
        virtual_list(
            || 1_000_000,
            |i| ui! { text("Row {i}", style: { padding_xy: (8.0, 4.0) }) },
            style: { size: (220.0, 260.0), border: (1.0, theme().border), radius: 6.0 },
        )
    };

    ui! {
        row(align: Align::Start) {
            style { padding: 20.0, gap: 24.0 },
            keyed,
            huge,
        }
    }
}

fn main() {
    App::new("Lists").size(560.0, 320.0).run(app).unwrap();
}
