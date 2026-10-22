//! The gallery's pages. Each one is an ordinary component.

use crate::{cap, compact};
use deltaui::prelude::*;
use deltaui::{AnyView, ButtonView, IntoChild};

/// The title, an introduction and the page's content.
fn page(title: &'static str, intro: &'static str, content: impl IntoChild) -> impl View {
    ui! {
        column(align: Align::Start) {
            style { gap: 14.0, fill_width },
            text(title).font_size(26.0).bold(),
            text(intro, style: { color: theme().text_muted }).wrap(),
            content.into_child(),
        }
    }
}

fn primary_style(s: Style) -> Style {
    s.background(theme().accent)
        .border_color(theme().accent)
        .color(theme().on_accent)
        .hovered(|s| s.background(theme().accent_hover))
        .pressed(|s| s.background(theme().accent_active))
        .disabled(|s| {
            s.background(theme().control_disabled)
                .color(theme().text_disabled)
        })
}

// --- MARK: Counter

pub fn counter() -> impl View {
    let count = persisted("counter", 0i32);
    let doubled = memo(move || count.get() * 2);
    let big = memo(move || count.get().abs() >= 10);
    ui! {
        page("Counter", "Components run once. Only the text that depends on `count` updates.") {
            card {
                column(align: Align::Center) {
                    style { gap: 10.0, padding_xy: (24.0, 0.0) },
                    text("{count}").font_size(48.0).bold(),
                    text("doubled: {doubled}", style: { color: theme().text_muted }),
                    row {
                        button("−1", on_click: move || count.update(|c| *c -= 1)),
                        button("+1", on_click: move || count.update(|c| *c += 1), style: primary_style),
                        button("Reset", on_click: move || count.set(0), disabled: move || count.get() == 0),
                    },
                    if big.get() {
                        text("That's a big number!", style: { color: theme().warning })
                    },
                }
            }
        }
    }
}

// --- MARK: Inputs

pub fn inputs() -> impl View {
    let name = signal(String::from("Ada"));
    let bio = signal(String::new());
    let volume = signal(0.4);
    let notifications = signal(true);
    let newsletter = signal(false);
    let plan = signal("pro");
    let country = signal(0usize);
    let seats = signal(3i32);
    const COUNTRIES: [&str; 4] = ["Germany", "France", "Japan", "Brazil"];

    let summary = move || {
        format!(
            "{} · {} · {:.0}% volume · notifications {} · newsletter {} · {} plan · {} seats",
            name.get(),
            COUNTRIES[country.get()],
            volume.get() * 100.0,
            if notifications.get() { "on" } else { "off" },
            if newsletter.get() { "yes" } else { "no" },
            plan.get(),
            seats.get(),
        )
    };

    let label = |t: &'static str| ui! { text(t, style: { color: theme().text_muted }) };
    // Label and control side by side in a grid; on a small page the label sits above its control.
    let form = move || {
        dynamic(compact, move |compact: bool| {
            let rows: Vec<(&'static str, AnyView)> = vec![
                ("Name", ui! { text_input(name, placeholder: "Your name") }.into_any()),
                ("Country", select(country, COUNTRIES).into_any()),
                ("Volume", slider(volume, 0.0..=1.0).step(0.05).into_any()),
                // In a row, so the grid cell doesn't center it.
                ("Notifications", ui! { row { switch(notifications) } }.into_any()),
                (
                    "Plan",
                    radio_group(plan, [("free", "Free"), ("pro", "Pro"), ("team", "Team")])
                        .horizontal()
                        .into_any(),
                ),
                ("Seats", number_input(seats, 1..=50).step(1).into_any()),
                (
                    "Bio",
                    ui! { text_area(bio, placeholder: "Tell us about yourself", style: { height: 90.0 }) }
                        .into_any(),
                ),
            ];
            if compact {
                let stacked: Vec<AnyView> = rows
                    .into_iter()
                    .map(|(name, control)| {
                        let (name, control) = labelled(label(name), control);
                        ui! {
                            column {
                                style { gap: 4.0, fill_width },
                                name,
                                control,
                            }
                        }
                        .into_any()
                    })
                    .collect();
                ui! { column { style { gap: 10.0, fill_width }, ..stacked } }.into_any()
            } else {
                let mut cells = grid([Track::Px(130.0), Track::Fr(1.0)], [Track::Auto; 7]);
                for (row, (name, control)) in (0u16..).zip(rows) {
                    let (name, control) = labelled(label(name), control);
                    cells = cells.cell(0, row, name).cell(1, row, control);
                }
                cells.style(|s| s.gap(10.0).fill_width()).into_any()
            }
        })
    };
    ui! {
        page("Inputs", "Every control is bound two-way to a signal.") {
            column {
                card { form() },
                checkbox(newsletter, "Subscribe to the newsletter"),
                checkbox_demo(),
                progress(move || Some(volume.get()), style: { fill_width }),
                text(summary, style: { color: theme().accent }).wrap(),
                files_and_clipboard(),
            }
        }
    }
}

/// A group checkbox over three options: it shows the box state while only some are checked.
fn checkbox_demo() -> impl View {
    let options = [signal(true), signal(false), signal(false)];
    let [email, sms, push] = options;
    ui! {
        card {
            column {
                style { gap: 6.0, fill_width },
                checkbox_group(options, "Notify me about everything"),
                column {
                    style { gap: 6.0, padding_each: (0.0, 0.0, 0.0, 24.0) },
                    checkbox(email, "By email"),
                    checkbox(sms, "By text message"),
                    checkbox(push, "With push notifications"),
                },
            }
        }
    }
}

