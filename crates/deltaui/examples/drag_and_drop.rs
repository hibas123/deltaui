//! Drag and drop: inside the app, out to other apps, and files in from the OS.
//!
//! `cargo run -p deltaui --example drag_and_drop`

use deltaui::prelude::*;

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
        ui! {
            container(
                draggable: move || fruit,
                drag_preview: move || ui! { text(label, style: { padding: 6.0, background: theme().accent }) },
            ) {
                style { padding: 10.0, radius: 6.0, background: theme().control },
                text(label),
            }
        }
    };
    let basket_list = move || basket.with(|b| b.join(", "));

    ui! {
        column {
            style { padding: 20.0, gap: 14.0 },
            row { fruit(Fruit::Apple, "Apple"), fruit(Fruit::Pear, "Pear") },
            // Accepts `Fruit` payloads; `over` is true while one hovers it.
            container(
                drop_target: move |f: Fruit| {
                    basket.update(|b| b.push(if f == Fruit::Apple { "apple" } else { "pear" }))
                },
                drag_over: over,
            ) {
                style {
                    padding: 16.0,
                    width: 320.0,
                    radius: 8.0,
                    border: (2.0, if over.get() { theme().accent } else { theme().border }),
                },
                text("Basket: {basket_list()}"),
            },
            // Out to other apps (Wayland, X11 and the browser): a text file created on the fly.
            container(
                drag_out: move || {
                    let content = basket.get_untracked().join("\n");
                    DragData::file_contents("basket.txt", "text/plain", content.clone().into_bytes())
                        .with_text(content)
                },
            ) {
                style {
                    padding: 10.0,
                    radius: 6.0,
                    background: theme().accent,
                    color: theme().on_accent,
                },
                text("Drag me to your desktop: basket.txt"),
            },
            text("{dropped_files}", style: {
                when(win.is_file_hovering()) { color: theme().accent },
            }),
        }
    }
}

fn main() {
    App::new("Drag and drop")
        .size(460.0, 320.0)
        .run(app)
        .unwrap();
}
