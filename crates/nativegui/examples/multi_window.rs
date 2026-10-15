//! Several windows sharing state. The inspector window opens at startup; the counter
//! window can be opened and closed from the main window, or with its own close button.
//!
//! Set `NATIVEGUI_DEMO_AUTOCLOSE=1` to open and close windows on a timer (smoke test).

use nativegui::prelude::*;

fn app() -> impl View {
    let count = signal(0);
    let counter_open = signal(false);
    let inspector_open = signal(true);

    if std::env::var("NATIVEGUI_DEMO_AUTOCLOSE").is_ok() {
        timeout(Duration::from_millis(400), move || counter_open.set(true));
        timeout(Duration::from_millis(900), move || counter_open.set(false));
        timeout(Duration::from_millis(1300), move || {
            inspector_open.set(false)
        });
    }

    column((
        text("Main window").size(24.0).bold(),
        row((
            button(text(move || {
                if counter_open.get() {
                    "Close counter"
                } else {
                    "Open counter"
                }
            }))
            .on_click(move || counter_open.update(|o| *o = !*o)),
            button(text(move || {
                if inspector_open.get() {
                    "Hide inspector"
                } else {
                    "Show inspector"
                }
            }))
            .on_click(move || inspector_open.update(|o| *o = !*o)),
        )),
        text(move || format!("count = {}", count.get())),
        window(
            counter_open,
            WindowOptions::new(move || format!("Counter – {}", count.get())).size(320.0, 180.0),
            move || {
                column((
                    text(move || count.get().to_string()).size(40.0).bold(),
                    row((
                        button("−").on_click(move || count.update(|c| *c -= 1)),
                        button("+").on_click(move || count.update(|c| *c += 1)),
                        button("Close").on_click(close_window),
                    )),
                ))
                .align(Align::Center)
                .style(|s| s.padding(20.0).gap(10.0))
            },
        ),
        window(
            inspector_open,
            WindowOptions::new("Inspector")
                .size(260.0, 140.0)
                .resizable(false),
            move || {
                column((
                    text("Live state").bold(),
                    text(move || format!("count: {}", count.get())),
                    text(move || format!("counter window open: {}", counter_open.get())),
                ))
                .style(|s| s.padding(16.0).gap(6.0))
            },
        ),
    ))
    .style(|s| s.padding(24.0).gap(12.0))
}

fn main() {
    App::new("Multi-window")
        .size(420.0, 220.0)
        .run(app)
        .unwrap();
}