fn files_and_clipboard() -> impl View {
    let password = signal(String::new());
    let opened = signal(String::from("No file opened"));
    let pasted = signal(String::new());
    let open_file = move || {
        spawn_local(async move {
            let file = FileDialog::new()
                .title("Open a file")
                .filter("Text", &["txt", "md", "rs"])
                .open_file()
                .await;
            if let Some(file) = file {
                let size = file.read().await.map(|b| b.len()).unwrap_or(0);
                opened.set(format!("{} ({size} bytes)", file.name()));
            }
        });
    };
    // The built-in picker is what the system's dialog falls back to when it can't be shown
    // (no portal, waypipe, …); `.builtin()` asks for it directly.
    let open_builtin = move || {
        spawn_local(async move {
            let files = FileDialog::new()
                .title("Choose files (built-in picker)")
                .builtin()
                .open_files()
                .await;
            if !files.is_empty() {
                let names: Vec<_> = files.iter().map(|f| f.name().to_string()).collect();
                opened.set(format!("{} chosen: {}", files.len(), names.join(", ")));
            }
        });
    };
    let save_file = || {
        spawn_local(async {
            let saved = FileDialog::new()
                .file_name("notes.txt")
                .save("Saved from the deltaui gallery\n")
                .await;
            if saved {
                toast(Toast::success("Saved"));
            }
        });
    };
    let copy_length = move || {
        clipboard::write_text(format!("{} characters", password.get_untracked().len()));
        toast("Copied");
    };
    let paste = move || {
        spawn_local(async move {
            pasted.set(clipboard::read_text().await.unwrap_or_default());
        });
    };
    ui! {
        card {
            column {
                style { gap: 8.0, fill_width },
                text("Password, files and clipboard").bold(),
                password_input(password, placeholder: "Password"),
                text("{password.with(|p| p.chars().count())} characters",
                    style: { color: theme().text_muted },
                ),
                wrap(gap: 8.0) {
                    button("Open…", on_click: open_file),
                    button("Built-in picker…", on_click: open_builtin),
                    button("Save…", on_click: save_file),
                    button("Copy password length", on_click: copy_length),
                    button("Paste", on_click: paste),
                },
                text("{opened}"),
                text("Pasted: {pasted}"),
            }
        }
    }
}

// --- MARK: Layout

pub fn layout() -> impl View {
    let tab = signal(0usize);
    let tab_button = move |i: usize, label: &'static str| {
        ui! {
            button(label,
                on_click: move || tab.set(i),
                style: move |s| s.when(tab.get() == i, primary_style),
            )
        }
    };
    let swatch = |c: Color, label: &'static str| {
        ui! {
            container {
                style { padding: 14.0, background: c, rounded_large },
                text(label, style: { color: theme().on_accent }),
            }
        }
    };
    ui! {
        page("Layout", "Rows, columns, grids, overlays, tabs and split panes.") {
            column {
                row {
                    tab_button(0, "Grid"),
                    tab_button(1, "Overlay"),
                    tab_button(2, "Split"),
                },
                switcher(move || tab.get()) {
                    card {
                        uniform_grid(3, 2, style: { gap: 8.0, width: cap(480.0) })
                            .cell(0, 0, swatch(rgb(59, 130, 246), "1"))
                            .cell(1, 0, swatch(rgb(16, 185, 129), "2"))
                            .cell(2, 0, swatch(rgb(245, 158, 11), "3"))
                            .span(0, 1, 2, 1, swatch(rgb(239, 68, 68), "4 (spans two columns)"))
                            .cell(2, 1, swatch(rgb(139, 92, 246), "5"))
                    },
                    card {
                        zstack {
                            container {
                                style {
                                    size: (cap(240.0), 120.0),
                                    background: theme().control,
                                    rounded_large,
                                },
                                empty(),
                            },
                            badge("new", align_self: UnitPoint::TOP_RIGHT),
                            text("zstack: layered children", align_self: UnitPoint::CENTER),
                            text("bottom left",
                                align_self: UnitPoint::BOTTOM_LEFT,
                                style: { padding: 8.0 },
                            ),
                        }
                    },
                    card {
                        split(
                            ui! { center { text("Drag the divider →") } },
                            ui! { center { text("Right pane") } },
                            style: { size: (cap(480.0), 160.0) },
                        )
                        .fraction(0.4)
                    },
                },
                collapsible("Details (collapsible)", collapsed: true) {
                    text("Collapsible sections keep their content alive."),
                },
                divider(),
                row(align: Align::Center) {
                    spinner(),
                    text("A spinner, a divider above and selectable text below.").wrap().flex(1.0),
                },
                selectable_text("You can select and copy this text."),
            }
        }
    }
}

// --- MARK: To-dos

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Open,
    Done,
}

#[derive(Store, Clone)]
struct Todo {
    title: String,
    done: bool,
}

#[derive(Store, Clone)]
struct TodoState {
    filter: Filter,
    draft: String,
    #[store(nested)]
    todos: Vec<Todo>,
}

