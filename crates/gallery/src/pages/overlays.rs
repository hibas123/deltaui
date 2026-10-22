//! Overlays.

use super::*;

pub fn overlays() -> impl View {
    let dialog = signal(false);
    let menu_open = signal(false);
    let last = signal(String::from("nothing yet"));
    let menu = ui! { button("Options", on_click: move || menu_open.update(|o| *o = !*o)) }.build();
    let anchor = menu.id();
    ui! {
        page("Overlays",
            "Modal dialogs and popovers live in their own layer. Click outside or press Escape to close.",
        ) {
            column {
                wrap(gap: 8.0) {
                    button("Open dialog", on_click: move || dialog.set(true), style: primary_style),
                    menu,
                    button("Send a notification", on_click: move || {
                        spawn_local(async move {
                            // Asks the first time (Android 13+); desktop platforms have none yet.
                            if deltaui::request_notification_permission().await
                                && deltaui::notify(
                                    deltaui::Notification::new("deltaui gallery")
                                        .body("This is a system notification.")
                                        .id(1),
                                )
                            {
                                last.set("notification sent".into());
                            } else {
                                last.set("notifications are not available or not allowed".into());
                            }
                        });
                    }),
                },
                text("Last choice: {last}").wrap(),
                modal(dialog, move || ui! {
                    container.style(|s| dialog_style(s.padding(20.0))) {
                        column {
                            style { gap: 12.0, width: cap(340.0) },
                            text("Delete everything?").font_size(18.0).bold().style(dialog_title_style),
                            text("This dialog is a modal layer above the app.",
                                style: { color: theme().text_muted },
                            ),
                            row {
                                spacer(),
                                button("Cancel", on_click: move || {
                                    last.set("cancel".into());
                                    dialog.set(false);
                                }),
                                button("Delete",
                                    on_click: move || {
                                        last.set("delete".into());
                                        dialog.set(false);
                                    },
                                    style: {
                                        background: theme().danger,
                                        border_color: theme().danger,
                                        color: theme().on_accent,
                                    },
                                ),
                            },
                        }
                    }
                }),
                popover(menu_open, anchor, move || {
                    let item = move |label: &'static str| ui! {
                        button(label,
                            on_click: move || {
                                last.set(label.to_lowercase());
                                menu_open.set(false);
                            },
                            style: {
                                fill_width,
                                background: Color::TRANSPARENT,
                                border: (0.0, Color::TRANSPARENT),
                                hovered { background: theme().control_hover },
                            },
                        )
                    };
                    ui! {
                        card(style: { padding: 6.0, shadow: (0.0, 8.0, 24.0, rgba(0, 0, 0, 120)) }) {
                            column {
                                style { gap: 2.0, width: 160.0 },
                                item("Copy"),
                                item("Paste"),
                                item("Duplicate"),
                            }
                        }
                    }
                }),
            }
        }
    }
}
