//! Windows.

use super::*;

pub fn windows() -> impl View {
    let notes = signal(String::from("Edit me in either window."));
    let editor_open = signal(false);
    let stats_open = signal(false);
    let words = memo(move || notes.with(|n| n.split_whitespace().count()));
    let win = use_window();
    let window_info = move || {
        let position = match win.position() {
            Some(p) => format!("at {:.0}, {:.0}", p.x, p.y),
            None => "position not reported by this platform".into(),
        };
        format!(
            "This window: {:.0} × {:.0} · scale {} · {} · {}",
            win.width(),
            win.height(),
            win.scale_factor(),
            if win.is_focused() {
                "focused"
            } else {
                "not focused"
            },
            position
        )
    };
    ui! {
        page("Windows",
            "Each window is a signal and shares state with its component. On the web and on phones: floating panels.",
        ) {
            column {
                wrap(gap: 8.0) {
                    button("Open editor", on_click: move || editor_open.set(true), style: primary_style),
                    button(text(move || if stats_open.get() { "Close stats" } else { "Open stats" }),
                        on_click: move || stats_open.update(|o| *o = !*o),
                    ),
                },
                card {
                    column {
                        style { gap: 8.0 },
                        text(window_info).wrap(),
                        wrap(gap: 8.0) {
                            button("Resize to 900 × 600", on_click: move || win.set_size(900.0, 600.0)),
                            button(text(move || if win.is_maximized() { "Restore" } else { "Maximize" }),
                                on_click: move || win.set_maximized(!win.is_maximized()),
                            ),
                            button("Minimize", on_click: move || win.minimize()),
                        },
                    }
                },
                card { text_area(notes, style: { size: (cap(460.0), 100.0) }) },
                text("{words} words", style: { color: theme().text_muted }),
                window(
                    editor_open,
                    WindowOptions::new(move || format!("Editor – {} words", words.get())).size(420.0, 260.0),
                    move || ui! {
                        column {
                            style { padding: 16.0, gap: 10.0, fill_width },
                            text_area(notes, style: { fill_width, height: 160.0 }),
                            row { spacer(), button("Close", on_click: close_window) },
                        }
                    },
                ),
                window(
                    stats_open,
                    WindowOptions::new("Stats").size(240.0, 120.0).resizable(false),
                    move || ui! {
                        column {
                            style { padding: 16.0, gap: 6.0 },
                            text("Words: {words}"),
                            text("Characters: {notes.with(|n| n.chars().count())}"),
                        }
                    },
                ),
            }
        }
    }
}