pub fn todos() -> impl View {
    let state = store(TodoState {
        filter: Filter::All,
        draft: String::new(),
        todos: vec![
            Todo {
                title: "Try the gallery".into(),
                done: true,
            },
            Todo {
                title: "Read the docs".into(),
                done: false,
            },
        ],
    });
    let add = move || {
        let title = state.draft.get_untracked().trim().to_string();
        if !title.is_empty() {
            batch(|| {
                state.todos.push(Todo { title, done: false });
                state.draft.set(String::new());
            });
        }
    };
    let visible = move || {
        let filter = state.filter.get();
        state.todos.with(|todos| {
            todos
                .iter()
                .copied()
                .filter(|t| match filter {
                    Filter::All => true,
                    Filter::Open => !t.done.get(),
                    Filter::Done => t.done.get(),
                })
                .collect::<Vec<_>>()
        })
    };
    let remaining = memo(move || {
        state
            .todos
            .with(|l| l.iter().filter(|t| !t.done.get()).count())
    });
    let filter_button = move |filter: Filter, label: &'static str| {
        ui! {
            button(label,
                on_click: move || state.filter.set(filter),
                style: move |s| s.when(state.filter.get() == filter, primary_style),
            )
        }
    };
    let todo_row = move |todo: TodoStore| {
        ui! {
            row(align: Align::Center) {
                checkbox(todo.done, move || todo.title.get()),
                spacer(),
                button("×", on_click: move || state.todos.retain(|t| *t != todo)),
            }
        }
    };

    ui! {
        page("To-dos", "A store with a nested list: editing one item only updates that item.") {
            card {
                column {
                    style { gap: 10.0, width: cap(480.0) },
                    row {
                        text_input(state.draft, placeholder: "What needs to be done?")
                            .on_submit(move |_| add())
                            .flex(1.0),
                        button("Add",
                            on_click: add,
                            disabled: move || state.draft.with(|d| d.trim().is_empty()),
                            style: primary_style,
                        ),
                    },
                    row {
                        filter_button(Filter::All, "All"),
                        filter_button(Filter::Open, "Open"),
                        filter_button(Filter::Done, "Done"),
                    },
                    for todo in visible(), key = *todo, style { gap: 6.0 } {
                        todo_row(todo)
                    },
                    text("{remaining} remaining", style: { color: theme().text_muted }),
                }
            }
        }
    }
}

// --- MARK: Big lists

pub fn lists() -> impl View {
    let count = signal(100_000usize);
    ui! {
        page("Big lists", "virtual_list only builds the rows that are visible.") {
            column {
                wrap(gap: 8.0) {
                    button("10", on_click: move || count.set(10)),
                    button("1 000", on_click: move || count.set(1_000)),
                    button("100 000", on_click: move || count.set(100_000)),
                    text("{count} rows"),
                },
                card {
                    virtual_list(
                        move || count.get(),
                        |i| ui! {
                            row {
                                style { padding_xy: (8.0, 6.0) },
                                text("#{i}", style: { width: 80.0, color: theme().text_muted }),
                                text("Row number {i}"),
                            }
                        },
                        style: { size: (cap(480.0), 360.0) },
                    )
                },
            }
        }
    }
}

// --- MARK: Async

const NAMES: [&str; 8] = [
    "Ada", "Grace", "Linus", "Margaret", "Ken", "Barbara", "Dennis", "Radia",
];

async fn fetch_user(id: usize) -> String {
    sleep(Duration::from_millis(500)).await;
    format!("User #{id}: {}", NAMES[id % NAMES.len()])
}

pub fn async_page() -> impl View {
    let user_id = signal(1usize);
    let user = resource(
        move || (user_id.get(), crate::refresh_tick()),
        |(id, _)| fetch_user(id),
    );
    let query = signal(String::new());
    let debounced_query = debounced(Duration::from_millis(250), move || query.get());
    let results = resource(
        move || debounced_query.get(),
        |q| async move {
            sleep(Duration::from_millis(200)).await;
            let q = q.to_lowercase();
            NAMES
                .iter()
                .copied()
                .filter(|n| n.to_lowercase().contains(&q))
                .collect::<Vec<_>>()
        },
    );
    let save = action(|name: String| async move {
        sleep(Duration::from_millis(900)).await;
        format!("Saved “{name}”")
    });
    let elapsed = signal(0u32);
    interval_while(
        crate::page_visible(crate::Page::Async),
        Duration::from_secs(1),
        move || elapsed.update(|e| *e += 1),
    );

    let user_text = move || user.get().unwrap_or_else(|| "Loading…".into());
    let search_text = move || match (results.get(), results.loading()) {
        (_, true) => "Searching…".to_string(),
        (Some(r), false) if r.is_empty() => "No matches".to_string(),
        (Some(r), false) => r.join(", "),
        (None, false) => String::new(),
    };

    ui! {
        page("Async", "Resources re-fetch and cancel stale requests; actions track pending state.") {
            column {
                card {
                    column {
                        style { gap: 10.0, width: cap(420.0) },
                        row(align: Align::Center) {
                            button("Previous", on_click: move || user_id.update(|id| *id = id.saturating_sub(1))),
                            text("id = {user_id}"),
                            button("Next", on_click: move || user_id.update(|id| *id += 1)),
                            if user.loading() { spinner() },
                        },
                        text(user_text).font_size(20.0),
                        row(align: Align::Center) {
                            button("Save",
                                on_click: move || {
                                    if let Some(name) = user.get() {
                                        save.dispatch(name);
                                    }
                                },
                                disabled: move || save.pending() || user.loading(),
                                style: primary_style,
                            ),
                            if save.pending() { spinner() },
                            text("{save.value().unwrap_or_default()}", style: { color: theme().success }),
                        },
                    }
                },
                card {
                    column {
                        style { gap: 8.0, width: cap(420.0) },
                        text_input(query, placeholder: "Search (debounced)…"),
                        text(search_text, style: { color: theme().text_muted }),
                    }
                },
                text("This page has been visible for {elapsed} s (interval_while).",
                    style: { color: theme().text_muted },
                ).wrap(),
            }
        }
    }
}

