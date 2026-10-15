//! Drag and drop: inside the app, out to other apps, and files in from the OS.
//!
//! `cargo run -p nativegui --example drag_and_drop`

use nativegui::prelude::*;

#[derive(Clone, Copy, PartialEq)]
enum Fruit {
    Apple,
    Pear,
}

fn app() -> impl View {
    let basket = signal(Vec::<&'static str>::new());
    let over = signal(false);
    let dropped_files = signal(String::from(
        "Drop files from your file manager on this window",
    ));
    let win = use_window();

    on_file_drop(move |files| {
        let names: Vec<_> = files.iter().map(|f| f.name().to_string()).collect();
        dropped_files.set(format!("Dropped: {}", names.join(", ")));
    });

    let fruit = |fruit: Fruit, label: &'static str| {
        container(text(label))
            .style(|s| s.padding(10.0).radius(6.0).background(theme().control))
            .draggable(move || fruit)
            .drag_preview(move || text(label).style(|s| s.padding(6.0).background(theme().accent)))
    };

    column((
        row((fruit(Fruit::Apple, "Apple"), fruit(Fruit::Pear, "Pear"))),
        // Accepts `Fruit` payloads; `over` is true while one hovers it.
        container(text(move || {
            format!("Basket: {}", basket.with(|b| b.join(", ")))
        }))
        .style(move |s| {
            s.padding(16.0).width(320.0).radius(8.0).border(
                2.0,
                if over.get() {
                    theme().accent
                } else {
                    theme().border
                },
            )
        })
        .drop_target(move |f: Fruit| {
            basket.update(|b| b.push(if f == Fruit::Apple { "apple" } else { "pear" }))
        })
        .drag_over(over),
        // Out to other apps (Wayland and the browser): a text file created on the fly.
        container(text("Drag me to your desktop: basket.txt"))
            .style(|s| {
                s.padding(10.0)
                    .radius(6.0)
                    .background(theme().accent)
                    .color(theme().on_accent)
            })
            .drag_out(move || {
                let content = basket.get_untracked().join("\n");
                DragData::file_contents("basket.txt", "text/plain", content.clone().into_bytes())
                    .with_text(content)
            }),
        text(move || dropped_files.get())
            .style(move |s| s.when(win.is_file_hovering(), |s| s.color(theme().accent))),
    ))
    .style(|s| s.padding(20.0).gap(14.0))
}

fn main() {
    App::new("Drag and drop")
        .size(460.0, 320.0)
        .run(app)
        .unwrap();
}
