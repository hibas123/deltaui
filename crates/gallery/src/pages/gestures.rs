//! Gestures & drag and drop.

use super::*;

pub fn gestures() -> impl View {
    use deltaui::kurbo::{Circle, Line, Point, Rect, Stroke, Vec2};
    use deltaui::layout::Length;

    // Pan & zoom canvas.
    let offset = signal(Vec2::ZERO);
    let zoom = signal(1.0f64);
    let board = ui! {
        deltaui::canvas(
            move |p, size| {
                let t = theme();
                let bounds = Rect::from_origin_size(Point::ZERO, size);
                let radii = t.corner_radius(t.radius_large()).radii_inset(Length::ZERO);
                let (o, z) = (offset.get(), zoom.get());
                let grid = 40.0 * z;
                let stroke = Stroke::new(1.0);
                p.with_clip(bounds.to_rounded_rect(radii), |p| {
                    p.fill_rect(bounds, t.input_background);
                    let mut x = o.x.rem_euclid(grid);
                    while x < size.width {
                        p.stroke(Line::new((x, 0.0), (x, size.height)), &stroke, t.border).draw();
                        x += grid;
                    }
                    let mut y = o.y.rem_euclid(grid);
                    while y < size.height {
                        p.stroke(Line::new((0.0, y), (size.width, y)), &stroke, t.border).draw();
                        y += grid;
                    }
                    p.fill(Circle::new(bounds.center() + o, 30.0 * z), t.accent).draw();
                });
            },
            style: { size: (cap(460.0), 220.0), rounded_large },
            on_drag: move |d| offset.update(|o| *o += d.delta),
            on_pinch: move |p| zoom.update(|z| *z = (*z * p.scale).clamp(0.2, 8.0)),
            on_tap: move |t| {
                if t.count >= 2 {
                    batch(|| {
                        offset.set(Vec2::ZERO);
                        zoom.set(1.0);
                    });
                }
            },
        )
    };

    // Sortable list with a trash target.
    let tasks = signal(vec!["Design", "Build", "Test", "Ship", "Celebrate"]);
    let trash_over = signal(false);
    let task_row = move |task: &'static str| {
        let over = signal(false);
        ui! {
            container(
                draggable: move || task,
                drag_preview: move || ui! {
                    container {
                        style {
                            padding_xy: (12.0, 6.0),
                            rounded,
                            background: theme().accent,
                            color: theme().on_accent,
                            shadow: (0.0, 6.0, 16.0, rgba(0, 0, 0, 100)),
                        },
                        text(task),
                    }
                },
                // The dragged item takes this one's place: in front of it when dragged up,
                // behind it when dragged down (so the last place can be reached).
                drop_target: move |dragged: &'static str| {
                    tasks.update(|list| {
                        let at = |id: &str| list.iter().position(|t| *t == id);
                        if let (Some(from), Some(to)) = (at(dragged), at(task)) {
                            move_item(list, from, to);
                        }
                    });
                },
                drag_over: over,
            ) {
                style {
                    padding_xy: (12.0, 8.0),
                    fill_width,
                    rounded,
                    background: theme().control,
                    border: (1.0, if over.get() { theme().accent } else { theme().border }),
                },
                row {
                    text("::", style: { color: theme().text_muted }),
                    text(task),
                },
            }
        }
    };
    let trash = ui! {
        container(
            drop_target: move |dragged: &'static str| tasks.update(|l| l.retain(|t| *t != dragged)),
            drag_over: trash_over,
        ) {
            style {
                padding: 16.0,
                width: cap(200.0),
                rounded_large,
                border: (2.0, if trash_over.get() { theme().danger } else { theme().border }),
                color: if trash_over.get() { theme().danger } else { theme().text_muted },
            },
            text("Drop here to delete").wrap(),
        }
    };

    // Files from the OS.
    let win = use_window();
    let dropped = signal(Vec::<String>::new());
    on_file_drop(move |files| {
        for file in files {
            spawn_local(async move {
                let size = match file.read().await {
                    Ok(bytes) => format!("{} bytes", bytes.len()),
                    Err(error) => error,
                };
                dropped.update(|l| l.insert(0, format!("{} ({size})", file.name())));
            });
        }
    });
    let drop_text = move || {
        if win.is_file_hovering() {
            "Release to drop".to_string()
        } else if dropped.with(Vec::is_empty) {
            "Drag files from your file manager onto this window".to_string()
        } else {
            dropped.with(|l| l.iter().take(4).cloned().collect::<Vec<_>>().join("\n"))
        }
    };
    let drop_zone = ui! {
        container {
            style {
                padding: 16.0,
                width: cap(460.0),
                rounded_large,
                border: (2.0, if win.is_file_hovering() { theme().accent } else { theme().border }),
            },
            text(drop_text).wrap(),
        }
    };

    // Drag out to other apps: the task list as a text file.
    let exported = signal(String::new());
    let export = ui! {
        container(
            drag_out: move || {
                let list = tasks.get_untracked().join("\n");
                DragData::file_contents("tasks.txt", "text/plain", list.clone().into_bytes())
                    .with_text(list)
            },
            on_drag_out_end: move |dropped| {
                exported.set(if dropped { "Exported tasks.txt".into() } else { "Drag cancelled".into() })
            },
        ) {
            style {
                padding: 12.0,
                rounded_large,
                background: theme().accent,
                color: theme().on_accent,
            },
            text("Drag me to your desktop or an editor: tasks.txt").wrap(),
        }
    };

    ui! {
        page("Gestures & drop",
            "Drag to pan, pinch or Ctrl+wheel to zoom, double-tap to reset. Reorder by dragging.",
        ) {
            column {
                board,
                wrap(gap: 20.0) {
                    for task in tasks.get(), key = *task, style { gap: 6.0, width: cap(220.0) } {
                        task_row(task)
                    },
                    trash,
                },
                wrap(gap: 12.0) {
                    export,
                    text("{exported}", style: { color: theme().success }),
                },
                drop_zone,
            }
        }
    }
}