// --- MARK: Overlays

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

// --- MARK: Visuals & media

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

// --- MARK: Canvas

pub fn canvas() -> impl View {
    use deltaui::masonry::kurbo::{Circle, Point, Rect};
    let speed = signal(1.0);
    let t = signal(0.0f64);
    // Animate only while the page is visible: a hidden page shouldn't keep the app busy.
    interval_while(
        crate::page_visible(crate::Page::Canvas),
        Duration::from_millis(16),
        move || t.update(|t| *t += 0.016 * speed.get_untracked()),
    );
    let drawing = move |p: &mut deltaui::masonry::imaging::Painter<'_>,
                        size: deltaui::masonry::kurbo::Size| {
        let theme = theme();
        p.fill_rect(Rect::from_origin_size(Point::ZERO, size), theme.control);
        let t = t.get();
        let center = Point::new(size.width / 2.0, size.height / 2.0);
        for i in 0..12 {
            let angle = t + i as f64 * std::f64::consts::TAU / 12.0;
            let radius = size.height.min(size.width) * 0.35;
            let pos = Point::new(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            );
            let color = theme.accent.with_alpha(0.3 + 0.7 * (i as f32 / 12.0));
            p.fill(Circle::new(pos, 6.0 + i as f64), color).draw();
        }
    };
    ui! {
        page("Canvas", "Custom drawing re-runs when the signals it reads change (here: a timer).") {
            column {
                row(align: Align::Center) {
                    text("Speed"),
                    slider(speed, 0.0..=4.0, style: { width: cap(200.0) }),
                },
                card {
                    deltaui::canvas(drawing, style: { size: (cap(480.0), 300.0) })
                },
            }
        }
    }
}

// --- MARK: Windows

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

// --- MARK: Gestures & drag and drop

pub fn gestures() -> impl View {
    use deltaui::masonry::kurbo::{Circle, Line, Point, Rect, Stroke, Vec2};

    // Pan & zoom canvas.
    let offset = signal(Vec2::ZERO);
    let zoom = signal(1.0f64);
    let board = ui! {
        deltaui::canvas(
            move |p, size| {
                let t = theme();
                p.fill_rect(Rect::from_origin_size(Point::ZERO, size), t.input_background);
                let (o, z) = (offset.get(), zoom.get());
                let grid = 40.0 * z;
                let stroke = Stroke::new(1.0);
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
                let center = Point::new(size.width / 2.0, size.height / 2.0) + o;
                p.fill(Circle::new(center, 30.0 * z), t.accent).draw();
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

// --- MARK: SVG icons (Lucide, ISC license)

const ICON_SAVE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/><path d="M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7"/><path d="M7 3v4a1 1 0 0 0 1 1h7"/></svg>"#;
const ICON_TRASH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg>"#;
const ICON_SEARCH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"#;
const LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 40"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#60a5fa"/><stop offset="1" stop-color="#a855f7"/></linearGradient></defs><rect x="2" y="2" width="36" height="36" rx="9" fill="url(#g)"/><path d="M12 28V12l16 16V12" fill="none" stroke="#fff" stroke-width="3.5" stroke-linecap="round" stroke-linejoin="round"/><text x="46" y="27" font-size="18" font-family="sans-serif" fill="currentColor">native</text></svg>"##;

fn icon_button(svg: &'static str, label: &'static str) -> ButtonView {
    button(ui! {
        row {
            style { gap: 6.0 },
            svg_icon(svg, style: { size: (18.0, 18.0) }),
            text(label),
        }
    })
}

// --- MARK: Menus, tabs, tooltips, toasts

#[derive(Clone, Copy, PartialEq, Debug)]
enum Align3 {
    Left,
    Center,
    Right,
}

pub fn menus() -> impl View {
    let log = signal(String::from("nothing yet"));
    let word_wrap = signal(true);
    let align = signal(Align3::Left);
    let tab = signal(0);
    let say = move |what: &'static str| move || log.set(what.into());
    let wrap_text = move || if word_wrap.get() { "on" } else { "off" };
    ui! {
        page("Menus & tabs", "Menus, SVG icons, tooltips, toasts and tabs.") {
            column(align: Align::Start) {
                style { gap: 16.0 },
                card(style: { padding: 4.0 }) {
                    menu_bar()
                        .menu("File", move || {
                            menu()
                                .item(
                                    menu_item("Save")
                                        .icon(Icon::svg(ICON_SAVE))
                                        .shortcut(Shortcut::cmd_or_ctrl("s")),
                                    say("save"),
                                )
                                .item(
                                    menu_item("Find")
                                        .icon(Icon::svg(ICON_SEARCH))
                                        .shortcut(Shortcut::cmd_or_ctrl("f")),
                                    say("find"),
                                )
                                .item(menu_item("Open…").shortcut(Shortcut::cmd_or_ctrl("o")), say("open"))
                                .submenu("Open recent", move || {
                                    menu().item("notes.md", say("notes.md")).item("plan.md", say("plan.md"))
                                })
                                .separator()
                                .item(menu_item("Close").disabled(|| true), say("close"))
                        })
                        .menu("Edit", move || {
                            menu()
                                .item(menu_item("Undo").shortcut(Shortcut::cmd_or_ctrl("z")), say("undo"))
                                .item(
                                    menu_item("Redo").shortcut(Shortcut::cmd_or_ctrl("z").shift()),
                                    say("redo"),
                                )
                        })
                        .menu("View", move || {
                            menu()
                                .check("Word wrap", word_wrap)
                                .separator()
                                .submenu("Align", move || {
                                    menu()
                                        .radio("Left", align, Align3::Left)
                                        .radio("Center", align, Align3::Center)
                                        .radio("Right", align, Align3::Right)
                                })
                        })
                },
                wrap(gap: 12.0) {
                    card(context_menu: move || {
                        menu()
                            .item(menu_item("Save").icon(Icon::svg(ICON_SAVE)), say("save"))
                            .item("Copy", say("copy"))
                            .item("Paste", say("paste"))
                            .item(menu_item("Delete").icon(Icon::svg(ICON_TRASH)), say("delete"))
                            .separator()
                            .check("Word wrap", word_wrap)
                    }) {
                        text("Right-click me (or long-press, or Menu key)").wrap()
                    },
                    menu_button("Export", move || {
                        menu().item("PNG", say("export png")).item("SVG", say("export svg"))
                    }),
                    button("Hover me", tooltip: "Tooltips also show on keyboard focus"),
                },
                text("Last action: {log} · word wrap {wrap_text()} · align {align.get():?}",
                    style: { color: theme().text_muted },
                ).wrap(),
                wrap(gap: 8.0) {
                    icon_button(ICON_SAVE, "Save").on_click(|| toast("Saved")),
                    icon_button(ICON_TRASH, "Delete", style: {
                        color: theme().danger,
                        hovered { background: theme().control_hover },
                    }),
                    button(tooltip: "Search") { svg_icon(ICON_SEARCH, style: { size: (18.0, 18.0) }) },
                    deltaui::svg(LOGO).height(32.0).alt("deltaui logo"),
                },
                wrap(gap: 8.0) {
                    button("Info toast", on_click: || toast("Saved to notes.md")),
                    button("Success", on_click: || toast(Toast::success("Upload finished"))),
                    button("With action", on_click: move || {
                        toast(Toast::new("3 files deleted").action("Undo", say("undo delete")))
                    }),
                    button("Error", on_click: || toast(Toast::error("Couldn't reach the server"))),
                },
                card(style: { width: cap(520.0) }) {
                    tabs(tab)
                        .tab("General", || {
                            let name = signal(String::from("Ada"));
                            ui! {
                                column {
                                    style { gap: 6.0, padding_xy: (0.0, 8.0) },
                                    text("Display name"),
                                    text_input(name),
                                }
                            }
                        })
                        .tab("Appearance", || ui! {
                            text("Panels are built when first shown and keep their state.",
                                style: { padding_xy: (0.0, 8.0) },
                            )
                        })
                        .tab("About", || ui! {
                            text("deltaui gallery", style: { padding_xy: (0.0, 8.0) })
                        })
                },
            }
        }
    }
}

// --- MARK: Table & tree

#[derive(Clone, PartialEq, Debug)]
struct FileRow {
    name: String,
    kind: &'static str,
    size: u64,
}

fn human_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1 << 20) as f64),
        b if b >= 1 << 10 => format!("{:.1} KB", b as f64 / (1 << 10) as f64),
        b => format!("{b} B"),
    }
}

