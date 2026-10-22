//! Visuals & media.

use super::*;

/// A procedural picture, so the gallery needs no image files.
fn demo_image(hue: u32) -> ImageSource {
    let (w, h) = (320u32, 200u32);
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let t = (x as f32 / w as f32 + y as f32 / h as f32) / 2.0;
            let rings = (((x as f32 - 160.0).hypot(y as f32 - 100.0)) / 14.0).sin() * 0.5 + 0.5;
            let base = [
                [236.0, 72.0, 153.0],
                [59.0, 130.0, 246.0],
                [34.0, 197.0, 94.0],
                [245.0, 158.0, 11.0],
            ][(hue % 4) as usize];
            for c in base {
                pixels.push((c * (0.45 + 0.55 * t) * (0.8 + 0.2 * rings)).min(255.0) as u8);
            }
            pixels.push(255);
        }
    }
    ImageSource::from_rgba8(w, h, pixels)
}

pub fn visuals() -> impl View {
    let color = signal(rgb(59, 130, 246));
    let upload = signal(Some(0.35f64));
    let done = signal(2usize);
    let unread = signal(3u32);
    let loading = signal(true);
    let lightbox_open = signal(false);
    let images: Vec<ImageSource> = (0..4).map(demo_image).collect();
    let slides = images.clone();
    let viewer_image = images[1].clone();
    let box_image = images[3].clone();
    interval_while(
        crate::page_visible(crate::Page::Visuals),
        Duration::from_millis(120),
        move || {
            upload.update(|u| {
                *u = u.map(|v| if v >= 1.0 { 0.0 } else { v + 0.01 });
            })
        },
    );
    ui! {
        page("Visuals & media",
            "Color picker, avatars, skeletons, progress, badges, timeline, carousel, image viewer.",
        ) {
            column {
                style { gap: 16.0 },
                wrap(gap: 16.0) {
                    card {
                        column {
                            style { gap: 10.0 },
                            text("Color picker").bold(),
                            color_picker(color).alpha().swatches([
                                rgb(239, 68, 68),
                                rgb(245, 158, 11),
                                rgb(34, 197, 94),
                                rgb(59, 130, 246),
                                rgb(139, 92, 246),
                            ]),
                            text("{color.get().to_rgba8():?}", style: { color: theme().text_muted }),
                        }
                    },
                    card {
                        column {
                            style { gap: 12.0 },
                            text("Avatars and badges").bold(),
                            row {
                                style { gap: 14.0 },
                                avatar("Ada Lovelace"),
                                avatar("Grace Hopper").size(48.0),
                                badged(avatar("Linus Torvalds")).dot(|| true),
                                badged(button("Inbox")).count(move || unread.get()),
                            },
                            avatar_group(["Ada L", "Grace H", "Linus T", "Alan T", "Edsger D"], 3),
                            row {
                                style { gap: 8.0 },
                                button("+1", on_click: move || unread.update(|n| *n += 1)),
                                button("Clear", on_click: move || unread.set(0)),
                            },
                            text("Progress").bold(),
                            row {
                                style { gap: 16.0 },
                                circular_progress(move || upload.get()).label(),
                                circular_progress(|| None).size(32.0),
                                circular_progress(move || upload.get()).size(24.0).thickness(3.0),
                            },
                            segmented_progress(move || done.get(), 5, style: { width: cap(240.0) }),
                            row {
                                style { gap: 8.0 },
                                button("Back", on_click: move || done.update(|d| *d = d.saturating_sub(1))),
                                button("Next", on_click: move || done.update(|d| *d = (*d + 1).min(5))),
                            },
                        }
                    },
                },
                wrap(gap: 16.0) {
                    card {
                        column {
                            style { gap: 12.0 },
                            row {
                                style { gap: 8.0, width: cap(300.0) },
                                text("Skeleton").bold(),
                                spacer(),
                                checkbox(loading, "Loading"),
                            },
                            if loading.get() {
                                row {
                                    style { gap: 12.0 },
                                    skeleton_circle(44.0),
                                    column {
                                        style { gap: 8.0 },
                                        skeleton().width(180.0),
                                        skeleton().width(120.0).height(12.0),
                                    },
                                }
                            },
                            if !loading.get() {
                                row {
                                    style { gap: 12.0 },
                                    avatar("Ada Lovelace").size(44.0),
                                    column {
                                        text("Ada Lovelace").bold(),
                                        text("First programmer", style: { color: theme().text_muted }),
                                    },
                                }
                            },
                            skeleton_text(3, style: { width: cap(300.0) }),
                        }
                    },
                    card {
                        column {
                            style { gap: 12.0 },
                            text("Timeline").bold(),
                            timeline([
                                TimelineItem::new("Order placed").time("09:12").kind(BannerKind::Success),
                                TimelineItem::new("Payment failed")
                                    .time("09:14")
                                    .detail("Card declined, retrying")
                                    .kind(BannerKind::Error),
                                TimelineItem::new("Packed").time("Yesterday").icon(Icon::Check),
                                TimelineItem::new("Out for delivery").time("Today"),
                            ]),
                        }
                    },
                },
                wrap(gap: 16.0) {
                    card {
                        column {
                            style { gap: 10.0 },
                            text("Carousel").bold(),
                            carousel(slides.len(),
                                move |i| {
                                    let image = slides[i].clone();
                                    deltaui::image(move || image.clone()).fit(Fit::Cover)
                                },
                                height: 200.0,
                                autoplay: Duration::from_secs(5),
                                style: { width: cap(360.0) },
                            ),
                        }
                    },
                    card {
                        column {
                            style { gap: 10.0 },
                            row {
                                style { width: cap(360.0) },
                                text("Image viewer").bold(),
                                spacer(),
                                button("Open as dialog", on_click: move || lightbox_open.set(true)),
                            },
                            image_viewer(move || viewer_image.clone(), style: { size: (cap(360.0), 220.0) }),
                            text("Drag to pan, pinch or Ctrl+wheel to zoom, double-click to zoom.",
                                style: { color: theme().text_muted },
                            ).wrap(),
                        }
                    },
                },
                lightbox(lightbox_open, move || box_image.clone()),
            }
        }
    }
}
