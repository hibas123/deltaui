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
                window_control(),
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

/// Fullscreen, title bar, level, a frameless tool window, a modal dialog and the monitors.
fn window_control() -> impl View {
    let win = use_window();
    let on_top = signal(false);
    let title_bar = signal(true);
    let tool_open = signal(false);
    let dialog_open = signal(false);
    let answer = signal(String::from("–"));
    effect(move || {
        win.set_level(if on_top.get() {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        })
    });
    effect(move || win.set_decorations(title_bar.get()));
    let monitors = move || {
        // `win.monitor()` is reactive: the list is read again when the window moves.
        let here = win.monitor();
        let list = deltaui::monitors();
        if list.is_empty() {
            return "No monitors reported (web, phones, tests).".to_string();
        }
        list.iter()
            .map(|m| {
                let size = m.logical_size();
                format!(
                    "{}{}: {} × {} px, scale {}, {}{}",
                    if Some(m) == here.as_ref() { "▸ " } else { "" },
                    m.name.as_deref().unwrap_or("monitor"),
                    m.size.0,
                    m.size.1,
                    m.scale_factor,
                    format_args!("{:.0} × {:.0} logical", size.width, size.height),
                    m.refresh_rate
                        .map(|r| format!(", {r:.0} Hz"))
                        .unwrap_or_default(),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    card(column((
        text("Window control").bold(),
        wrap((
            button(text(move || {
                if win.is_fullscreen() {
                    "Leave fullscreen"
                } else {
                    "Fullscreen"
                }
            }))
            .on_click(move || win.set_fullscreen(!win.is_fullscreen())),
            button("Tool window").on_click(move || tool_open.set(true)),
            button("Modal dialog").on_click(move || dialog_open.set(true)),
        ))
        .style(|s| s.gap(8.0)),
        wrap((
            checkbox(on_top, "Always on top"),
            checkbox(title_bar, "Title bar"),
        ))
        .style(|s| s.gap(16.0)),
        text(move || format!("Dialog answer: {}", answer.get())),
        text(monitors).wrap().muted(),
        window(
            tool_open,
            WindowOptions::new("Tool")
                .size(220.0, 140.0)
                .decorations(false)
                .level(WindowLevel::AlwaysOnTop)
                .icon(tool_icon()),
            || {
                column((
                    window_drag_area(
                        row((
                            text("Tool").bold().flex(1.0),
                            icon_button(Icon::Close, "Close").on_click(close_window),
                        ))
                        .style(|s| {
                            s.padding_each(4.0, 4.0, 4.0, 12.0)
                                .background(theme().control)
                        }),
                    ),
                    text("No system title bar: drag the bar above to move, double-click it to maximize.")
                        .wrap()
                        .style(|s| s.padding(12.0)),
                ))
            },
        ),
        window(
            dialog_open,
            WindowOptions::new("Confirm")
                .size(300.0, 120.0)
                .resizable(false)
                .modal(true),
            move || {
                let pick = move |a: &'static str| {
                    move || {
                        answer.set(a.to_string());
                        close_window();
                    }
                };
                column((
                    text("The main window takes no input while this one is open.").wrap(),
                    row((spacer(), button("No").on_click(pick("No")), button("Yes").on_click(pick("Yes"))))
                        .style(|s| s.gap(8.0)),
                ))
                .style(|s| s.padding(16.0).gap(16.0))
            },
        ),
    ))
    .style(|s| s.gap(10.0)))
}

/// A 32 × 32 icon drawn in code: a diagonal gradient with round corners.
fn tool_icon() -> WindowIcon {
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32u32 {
        for x in 0..32u32 {
            let corner = |c: u32| c.min(31 - c);
            let inside = corner(x) + corner(y) >= 3;
            let t = (x + y) * 255 / 62;
            rgba.extend_from_slice(&[t as u8, 120, 255 - t as u8, if inside { 255 } else { 0 }]);
        }
    }
    WindowIcon::from_rgba(rgba, 32, 32).expect("32 × 32 RGBA")
}