fn folder_children(path: &str) -> Vec<String> {
    let depth = path.matches('/').count();
    if depth >= 4 || path.ends_with(".txt") {
        return Vec::new();
    }
    let mut out: Vec<String> = (1..=3).map(|i| format!("{path}/folder {i}")).collect();
    out.extend((1..=2).map(|i| format!("{path}/file {i}.txt")));
    out
}

pub fn table_tree() -> impl View {
    // The fixed columns shrink on a phone, so the name keeps some room.
    let phone = use_window().size().width < crate::NARROW;
    let (kind_width, size_width) = if phone { (70.0, 65.0) } else { (110.0, 100.0) };
    let kinds = ["Document", "Image", "Archive", "Audio"];
    let files: Vec<FileRow> = (0..2000)
        .map(|i| FileRow {
            name: format!("file {i:04}.{}", ["md", "png", "zip", "ogg"][i % 4]),
            kind: kinds[i % 4],
            size: (i as u64 * 7919) % 5_000_000,
        })
        .collect();
    let files = signal(files);
    let selected = signal(None::<FileRow>);
    let selected_many = signal(Vec::<FileRow>::new());
    let selected_path = signal(None::<String>);
    let selected_paths = signal(Vec::<String>::new());
    ui! {
        page("Table & tree",
            "2000 virtualized rows: sort, resize, keyboard, double-click, right-click. Ctrl+click toggles, Shift+click and Shift+arrows select ranges, Ctrl+A selects all.") {
            column {
                style { gap: 12.0 },
            wrap(gap: 16.0) {
                card(style: { padding: 8.0 }) {
                    table(move || files.get(),
                        column: table_column("Name", |f: &FileRow| text(f.name.clone()).clip())
                            .sort_by_key(|f: &FileRow| f.name.clone()),
                        column: table_column("Kind", |f: &FileRow| text(f.kind).clip())
                            .width(kind_width)
                            .sort_by_key(|f: &FileRow| f.kind),
                        column: table_column("Size", |f: &FileRow| text(human_size(f.size)))
                            .width(size_width)
                            .sort_by_key(|f: &FileRow| f.size),
                        selection: selected,
                        multi_selection: selected_many,
                        on_activate: |f: FileRow| toast(format!("Opened {}", f.name)),
                        row_menu: move |f: FileRow| {
                            let name = f.name.clone();
                            menu()
                                .item("Open", move || toast(format!("Opened {name}")))
                                .item("Delete", move || {
                                    files.update(|all| all.retain(|x| *x != f));
                                    toast(Toast::new(format!("Deleted {}", f.name)))
                                })
                        },
                        style: { height: 380.0, width: cap(540.0) },
                    )
                },
                card(style: { padding: 8.0 }) {
                    tree(
                        || vec!["Home".to_string(), "Projects".to_string()],
                        |path: &String| folder_children(path),
                        |path: &String| {
                            let name = path.rsplit('/').next().unwrap_or(path).to_string();
                            let is_file = name.ends_with(".txt");
                            ui! { text(name, style: { when(is_file) { color: theme().text_muted } }) }
                        },
                        has_children: |path: &String| !path.ends_with(".txt"),
                        selection: selected_path,
                        multi_selection: selected_paths,
                        on_activate: |path: String| toast(format!("Opened {path}")),
                        style: { height: 380.0, width: cap(260.0) },
                    )
                },
            },
            text("{selected_many.get().len()} files and {selected_paths.get().len()} tree items selected",
                style: { color: theme().text_muted },
            ),
            }
        }
    }
}

