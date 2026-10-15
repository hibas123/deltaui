//! The classic counter: one signal, a derived memo and reactive styles.

use nativegui::prelude::*;

fn counter(initial: i32) -> impl View {
    let count = signal(initial);
    let is_big = memo(move || count.get().abs() >= 10);

    column((
        text(move || format!("Count: {}", count.get()))
            .font_size(32.0)
            .bold(),
        row((
            button("−").on_click(move || count.update(|c| *c -= 1)),
            button("+").on_click(move || count.update(|c| *c += 1)),
            button("Reset")
                .on_click(move || count.set(initial))
                .disabled(move || count.get() == initial),
        ))
        .style(|s| s.gap(8.0)),
        show(move || is_big.get(), || text("That's a big number!"))
            .style(|s| s.padding(8.0).background(rgb(120, 53, 15)).radius(6.0)),
    ))
    .align(Align::Center)
    // Reactive style: the border turns red once the count is big.
    .style(move |s| {
        s.padding(24.0).gap(16.0).radius(12.0).border(
            2.0,
            if is_big.get() {
                rgb(239, 68, 68)
            } else {
                rgb(63, 63, 70)
            },
        )
    })
}

fn main() {
    App::new("Counter")
        .size(420.0, 320.0)
        .run(|| counter(0))
        .unwrap();
}
