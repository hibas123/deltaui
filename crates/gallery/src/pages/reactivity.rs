//! Reactivity.

use super::*;

pub fn reactivity() -> impl View {
    // suspense: the fallback shows until the resource inside has loaded for the first time;
    // reloads keep the content and only the spinner appears.
    let version = signal(1u32);
    // tween: a signal that glides to its target.
    let wide = signal(false);
    let width = tween(Duration::from_millis(350), Easing::EaseInOut, move || {
        if wide.get() { 320.0 } else { 90.0 }
    });
    // timeout: runs once after a delay.
    let reminded = signal(false);
    let remind = move || {
        reminded.set(true);
        timeout(Duration::from_secs(2), move || {
            reminded.set(false);
            toast("Two seconds are over");
        });
    };

    let profile = move || {
        let data = resource(
            move || version.get(),
            |v| async move {
                sleep(Duration::from_millis(1200)).await;
                format!("Profile, loaded {v} time(s)")
            },
        );
        ui! {
            row(align: Align::Center) {
                style { gap: 10.0 },
                text(move || data.get().unwrap_or_default()).font_size(18.0),
                if data.loading() { spinner() },
            }
        }
    };

    ui! {
        page("Reactivity", "Helpers around signals: suspense, tweens, timeouts and cursor areas.") {
            column {
                card {
                    column {
                        style { gap: 10.0, width: cap(420.0) },
                        text("suspense").bold(),
                        suspense(|| skeleton_text(2), profile),
                        button("Reload", on_click: move || version.update(|v| *v += 1)),
                    }
                },
                card {
                    column {
                        style { gap: 10.0, width: cap(420.0) },
                        text("tween").bold(),
                        container(empty()).style(move |s| {
                            s.width(width.get().min(cap(380.0)))
                                .height(24.0)
                                .radius(6.0)
                                .background(theme().accent)
                        }),
                        button("Toggle", on_click: move || wide.update(|w| *w = !*w)),
                    }
                },
                card {
                    column {
                        style { gap: 10.0, width: cap(420.0) },
                        text("timeout").bold(),
                        button("Remind me in 2 s",
                            on_click: remind,
                            disabled: move || reminded.get(),
                        ),
                        if reminded.get() { text("Waiting…", style: { color: theme().text_muted }) },
                    }
                },
                card {
                    column {
                        style { gap: 10.0, width: cap(420.0) },
                        text("cursor_area").bold(),
                        row(align: Align::Center) {
                            style { gap: 10.0 },
                            cursor_area(deltaui::masonry::core::CursorIcon::ColResize)
                                .style(|s| s.width(10.0).height(28.0).radius(3.0).background(theme().border)),
                            text("The pointer turns into a resize cursor over the bar.",
                                style: { color: theme().text_muted },
                            ).wrap().flex(1.0),
                        },
                    }
                },
            }
        }
    }
}