// --- MARK: Forms

const LANGUAGES: [&str; 12] = [
    "C", "C++", "Elixir", "Go", "Haskell", "Java", "Kotlin", "OCaml", "Python", "Ruby", "Rust",
    "Zig",
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Plan {
    Free,
    Pro,
    Team,
    Enterprise,
}

pub fn forms() -> impl View {
    let form = Form::new();
    let name = signal(String::new());
    let email = signal(String::new());
    let password = signal(String::new());
    let language = signal(String::new());
    let plan = signal(Plan::Pro);
    let query = signal(String::new());
    let searched = signal(String::new());
    let picture = signal(None::<deltaui::DroppedFile>);
    let suggestions = |typed: &str| {
        let typed = typed.to_lowercase();
        LANGUAGES
            .iter()
            .filter(|l| !typed.is_empty() && l.to_lowercase().contains(&typed))
            .map(|l| l.to_string())
            .collect()
    };
    let create_account = move || {
        if form.submit() {
            toast(Toast::success(format!(
                "Welcome, {}!",
                name.get_untracked()
            )));
        }
    };
    let status = move || {
        if form.is_valid() {
            "Ready"
        } else {
            "Incomplete"
        }
    };
    let search_status = move || match searched.get() {
        q if q.is_empty() => "Type to search (runs when typing pauses)".to_string(),
        q => format!("Searching for “{q}”"),
    };
    let choose_picture = move || {
        spawn_local(async move {
            let file = FileDialog::new()
                .filter("Images", &["png", "jpg", "jpeg", "webp", "gif"])
                .open_file()
                .await;
            if file.is_some() {
                picture.set(file);
            }
        });
    };
    let picture_view = dynamic(
        move || picture.get().map(|f| f.name().to_string()),
        move |name| {
            let file = picture.get_untracked();
            match (name, file) {
                (Some(_), Some(file)) => ui! {
                    image_async(
                        move || async move { deltaui::ImageSource::from_file(&file).await },
                        fit: Fit::Cover,
                        on_error: |e| text(format!("Couldn't load: {e}")),
                        style: { size: (cap(240.0), 160.0), rounded_large },
                    )
                }
                .into_any(),
                _ => text("No picture yet").into_any(),
            }
        },
    );

    ui! {
        page("Forms", "Validated fields, dropdowns, a combobox, search and async images.") {
            column {
                style { gap: 16.0 },
                card {
                    column {
                        style { gap: 12.0, width: cap(420.0) },
                        field("Name", text_input(name))
                            .required()
                            .validate(&form, move || validate::required(&name.get())),
                        field("Email", text_input(email))
                            .required()
                            .help("We'll never share it.")
                            .validate(&form, move || validate::email(&email.get())),
                        field("Password", password_input(password))
                            .required()
                            .validate(&form, move || validate::min_length(&password.get(), 8)),
                        field("Favorite language",
                            ui! { combobox(language, suggestions, placeholder: "Start typing…") },
                        ),
                        field("Plan", dropdown(plan, [
                            DropdownOption::new(Plan::Free, "Free"),
                            DropdownOption::new(Plan::Pro, "Pro"),
                            DropdownOption::new(Plan::Team, "Team"),
                            DropdownOption::new(Plan::Enterprise, "Enterprise").disabled(),
                        ])),
                        row {
                            style { gap: 12.0 },
                            button("Create account", on_click: create_account, style: primary_style),
                            text(status, style: { color: theme().text_muted }),
                        },
                    }
                },
                card {
                    column {
                        style { gap: 8.0, width: cap(420.0) },
                        search_field(query,
                            placeholder: "Search the docs",
                            on_search: move |q| searched.set(q),
                        ),
                        text(search_status).wrap().style(|s| s.color(theme().text_muted)),
                    }
                },
                card {
                    column {
                        style { gap: 8.0 },
                        button("Choose a picture…", on_click: choose_picture),
                        picture_view,
                    }
                },
            }
        }
    }
}

// --- MARK: More widgets

#[derive(Clone, Copy, PartialEq, Debug)]
enum Layout3 {
    List,
    Grid,
    Board,
}

#[derive(Clone, PartialEq)]
struct Doc {
    id: u32,
    title: String,
}

/// Closable, addable and reorderable tabs over a list.
fn tabs_demo() -> impl View {
    let docs = signal(vec![
        Doc {
            id: 1,
            title: "main.rs".into(),
        },
        Doc {
            id: 2,
            title: "lib.rs".into(),
        },
        Doc {
            id: 3,
            title: "README.md".into(),
        },
    ]);
    let next_id = signal(4u32);
    let current = signal(Some(1u32));
    ui! {
        card {
            column {
                style { gap: 8.0, width: cap(560.0) },
                text("Dynamic tabs (close, add, drag to reorder)").bold(),
                dynamic_tabs(
                    move || docs.get(),
                    |d: &Doc| d.id,
                    |d: &Doc| d.title.clone(),
                    |d: Doc| text(format!("The contents of {}", d.title)),
                    current,
                    on_close: move |id| docs.update(|v| v.retain(|d| d.id != id)),
                    on_add: move || {
                        let id = next_id.get();
                        next_id.set(id + 1);
                        docs.update(|v| v.push(Doc { id, title: format!("untitled {id}") }));
                        current.set(Some(id));
                    },
                    on_reorder: move |from, to| docs.update(|v| {
                        let doc = v.remove(from);
                        v.insert(to, doc);
                    }),
                ),
                status_bar {
                    text("{docs.get().len()} tabs open"),
                    spacer(),
                    text("UTF-8", style: { color: theme().text_muted }),
                },
            }
        }
    }
}

/// A terminal that answers a few commands.
fn terminal_demo() -> impl View {
    let lines = signal(vec![
        TerminalLine::input("cargo build --release"),
        TerminalLine::muted("   Compiling deltaui v0.0.1"),
        TerminalLine::warning("warning: unused variable: `x`"),
        TerminalLine::success("    Finished `release` profile in 41.2s"),
        TerminalLine::info("Type `help` below."),
    ]);
    let run = move |command: String| {
        let reply = match command.trim() {
            "help" => vec![TerminalLine::output("commands: help, date, fail, clear")],
            "date" => vec![TerminalLine::output(format!("{}", Date::today()))],
            "fail" => vec![TerminalLine::error("error: could not compile `deltaui`")],
            "clear" => {
                lines.set(Vec::new());
                return;
            }
            other => vec![TerminalLine::error(format!("{other}: command not found"))],
        };
        lines.update(|l| {
            l.push(TerminalLine::input(command));
            l.extend(reply);
        });
    };
    ui! {
        column {
            style { gap: 8.0, width: cap(560.0) },
            text("Terminal").bold(),
            terminal(move || lines.get())
                .title("deltaui — bash")
                .height(180.0)
                .blink_while(crate::page_visible(crate::Page::More))
                .on_submit(run),
        }
    }
}

/// Growing lists, alerts, a calendar and a dropdown whose options depend on another field.
fn loading_and_dialogs() -> impl View {
    let shown = signal(5usize);
    let day = signal(Some(Date::today()));
    let country = signal("de");
    let city = signal("berlin");
    // The cities depend on the country; the options are computed again when it changes.
    let cities = move || -> Vec<DropdownOption<&'static str>> {
        match country.get() {
            "de" => vec![
                ("berlin", "Berlin"),
                ("hamburg", "Hamburg"),
                ("munich", "Munich"),
            ],
            "fr" => vec![("paris", "Paris"), ("lyon", "Lyon")],
            _ => vec![("madrid", "Madrid"), ("seville", "Seville")],
        }
        .into_iter()
        .map(|(value, label)| DropdownOption::new(value, label))
        .collect()
    };
    effect(move || {
        // Pick the first city of a newly chosen country.
        let first = match country.get() {
            "de" => "berlin",
            "fr" => "paris",
            _ => "madrid",
        };
        city.set(first);
    });
    // An action belongs to this component. A task spawned from the button's own click handler
    // would be cancelled when the button is replaced by the spinner.
    let loader = action(move |_: ()| async move {
        sleep(std::time::Duration::from_millis(700)).await;
        shown.update(|n| *n += 5);
    });
    let load = move || loader.dispatch(());
    let notify = move || {
        spawn_local(async move {
            alert("Backup finished")
                .detail("All 12 files were copied.")
                .await;
            toast("Alert closed");
        });
    };
    ui! {
        wrap(gap: 16.0) {
            card {
                column {
                    style { gap: 8.0, width: cap(260.0) },
                    text("A growing list").bold(),
                    text("Showing {shown} of 20", style: { color: theme().text_muted }),
                    for n in (1..=shown.get()).collect::<Vec<_>>(), key = *n {
                        text("Item {n}")
                    },
                    load_more(move || loader.pending(), move || shown.get() < 20, load),
                }
            },
            card {
                column {
                    style { gap: 8.0 },
                    text("Calendar").bold(),
                    calendar(day),
                }
            },
            card {
                column {
                    style { gap: 8.0, width: cap(220.0) },
                    text("Dependent dropdowns").bold(),
                    dropdown(country, [("de", "Germany"), ("fr", "France"), ("es", "Spain")]),
                    dropdown_dynamic(city, cities),
                    button("Show an alert", on_click: notify),
                }
            },
        }
    }
}

