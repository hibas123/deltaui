use deltaui::*;

fn counter() -> impl View {
    let count = reactive::signal(0);
    column((
        text(move || format!("Count: {}", count.get()))
            .font_size(32.0)
            .bold(),
        row((
            button("−").on_click(move || count.update(|c| *c -= 1)),
            button("+").on_click(move || count.update(|c| *c += 1)),
        )),
    ))
    .style(|s| s.padding(24.0).gap(12.0))
}

fn main() {
    App::new("Counter").size(400.0, 300.0).run(counter).unwrap();
}
