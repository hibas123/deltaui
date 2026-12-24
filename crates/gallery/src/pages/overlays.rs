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
                            // Asks the first time (Android 13+, browsers); Linux and Windows
                            // need no permission, macOS has no notifications yet.
                            deltaui::request_notification_permission().await;
                            let sent = deltaui::notify(
                                deltaui::Notification::new("deltaui gallery")
                                    .body("This is a system notification.")
                                    .id(1),
                            );
                            last.set(match sent {
                                Ok(()) => "notification sent".into(),
                                Err(e) => format!("no notification: {e}"),
                            });
                        });
                    }),
                    button("Ask for a permission", on_click: move || {
                        // A runtime permission through deltaui's permission module (here the
                        // one notifications need; on the desktop everything is granted). A
                        // failure to ask is an error, not a "no".
                        use deltaui::permission::{Permission, try_request};
                        try_request(Permission::PostNotifications, move |answer| {
                            last.set(match answer {
                                Ok(true) => "permission granted".into(),
                                Ok(false) => "permission denied".into(),
                                Err(e) => format!("couldn't ask: {e}"),
                            });
                        });
                    }),
                    button("Copy an image", on_click: move || {
                        // A small gradient, as other apps get it: a PNG.
                        let (w, h) = (64u32, 32u32);
                        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
                        for y in 0..h {
                            for x in 0..w {
                                rgba.extend([(x * 4) as u8, (y * 8) as u8, 220, 255]);
                            }
                        }
                        if let Some(image) = deltaui::clipboard::ClipboardImage::new(w, h, rgba) {
                            deltaui::clipboard::write_image(image);
                            last.set("copied a 64 × 32 image".into());
                        }
                    }),
                    button("Paste an image", on_click: move || {
                        spawn_local(async move {
                            last.set(match deltaui::clipboard::read_image().await {
                                Some(i) => format!("pasted a {} × {} image", i.width, i.height),
                                None => "no image on the clipboard".into(),
                            });
                        });
                    }),
                },
                text("Last choice: {last}").wrap(),
                modal(dialog, move || ui! {
                    container.style(|s| dialog_style(s.padding(20.0))) {
                        column {
                            style { gap: 12.0, width: cap(340.0) },
                            text("Delete everything?").font_size(18.0).bold().style(dialog_title_style),
                            paragraph("This dialog is a modal layer above the app.",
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