/// Icons, SVGs, dividers and placement.
fn small_widgets() -> impl View {
    let on = signal(false);
    ui! {
        card {
            column {
                style { gap: 12.0 },
                text("Icons, dividers and placement").bold(),
                wrap(gap: 12.0) {
                    icon_sized(Icon::Check, 28.0),
                    vertical_divider(),
                    icon_dynamic(move || if on.get() { Icon::Check } else { Icon::Close }),
                    vertical_divider(),
                    svg_dynamic(move || if on.get() { ICON_SAVE.into() } else { ICON_TRASH.into() })
                        .width(24.0),
                    vertical_divider(),
                    switch(on),
                    text("Switch the dynamic icons"),
                },
                container(style: {
                    size: (cap(320.0), 80.0),
                    border: (1.0, theme().border),
                    rounded,
                }) {
                    place(UnitPoint::BOTTOM_RIGHT, badge("bottom right")),
                },
            }
        }
    }
}

pub fn more_widgets() -> impl View {
    let layout = signal(Layout3::List);
    let wrap_text = signal(true);
    let (low, high) = (signal(20.0), signal(75.0));
    let tags = signal(vec!["rust".to_string(), "gui".to_string()]);
    let date = signal(Some(Date::today()));
    let time = signal(Time::new(9, 30));
    let page_number = signal(3usize);
    let step = signal(1usize);
    let section = signal(Some(0usize));
    let drawer_open = signal(false);
    let banner_shown = signal(true);
    let tasks = signal(vec![
        "Design the API",
        "Write the widgets",
        "Test everything",
        "Ship it",
    ]);
    let path = signal(vec!["Home", "Projects", "deltaui", "crates", "src"]);
    let log = signal(String::from("—"));
    let delete_files = move || {
        spawn_local(async move {
            let sure = confirm("Delete 3 files?")
                .detail("This can't be undone.")
                .danger()
                .confirm_label("Delete")
                .await;
            log.set(format!("delete confirmed: {sure}"));
        });
    };
    let rename = move || {
        spawn_local(async move {
            let name = prompt("Rename").default_text("notes.md").await;
            log.set(format!("rename: {name:?}"));
        });
    };
    let crumbs = move || {
        path.get()
            .into_iter()
            .enumerate()
            .map(|(i, p)| (i, p.to_string()))
            .collect()
    };

    ui! {
        page("More widgets", "Toolbar, dialogs, dates, rich text, sliders, tags, navigation helpers.") {
            column {
                style { gap: 16.0 },
                toolbar()
                    .button(Icon::svg(ICON_SAVE), "Save", move || toast("Saved"))
                    .button(Icon::svg(ICON_SEARCH), "Search", move || log.set("search".into()))
                    .separator()
                    .toggle(Icon::Check, "Wrap text", wrap_text)
                    .labeled(Icon::svg(ICON_TRASH), "Delete…", delete_files)
                    .spacer()
                    .view(segmented(layout, [
                        (Layout3::List, "List"),
                        (Layout3::Grid, "Grid"),
                        (Layout3::Board, "Board"),
                    ])),
                if banner_shown.get() {
                    banner(BannerKind::Info, "A new version is available.")
                        .action("Update", move || toast("Updating…"))
                        .on_dismiss(move || banner_shown.set(false))
                },
                breadcrumbs(crumbs, move |i| path.update(|p| p.truncate(i + 1))),
                card {
                    column {
                        style { gap: 8.0, width: cap(560.0) },
                        rich_text([
                            span("Rich text mixes "),
                            span("bold").bold(),
                            span(", "),
                            span("italic").italic(),
                            span(", "),
                            span("code").code(),
                            span(" and "),
                            span("links").link(move || log.set("link clicked".into())),
                            span(" in one wrapping paragraph."),
                        ]),
                        wrap(gap: 16.0) {
                            link("Rename…", rename),
                            text("Last action: {log}", style: { color: theme().text_muted }),
                        },
                    }
                },
                wrap(gap: 16.0) {
                    card {
                        column {
                            style { gap: 8.0 },
                            text("Dates").bold(),
                            date_picker(date),
                            time_input(time),
                            text("{date.get().map(|d| d.to_string()).unwrap_or_default()} at {time}"),
                        }
                    },
                    card {
                        column {
                            style { gap: 8.0, width: cap(280.0) },
                            text("Range and tags").bold(),
                            range_slider(low, high, 0.0..=100.0).step(1.0),
                            text("{low.get():.0} – {high.get():.0}"),
                            tag_input(tags),
                        }
                    },
                },
                wrap(gap: 16.0) {
                    card {
                        column {
                            style { gap: 8.0, width: cap(280.0) },
                            text("Reorder (drag or Alt+Up/Down)").bold(),
                            reorderable_list(tasks, |t: &&'static str| *t, |t: &'static str| text(t)),
                        }
                    },
                    card {
                        column {
                            style { gap: 12.0, width: cap(300.0) },
                            stepper(step, ["Account", "Profile", "Done"]),
                            row {
                                style { gap: 8.0 },
                                button("Back", on_click: move || step.update(|s| *s = s.saturating_sub(1))),
                                button("Next", on_click: move || step.update(|s| *s = (*s + 1).min(2))),
                            },
                            accordion(section)
                                .section("Shipping", || text("Standard, 3–5 days"))
                                .section("Payment", || text("Card ending in 4242")),
                            pagination(page_number, || 12),
                            button("Open drawer", on_click: move || drawer_open.set(true)),
                        }
                    },
                },
                tabs_demo(),
                terminal_demo(),
                loading_and_dialogs(),
                small_widgets(),
                drawer(drawer_open, Edge::Left, move || ui! {
                    column {
                        style { gap: 12.0 },
                        text("Drawer").font_size(18.0).bold(),
                        markdown("Slides in from the edge. Press **Escape** or click outside to close.\n\n- Inbox\n- Settings"),
                    }
                }),
            }
        }
    }
}

// --- MARK: Reactivity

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
