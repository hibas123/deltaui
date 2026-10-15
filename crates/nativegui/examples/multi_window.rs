//! Several windows sharing state. The inspector window opens at startup; the counter
//! window can be opened and closed from the main window, or with its own close button.
//!
//! Set `NATIVEGUI_DEMO_AUTOCLOSE=1` to open and close windows on a timer (smoke test).

use nativegui::prelude::*;

fn app() -> impl View {
    let count = signal(0);
    let counter_open = signal(false);
    let inspector_open = signal(true);

    let win = use_window();
    if std::env::var("NATIVEGUI_DEMO_AUTOCLOSE").is_ok() {
        // Log what the window reports, to verify the backend in automated runs.
        effect(move || {
            eprintln!(
                "window: {:.0}x{:.0} scale {} focused {} maximized {} position {:?}",
                win.width(),
                win.height(),
                win.scale_factor(),
                win.is_focused(),
                win.is_maximized(),
                win.position()
            )
        });
        timeout(Duration::from_millis(200), move || {
            win.set_size(500.0, 300.0)
        });
        timeout(Duration::from_millis(1000), move || win.set_maximized(true));
        timeout(Duration::from_millis(400), move || counter_open.set(true));
        timeout(Duration::from_millis(900), move || counter_open.set(false));
        timeout(Duration::from_millis(1300), move || {
            inspector_open.set(false)
        });
    }

    column((
        text("Main window").font_size(24.0).bold(),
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
        text(move || {
            format!(
                "this window: {:.0} × {:.0}{}{}",
                win.width(),
                win.height(),
                if win.is_focused() { ", focused" } else { "" },
                if win.is_maximized() {
                    ", maximized"
                } else {
                    ""
                },
            )
        }),
        row((
            button("Compact").on_click(move || win.set_size(420.0, 260.0)),
            button(text(move || {
                if win.is_maximized() {
                    "Restore"
                } else {
                    "Maximize"
                }
            }))
            .on_click(move || win.set_maximized(!win.is_maximized())),
        )),
        window(
            counter_open,
            WindowOptions::new(move || format!("Counter – {}", count.get())).size(320.0, 180.0),
            move || {
                column((
                    text(move || count.get().to_string()).font_size(40.0).bold(),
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
