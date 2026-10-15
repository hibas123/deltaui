//! The gallery's pages. Each one is an ordinary component.

use nativegui::ButtonView;
use nativegui::prelude::*;

fn page(title: &'static str, intro: &'static str, content: impl View) -> impl View {
    column((
        text(title).font_size(26.0).bold(),
        text(intro).style(|s| s.color(theme().text_muted)),
        content,
    ))
    .align(Align::Start)
    .style(|s| s.gap(14.0).fill_width())
}

fn card(content: impl View) -> impl View {
    container(content).style(|s| {
        s.padding(16.0)
            .radius(theme().radius_large())
            .background(theme().surface)
            .border(1.0, theme().border)
    })
}

fn primary(label: &'static str) -> ButtonView {
    button(label)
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
    let count = signal(0i32);
    let doubled = memo(move || count.get() * 2);
    let big = memo(move || count.get().abs() >= 10);
    page(
        "Counter",
        "Components run once. Only the text that depends on `count` updates.",
        card(
            column((
                text(move || count.get().to_string()).font_size(48.0).bold(),
                text(move || format!("doubled: {}", doubled.get()))
                    .style(|s| s.color(theme().text_muted)),
                row((
                    button("−1").on_click(move || count.update(|c| *c -= 1)),
                    primary("+1")
                        .on_click(move || count.update(|c| *c += 1))
                        .style(primary_style),
                    button("Reset")
                        .on_click(move || count.set(0))
                        .disabled(move || count.get() == 0),
                )),
                show(
                    move || big.get(),
                    || text("That's a big number!").style(|s| s.color(theme().warning)),
                ),
            ))
            .align(Align::Center)
            .style(|s| s.gap(10.0).width(320.0)),
        ),
    )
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

    let label = |t: &'static str| text(t).style(|s| s.color(theme().text_muted));
    page(
        "Inputs",
        "Every control is bound two-way to a signal.",
        column((
            card(
                grid([Track::Px(130.0), Track::Fr(1.0)], [Track::Auto; 7])
                    .cell(0, 0, label("Name"))
                    .cell(1, 0, text_input(name).placeholder("Your name"))
                    .cell(0, 1, label("Country"))
                    .cell(1, 1, select(country, COUNTRIES))
                    .cell(0, 2, label("Volume"))
                    .cell(1, 2, slider(volume, 0.0..=1.0).step(0.05))
                    .cell(0, 3, label("Notifications"))
                    .cell(1, 3, switch(notifications))
                    .cell(0, 4, label("Plan"))
                    .cell(
                        1,
                        4,
                        radio_group(plan, [("free", "Free"), ("pro", "Pro"), ("team", "Team")])
                            .horizontal(),
                    )
                    .cell(0, 5, label("Seats"))
                    .cell(1, 5, number_input(seats, 1..=50).step(1))
                    .cell(0, 6, label("Bio"))
                    .cell(
                        1,
                        6,
                        text_area(bio)
                            .placeholder("Tell us about yourself")
                            .style(|s| s.height(90.0)),
                    )
                    .style(|s| s.gap(10.0).width(560.0)),
            ),
            checkbox(newsletter, "Subscribe to the newsletter"),
            progress(move || Some(volume.get())).style(|s| s.width(560.0)),
            text(summary).style(|s| s.color(theme().accent)),
            files_and_clipboard(),
        )),
    )
}

fn files_and_clipboard() -> impl View {
    let password = signal(String::new());
    let opened = signal(String::from("No file opened"));
    let pasted = signal(String::new());
    card(
        column((
            text("Password, files and clipboard").bold(),
            password_input(password).placeholder("Password"),
            text(move || format!("{} characters", password.with(|p| p.chars().count())))
                .style(|s| s.color(theme().text_muted)),
            row((
                button("Open…").on_click(move || {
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
                }),
                button("Save…").on_click(|| {
                    spawn_local(async {
                        let saved = FileDialog::new()
                            .file_name("notes.txt")
                            .save("Saved from the nativegui gallery\n")
                            .await;
                        if saved {
                            toast(Toast::success("Saved"));
                        }
                    });
                }),
                button("Copy password length").on_click(move || {
                    clipboard::write_text(format!("{} characters", password.get_untracked().len()));
                    toast("Copied");
                }),
                button("Paste").on_click(move || {
                    spawn_local(async move {
                        pasted.set(clipboard::read_text().await.unwrap_or_default());
                    });
                }),
            ))
            .style(|s| s.gap(8.0)),
            text(move || opened.get()),
            text(move || format!("Pasted: {}", pasted.get())),
        ))
        .style(|s| s.gap(8.0).width(560.0)),
    )
}

// --- MARK: Layout

pub fn layout() -> impl View {
    let tab = signal(0usize);
    let tab_button = move |i: usize, label: &'static str| {
        button(label)
            .on_click(move || tab.set(i))
            .style(move |s| s.when(tab.get() == i, primary_style))
    };
    let swatch = |c: Color, label: &'static str| {
        container(text(label).style(|s| s.color(rgb(255, 255, 255))))
            .style(move |s| s.padding(14.0).background(c).radius(theme().radius_large()))
    };
    page(
        "Layout",
        "Rows, columns, grids, overlays, tabs and split panes.",
        column((
            row((
                tab_button(0, "Grid"),
                tab_button(1, "Overlay"),
                tab_button(2, "Split"),
            )),
            switcher(
                move || tab.get(),
                (
                    card(
                        uniform_grid(3, 2)
                            .cell(0, 0, swatch(rgb(59, 130, 246), "1"))
                            .cell(1, 0, swatch(rgb(16, 185, 129), "2"))
                            .cell(2, 0, swatch(rgb(245, 158, 11), "3"))
                            .span(
                                0,
                                1,
                                2,
                                1,
                                swatch(rgb(239, 68, 68), "4 (spans two columns)"),
                            )
                            .cell(2, 1, swatch(rgb(139, 92, 246), "5"))
                            .style(|s| s.gap(8.0).width(480.0)),
                    ),
                    card(zstack((
                        container(empty()).style(|s| {
                            s.size(240.0, 120.0)
                                .background(theme().control)
                                .radius(theme().radius_large())
                        }),
                        badge("new").align_self(UnitPoint::TOP_RIGHT),
                        text("zstack: layered children").align_self(UnitPoint::CENTER),
                        text("bottom left")
                            .align_self(UnitPoint::BOTTOM_LEFT)
                            .style(|s| s.padding(8.0)),
                    ))),
                    card(
                        split(
                            center(text("Drag the divider →")),
                            center(text("Right pane")),
                        )
                        .fraction(0.4)
                        .style(|s| s.size(480.0, 160.0)),
                    ),
                ),
            ),
            collapsible(
                "Details (collapsible)",
                text("Collapsible sections keep their content alive."),
            )
            .collapsed(true),
            divider(),
            row((
                spinner(),
                text("A spinner, a divider above and selectable text below."),
            ))
            .align(Align::Center),
            selectable_text("You can select and copy this text."),
        )),
    )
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
        button(label)
            .on_click(move || state.filter.set(filter))
            .style(move |s| s.when(state.filter.get() == filter, primary_style))
    };

    page(
        "To-dos",
        "A store with a nested list: editing one item only updates that item.",
        card(
            column((
                row((
                    text_input(state.draft)
                        .placeholder("What needs to be done?")
                        .on_submit(move |_| add())
                        .flex(1.0),
                    primary("Add")
                        .on_click(add)
                        .disabled(move || state.draft.with(|d| d.trim().is_empty()))
                        .style(primary_style),
                )),
                row((
                    filter_button(Filter::All, "All"),
                    filter_button(Filter::Open, "Open"),
                    filter_button(Filter::Done, "Done"),
                )),
                for_each(
                    visible,
                    |t| *t,
                    move |todo: TodoStore| {
                        row((
                            checkbox(todo.done, move || todo.title.get()),
                            spacer(),
                            button("×").on_click(move || state.todos.retain(|t| *t != todo)),
                        ))
                        .align(Align::Center)
                    },
                )
                .style(|s| s.gap(6.0)),
                text(move || format!("{} remaining", remaining.get()))
                    .style(|s| s.color(theme().text_muted)),
            ))
            .style(|s| s.gap(10.0).width(480.0)),
        ),
    )
}

// --- MARK: Big lists

pub fn lists() -> impl View {
    let count = signal(100_000usize);
    page(
        "Big lists",
        "virtual_list only builds the rows that are visible.",
        column((
            row((
                button("10").on_click(move || count.set(10)),
                button("1 000").on_click(move || count.set(1_000)),
                button("100 000").on_click(move || count.set(100_000)),
                text(move || format!("{} rows", count.get())),
            ))
            .align(Align::Center),
            card(
                virtual_list(
                    move || count.get(),
                    |i| {
                        row((
                            text(format!("#{i}"))
                                .style(|s| s.width(80.0).color(theme().text_muted)),
                            text(format!("Row number {i}")),
                        ))
                        .style(|s| s.padding_xy(8.0, 6.0))
                    },
                )
                .style(|s| s.size(480.0, 360.0)),
            ),
        )),
    )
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
    let user = resource(move || user_id.get(), fetch_user);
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

    page(
        "Async",
        "Resources re-fetch and cancel stale requests; actions track pending state.",
        column((
            card(
                column((
                    row((
                        button("Previous")
                            .on_click(move || user_id.update(|id| *id = id.saturating_sub(1))),
                        text(move || format!("id = {}", user_id.get())),
                        button("Next").on_click(move || user_id.update(|id| *id += 1)),
                        show(move || user.loading(), spinner),
                    ))
                    .align(Align::Center),
                    text(move || user.get().unwrap_or_else(|| "Loading…".into())).font_size(20.0),
                    row((
                        primary("Save")
                            .on_click(move || {
                                if let Some(name) = user.get() {
                                    save.dispatch(name);
                                }
                            })
                            .disabled(move || save.pending() || user.loading())
                            .style(primary_style),
                        show(move || save.pending(), spinner),
                        text(move || save.value().unwrap_or_default())
                            .style(|s| s.color(theme().success)),
                    ))
                    .align(Align::Center),
                ))
                .style(|s| s.gap(10.0).width(420.0)),
            ),
            card(
                column((
                    text_input(query).placeholder("Search (debounced)…"),
                    text(move || match (results.get(), results.loading()) {
                        (_, true) => "Searching…".to_string(),
                        (Some(r), false) if r.is_empty() => "No matches".to_string(),
                        (Some(r), false) => r.join(", "),
                        (None, false) => String::new(),
                    })
                    .style(|s| s.color(theme().text_muted)),
                ))
                .style(|s| s.gap(8.0).width(420.0)),
            ),
            text(move || {
                format!(
                    "This page has been visible for {} s (interval_while).",
                    elapsed.get()
                )
            })
            .style(|s| s.color(theme().text_muted)),
        )),
    )
}

// --- MARK: Overlays

pub fn overlays() -> impl View {
    let dialog = signal(false);
    let menu_open = signal(false);
    let last = signal(String::from("nothing yet"));
    let menu = button("Options")
        .on_click(move || menu_open.update(|o| *o = !*o))
        .build();
    let anchor = menu.id();
    page(
        "Overlays",
        "Modal dialogs and popovers live in their own layer. Click outside or press Escape to close.",
        column((
            row((
                primary("Open dialog")
                    .on_click(move || dialog.set(true))
                    .style(primary_style),
                menu,
            )),
            text(move || format!("Last choice: {}", last.get())),
            modal(dialog, move || {
                card(
                    column((
                        text("Delete everything?").font_size(18.0).bold(),
                        text("This dialog is a modal layer above the app.")
                            .style(|s| s.color(theme().text_muted)),
                        row((
                            spacer(),
                            button("Cancel").on_click(move || {
                                last.set("cancel".into());
                                dialog.set(false);
                            }),
                            button("Delete")
                                .on_click(move || {
                                    last.set("delete".into());
                                    dialog.set(false);
                                })
                                .style(|s| {
                                    s.background(theme().danger)
                                        .border_color(theme().danger)
                                        .color(rgb(255, 255, 255))
                                }),
                        )),
                    ))
                    .style(|s| s.gap(12.0).width(340.0)),
                )
                .style(|s| s.shadow(0.0, 12.0, 32.0, rgba(0, 0, 0, 140)))
            }),
            popover(menu_open, anchor, move || {
                let item = move |label: &'static str| {
                    button(label)
                        .on_click(move || {
                            last.set(label.to_lowercase());
                            menu_open.set(false);
                        })
                        .style(|s| {
                            s.fill_width()
                                .background(Color::TRANSPARENT)
                                .border(0.0, Color::TRANSPARENT)
                                .hovered(|s| s.background(theme().control_hover))
                        })
                };
                card(
                    column((item("Copy"), item("Paste"), item("Duplicate")))
                        .style(|s| s.gap(2.0).width(160.0)),
                )
                .style(|s| s.padding(6.0).shadow(0.0, 8.0, 24.0, rgba(0, 0, 0, 120)))
            }),
        )),
    )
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
    page(
        "Visuals & media",
        "Color picker, avatars, skeletons, progress, badges, timeline, carousel, image viewer.",
        column((
            row((
                card(
                    column((
                        text("Color picker").bold(),
                        color_picker(color).alpha().swatches([
                            rgb(239, 68, 68),
                            rgb(245, 158, 11),
                            rgb(34, 197, 94),
                            rgb(59, 130, 246),
                            rgb(139, 92, 246),
                        ]),
                        text(move || format!("{:?}", color.get().to_rgba8()))
                            .style(|s| s.color(theme().text_muted)),
                    ))
                    .style(|s| s.gap(10.0)),
                ),
                card(
                    column((
                        text("Avatars and badges").bold(),
                        row((
                            avatar("Ada Lovelace"),
                            avatar("Grace Hopper").size(48.0),
                            badged(avatar("Linus Torvalds")).dot(|| true),
                            badged(button("Inbox")).count(move || unread.get()),
                        ))
                        .style(|s| s.gap(14.0)),
                        avatar_group(["Ada L", "Grace H", "Linus T", "Alan T", "Edsger D"], 3),
                        row((
                            button("+1").on_click(move || unread.update(|n| *n += 1)),
                            button("Clear").on_click(move || unread.set(0)),
                        ))
                        .style(|s| s.gap(8.0)),
                        text("Progress").bold(),
                        row((
                            circular_progress(move || upload.get()).label(),
                            circular_progress(|| None).size(32.0),
                            circular_progress(move || upload.get())
                                .size(24.0)
                                .thickness(3.0),
                        ))
                        .style(|s| s.gap(16.0)),
                        segmented_progress(move || done.get(), 5).style(|s| s.width(240.0)),
                        row((
                            button("Back")
                                .on_click(move || done.update(|d| *d = d.saturating_sub(1))),
                            button("Next").on_click(move || done.update(|d| *d = (*d + 1).min(5))),
                        ))
                        .style(|s| s.gap(8.0)),
                    ))
                    .style(|s| s.gap(12.0)),
                ),
            ))
            .align(Align::Start)
            .style(|s| s.gap(16.0)),
            row((
                card(
                    column((
                        row((
                            text("Skeleton").bold(),
                            spacer(),
                            checkbox(loading, "Loading"),
                        ))
                        .style(|s| s.gap(8.0).width(300.0)),
                        show(
                            move || loading.get(),
                            || {
                                row((
                                    skeleton_circle(44.0),
                                    column((
                                        skeleton().width(180.0),
                                        skeleton().width(120.0).height(12.0),
                                    ))
                                    .style(|s| s.gap(8.0)),
                                ))
                                .style(|s| s.gap(12.0))
                            },
                        ),
                        show(
                            move || !loading.get(),
                            || {
                                row((
                                    avatar("Ada Lovelace").size(44.0),
                                    column((
                                        text("Ada Lovelace").bold(),
                                        text("First programmer")
                                            .style(|s| s.color(theme().text_muted)),
                                    )),
                                ))
                                .style(|s| s.gap(12.0))
                            },
                        ),
                        skeleton_text(3).style(|s| s.width(300.0)),
                    ))
                    .style(|s| s.gap(12.0)),
                ),
                card(
                    column((
                        text("Timeline").bold(),
                        timeline([
                            TimelineItem::new("Order placed")
                                .time("09:12")
                                .kind(BannerKind::Success),
                            TimelineItem::new("Payment failed")
                                .time("09:14")
                                .detail("Card declined, retrying")
                                .kind(BannerKind::Error),
                            TimelineItem::new("Packed")
                                .time("Yesterday")
                                .icon(Icon::Check),
                            TimelineItem::new("Out for delivery").time("Today"),
                        ]),
                    ))
                    .style(|s| s.gap(12.0)),
                ),
            ))
            .align(Align::Start)
            .style(|s| s.gap(16.0)),
            row((
                card(
                    column((
                        text("Carousel").bold(),
                        carousel(slides.len(), move |i| {
                            let image = slides[i].clone();
                            nativegui::image(move || image.clone()).fit(Fit::Cover)
                        })
                        .height(200.0)
                        .autoplay(Duration::from_secs(5))
                        .style(|s| s.width(360.0)),
                    ))
                    .style(|s| s.gap(10.0)),
                ),
                card(
                    column((
                        row((
                            text("Image viewer").bold(),
                            spacer(),
                            button("Open as dialog").on_click(move || lightbox_open.set(true)),
                        ))
                        .style(|s| s.width(360.0)),
                        image_viewer(move || viewer_image.clone()).style(|s| s.size(360.0, 220.0)),
                        text("Drag to pan, pinch or Ctrl+wheel to zoom, double-click to zoom.")
                            .style(|s| s.color(theme().text_muted)),
                    ))
                    .style(|s| s.gap(10.0)),
                ),
            ))
            .align(Align::Start)
            .style(|s| s.gap(16.0)),
            lightbox(lightbox_open, move || box_image.clone()),
        ))
        .style(|s| s.gap(16.0)),
    )
}

// --- MARK: Canvas

pub fn canvas() -> impl View {
    use nativegui::masonry::kurbo::{Circle, Point, Rect};
    let speed = signal(1.0);
    let t = signal(0.0f64);
    // Animate only while the page is visible: a hidden page shouldn't keep the app busy.
    interval_while(
        crate::page_visible(crate::Page::Canvas),
        Duration::from_millis(16),
        move || t.update(|t| *t += 0.016 * speed.get_untracked()),
    );
    page(
        "Canvas",
        "Custom drawing re-runs when the signals it reads change (here: a timer).",
        column((
            row((
                text("Speed"),
                slider(speed, 0.0..=4.0).style(|s| s.width(200.0)),
            ))
            .align(Align::Center),
            card(
                nativegui::canvas(move |p, size| {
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
                })
                .style(|s| s.size(480.0, 300.0)),
            ),
        )),
    )
}

// --- MARK: Windows

pub fn windows() -> impl View {
    let notes = signal(String::from("Edit me in either window."));
    let editor_open = signal(false);
    let stats_open = signal(false);
    let words = memo(move || notes.with(|n| n.split_whitespace().count()));
    let win = use_window();
    page(
        "Windows",
        "Each window is a signal and shares state with its component. On the web: floating panels.",
        column((
            row((
                primary("Open editor")
                    .on_click(move || editor_open.set(true))
                    .style(primary_style),
                button(text(move || {
                    if stats_open.get() {
                        "Close stats"
                    } else {
                        "Open stats"
                    }
                }))
                .on_click(move || stats_open.update(|o| *o = !*o)),
            )),
            card(
                column((
                    text(move || {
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
                    }),
                    row((
                        button("Resize to 900 × 600").on_click(move || win.set_size(900.0, 600.0)),
                        button(text(move || {
                            if win.is_maximized() {
                                "Restore"
                            } else {
                                "Maximize"
                            }
                        }))
                        .on_click(move || win.set_maximized(!win.is_maximized())),
                        button("Minimize").on_click(move || win.minimize()),
                    )),
                ))
                .style(|s| s.gap(8.0)),
            ),
            card(text_area(notes).style(|s| s.size(460.0, 100.0))),
            text(move || format!("{} words", words.get())).style(|s| s.color(theme().text_muted)),
            window(
                editor_open,
                WindowOptions::new(move || format!("Editor – {} words", words.get()))
                    .size(420.0, 260.0),
                move || {
                    column((
                        text_area(notes).style(|s| s.fill_width().height(160.0)),
                        row((spacer(), button("Close").on_click(close_window))),
                    ))
                    .style(|s| s.padding(16.0).gap(10.0).fill_width())
                },
            ),
            window(
                stats_open,
                WindowOptions::new("Stats")
                    .size(240.0, 120.0)
                    .resizable(false),
                move || {
                    column((
                        text(move || format!("Words: {}", words.get())),
                        text(move || format!("Characters: {}", notes.with(|n| n.chars().count()))),
                    ))
                    .style(|s| s.padding(16.0).gap(6.0))
                },
            ),
        )),
    )
}

// --- MARK: Gestures & drag and drop

pub fn gestures() -> impl View {
    use nativegui::masonry::kurbo::{Circle, Line, Point, Rect, Stroke, Vec2};

    // Pan & zoom canvas.
    let offset = signal(Vec2::ZERO);
    let zoom = signal(1.0f64);
    let board = nativegui::canvas(move |p, size| {
        let t = theme();
        p.fill_rect(
            Rect::from_origin_size(Point::ZERO, size),
            t.input_background,
        );
        let (o, z) = (offset.get(), zoom.get());
        let grid = 40.0 * z;
        let stroke = Stroke::new(1.0);
        let mut x = o.x.rem_euclid(grid);
        while x < size.width {
            p.stroke(Line::new((x, 0.0), (x, size.height)), &stroke, t.border)
                .draw();
            x += grid;
        }
        let mut y = o.y.rem_euclid(grid);
        while y < size.height {
            p.stroke(Line::new((0.0, y), (size.width, y)), &stroke, t.border)
                .draw();
            y += grid;
        }
        let center = Point::new(size.width / 2.0, size.height / 2.0) + o;
        p.fill(Circle::new(center, 30.0 * z), t.accent).draw();
    })
    .style(|s| s.size(460.0, 220.0).radius(theme().radius_large()))
    .on_drag(move |d| offset.update(|o| *o += d.delta))
    .on_pinch(move |p| zoom.update(|z| *z = (*z * p.scale).clamp(0.2, 8.0)))
    .on_tap(move |t| {
        if t.count >= 2 {
            batch(|| {
                offset.set(Vec2::ZERO);
                zoom.set(1.0);
            });
        }
    });

    // Sortable list with a trash target.
    let tasks = signal(vec!["Design", "Build", "Test", "Ship", "Celebrate"]);
    let trash_over = signal(false);
    let list = for_each(
        move || tasks.get(),
        |t| *t,
        move |task: &'static str| {
            let over = signal(false);
            container(row((
                text("::").style(|s| s.color(theme().text_muted)),
                text(task),
            )))
            .style(move |s| {
                s.padding_xy(12.0, 8.0)
                    .fill_width()
                    .radius(theme().radius)
                    .background(theme().control)
                    .border(
                        1.0,
                        if over.get() {
                            theme().accent
                        } else {
                            theme().border
                        },
                    )
            })
            .draggable(move || task)
            .drag_preview(move || {
                container(text(task)).style(|s| {
                    s.padding_xy(12.0, 6.0)
                        .radius(theme().radius)
                        .background(theme().accent)
                        .color(theme().on_accent)
                        .shadow(0.0, 6.0, 16.0, rgba(0, 0, 0, 100))
                })
            })
            .drop_target(move |dragged: &'static str| {
                tasks.update(|list| {
                    list.retain(|t| *t != dragged);
                    let at = list.iter().position(|t| *t == task).unwrap_or(list.len());
                    list.insert(at, dragged);
                });
            })
            .drag_over(over)
        },
    )
    .style(|s| s.gap(6.0).width(220.0));
    let trash = container(text("Drop here to delete"))
        .style(move |s| {
            s.padding(16.0)
                .width(200.0)
                .radius(theme().radius_large())
                .border(
                    2.0,
                    if trash_over.get() {
                        theme().danger
                    } else {
                        theme().border
                    },
                )
                .color(if trash_over.get() {
                    theme().danger
                } else {
                    theme().text_muted
                })
        })
        .drop_target(move |dragged: &'static str| tasks.update(|l| l.retain(|t| *t != dragged)))
        .drag_over(trash_over);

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
    let drop_zone = container(text(move || {
        if win.is_file_hovering() {
            "Release to drop".to_string()
        } else if dropped.with(Vec::is_empty) {
            "Drag files from your file manager onto this window".to_string()
        } else {
            dropped.with(|l| l.iter().take(4).cloned().collect::<Vec<_>>().join("\n"))
        }
    }))
    .style(move |s| {
        s.padding(16.0)
            .width(460.0)
            .radius(theme().radius_large())
            .border(
                2.0,
                if win.is_file_hovering() {
                    theme().accent
                } else {
                    theme().border
                },
            )
    });

    // Drag out to other apps: the task list as a text file.
    let exported = signal(String::new());
    let export = container(text("Drag me to your desktop or an editor: tasks.txt"))
        .style(|s| {
            s.padding(12.0)
                .radius(theme().radius_large())
                .background(theme().accent)
                .color(theme().on_accent)
        })
        .drag_out(move || {
            let list = tasks.get_untracked().join("\n");
            DragData::file_contents("tasks.txt", "text/plain", list.clone().into_bytes())
                .with_text(list)
        })
        .on_drag_out_end(move |dropped| {
            exported.set(if dropped {
                "Exported tasks.txt".into()
            } else {
                "Drag cancelled".into()
            })
        });

    page(
        "Gestures & drop",
        "Drag to pan, pinch or Ctrl+wheel to zoom, double-tap to reset. Reorder by dragging.",
        column((
            board,
            row((list, trash))
                .align(Align::Start)
                .style(|s| s.gap(20.0)),
            row((
                export,
                text(move || exported.get()).style(|s| s.color(theme().success)),
            )),
            drop_zone,
        )),
    )
}

// --- MARK: SVG icons (Lucide, ISC license)

const ICON_SAVE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/><path d="M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7"/><path d="M7 3v4a1 1 0 0 0 1 1h7"/></svg>"#;
const ICON_TRASH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg>"#;
const ICON_SEARCH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"#;
const LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 40"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#60a5fa"/><stop offset="1" stop-color="#a855f7"/></linearGradient></defs><rect x="2" y="2" width="36" height="36" rx="9" fill="url(#g)"/><path d="M12 28V12l16 16V12" fill="none" stroke="#fff" stroke-width="3.5" stroke-linecap="round" stroke-linejoin="round"/><text x="46" y="27" font-size="18" font-family="sans-serif" fill="currentColor">native</text></svg>"##;

fn icon_button(svg: &'static str, label: &'static str) -> ButtonView {
    button(row((svg_icon(svg).style(|s| s.size(18.0, 18.0)), text(label))).style(|s| s.gap(6.0)))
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
    let wrap = signal(true);
    let align = signal(Align3::Left);
    let tab = signal(0);
    let say = move |what: &'static str| move || log.set(what.into());
    page(
        "Menus & tabs",
        "Menus, SVG icons, tooltips, toasts and tabs.",
        column((
            card(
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
                            .item(
                                menu_item("Open…").shortcut(Shortcut::cmd_or_ctrl("o")),
                                say("open"),
                            )
                            .submenu("Open recent", move || {
                                menu()
                                    .item("notes.md", say("notes.md"))
                                    .item("plan.md", say("plan.md"))
                            })
                            .separator()
                            .item(menu_item("Close").disabled(|| true), say("close"))
                    })
                    .menu("Edit", move || {
                        menu()
                            .item(
                                menu_item("Undo").shortcut(Shortcut::cmd_or_ctrl("z")),
                                say("undo"),
                            )
                            .item(
                                menu_item("Redo").shortcut(Shortcut::cmd_or_ctrl("z").shift()),
                                say("redo"),
                            )
                    })
                    .menu("View", move || {
                        menu()
                            .check("Word wrap", wrap)
                            .separator()
                            .submenu("Align", move || {
                                menu()
                                    .radio("Left", align, Align3::Left)
                                    .radio("Center", align, Align3::Center)
                                    .radio("Right", align, Align3::Right)
                            })
                    }),
            )
            .style(|s| s.padding(4.0)),
            row((
                card(text("Right-click me (or long-press, or Menu key)")).context_menu(move || {
                    menu()
                        .item(menu_item("Save").icon(Icon::svg(ICON_SAVE)), say("save"))
                        .item("Copy", say("copy"))
                        .item("Paste", say("paste"))
                        .item(
                            menu_item("Delete").icon(Icon::svg(ICON_TRASH)),
                            say("delete"),
                        )
                        .separator()
                        .check("Word wrap", wrap)
                }),
                menu_button("Export", move || {
                    menu()
                        .item("PNG", say("export png"))
                        .item("SVG", say("export svg"))
                }),
                button("Hover me").tooltip("Tooltips also show on keyboard focus"),
            ))
            .style(|s| s.gap(12.0)),
            text(move || {
                format!(
                    "Last action: {} · word wrap {} · align {:?}",
                    log.get(),
                    if wrap.get() { "on" } else { "off" },
                    align.get()
                )
            })
            .style(|s| s.color(theme().text_muted)),
            row((
                icon_button(ICON_SAVE, "Save").on_click(|| toast("Saved")),
                icon_button(ICON_TRASH, "Delete").style(|s| {
                    s.color(theme().danger)
                        .hovered(|s| s.background(theme().control_hover))
                }),
                button(svg_icon(ICON_SEARCH).style(|s| s.size(18.0, 18.0))).tooltip("Search"),
                nativegui::svg(LOGO).height(32.0).alt("nativegui logo"),
            ))
            .align(Align::Center)
            .style(|s| s.gap(8.0)),
            row((
                button("Info toast").on_click(|| toast("Saved to notes.md")),
                button("Success").on_click(|| toast(Toast::success("Upload finished"))),
                button("With action").on_click(move || {
                    toast(Toast::new("3 files deleted").action("Undo", say("undo delete")))
                }),
                button("Error").on_click(|| toast(Toast::error("Couldn't reach the server"))),
            ))
            .style(|s| s.gap(8.0)),
            card(
                tabs(tab)
                    .tab("General", || {
                        let name = signal(String::from("Ada"));
                        column((text("Display name"), text_input(name)))
                            .style(|s| s.gap(6.0).padding_xy(0.0, 8.0))
                    })
                    .tab("Appearance", || {
                        text("Panels are built when first shown and keep their state.")
                            .style(|s| s.padding_xy(0.0, 8.0))
                    })
                    .tab("About", || {
                        text("nativegui gallery").style(|s| s.padding_xy(0.0, 8.0))
                    }),
            )
            .style(|s| s.width(520.0)),
        ))
        .align(Align::Start)
        .style(|s| s.gap(16.0)),
    )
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
    let selected_path = signal(None::<String>);
    page(
        "Table & tree",
        "2000 virtualized rows: sort, resize, keyboard, double-click, right-click.",
        row((
            card(
                table(move || files.get())
                    .column(
                        table_column("Name", |f: &FileRow| text(f.name.clone()))
                            .sort_by_key(|f: &FileRow| f.name.clone()),
                    )
                    .column(
                        table_column("Kind", |f: &FileRow| text(f.kind))
                            .width(110.0)
                            .sort_by_key(|f: &FileRow| f.kind),
                    )
                    .column(
                        table_column("Size", |f: &FileRow| text(human_size(f.size)))
                            .width(100.0)
                            .sort_by_key(|f: &FileRow| f.size),
                    )
                    .selection(selected)
                    .on_activate(|f: FileRow| toast(format!("Opened {}", f.name)))
                    .row_menu(move |f: FileRow| {
                        let name = f.name.clone();
                        menu()
                            .item("Open", move || toast(format!("Opened {name}")))
                            .item("Delete", move || {
                                files.update(|all| all.retain(|x| *x != f));
                                toast(Toast::new(format!("Deleted {}", f.name)))
                            })
                    })
                    .style(|s| s.height(380.0).width(540.0)),
            )
            .style(|s| s.padding(8.0)),
            card(
                tree(
                    || vec!["Home".to_string(), "Projects".to_string()],
                    |path: &String| folder_children(path),
                    |path: &String| {
                        let name = path.rsplit('/').next().unwrap_or(path).to_string();
                        let is_file = name.ends_with(".txt");
                        text(name).style(move |s| s.when(is_file, |s| s.color(theme().text_muted)))
                    },
                )
                .has_children(|path: &String| !path.ends_with(".txt"))
                .selection(selected_path)
                .on_activate(|path: String| toast(format!("Opened {path}")))
                .style(|s| s.height(380.0).width(260.0)),
            )
            .style(|s| s.padding(8.0)),
        ))
        .align(Align::Start)
        .style(|s| s.gap(16.0)),
    )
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
    let picture = signal(None::<nativegui::DroppedFile>);
    page(
        "Forms",
        "Validated fields, dropdowns, a combobox, search and async images.",
        column((
            card(
                column((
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
                    field(
                        "Favorite language",
                        combobox(language, |typed| {
                            let typed = typed.to_lowercase();
                            LANGUAGES
                                .iter()
                                .filter(|l| !typed.is_empty() && l.to_lowercase().contains(&typed))
                                .map(|l| l.to_string())
                                .collect()
                        })
                        .placeholder("Start typing…"),
                    ),
                    field(
                        "Plan",
                        dropdown(
                            plan,
                            [
                                DropdownOption::new(Plan::Free, "Free"),
                                DropdownOption::new(Plan::Pro, "Pro"),
                                DropdownOption::new(Plan::Team, "Team"),
                                DropdownOption::new(Plan::Enterprise, "Enterprise").disabled(),
                            ],
                        ),
                    ),
                    row((
                        button("Create account")
                            .on_click(move || {
                                if form.submit() {
                                    toast(Toast::success(format!(
                                        "Welcome, {}!",
                                        name.get_untracked()
                                    )));
                                }
                            })
                            .style(primary_style),
                        text(move || {
                            if form.is_valid() {
                                "Ready"
                            } else {
                                "Incomplete"
                            }
                        })
                        .style(|s| s.color(theme().text_muted)),
                    ))
                    .style(|s| s.gap(12.0)),
                ))
                .style(|s| s.gap(12.0).width(420.0)),
            ),
            card(
                column((
                    search_field(query)
                        .placeholder("Search the docs")
                        .on_search(move |q| searched.set(q)),
                    text(move || match searched.get() {
                        q if q.is_empty() => "Type to search (runs when typing pauses)".to_string(),
                        q => format!("Searching for “{q}”"),
                    })
                    .style(|s| s.color(theme().text_muted)),
                ))
                .style(|s| s.gap(8.0).width(420.0)),
            ),
            card(
                column((
                    button("Choose a picture…").on_click(move || {
                        spawn_local(async move {
                            let file = FileDialog::new()
                                .filter("Images", &["png", "jpg", "jpeg", "webp", "gif"])
                                .open_file()
                                .await;
                            if file.is_some() {
                                picture.set(file);
                            }
                        });
                    }),
                    dynamic(
                        move || picture.get().map(|f| f.name().to_string()),
                        move |name| {
                            let file = picture.get_untracked();
                            match (name, file) {
                                (Some(_), Some(file)) => image_async(move || async move {
                                    nativegui::ImageSource::from_file(&file).await
                                })
                                .fit(Fit::Cover)
                                .on_error(|e| text(format!("Couldn't load: {e}")))
                                .style(|s| s.size(240.0, 160.0).radius(theme().radius_large()))
                                .into_any(),
                                _ => text("No picture yet").into_any(),
                            }
                        },
                    ),
                ))
                .style(|s| s.gap(8.0)),
            ),
        ))
        .style(|s| s.gap(16.0)),
    )
}

// --- MARK: More widgets

#[derive(Clone, Copy, PartialEq, Debug)]
enum Layout3 {
    List,
    Grid,
    Board,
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
    let path = signal(vec!["Home", "Projects", "nativegui", "crates", "src"]);
    let log = signal(String::from("—"));
    page(
        "More widgets",
        "Toolbar, dialogs, dates, rich text, sliders, tags, navigation helpers.",
        column((
            toolbar()
                .button(Icon::svg(ICON_SAVE), "Save", move || toast("Saved"))
                .button(Icon::svg(ICON_SEARCH), "Search", move || log.set("search".into()))
                .separator()
                .toggle(Icon::Check, "Wrap text", wrap_text)
                .labeled(Icon::svg(ICON_TRASH), "Delete…", move || {
                    spawn_local(async move {
                        let sure = confirm("Delete 3 files?")
                            .detail("This can't be undone.")
                            .danger()
                            .confirm_label("Delete")
                            .await;
                        log.set(format!("delete confirmed: {sure}"));
                    });
                })
                .spacer()
                .view(segmented(layout, [(Layout3::List, "List"), (Layout3::Grid, "Grid"), (Layout3::Board, "Board")])),
            show(move || banner_shown.get(), move || {
                banner(BannerKind::Info, "A new version is available.")
                    .action("Update", move || toast("Updating…"))
                    .on_dismiss(move || banner_shown.set(false))
            }),
            breadcrumbs(
                move || path.get().into_iter().enumerate().map(|(i, p)| (i, p.to_string())).collect(),
                move |i| path.update(|p| p.truncate(i + 1)),
            ),
            card(
                column((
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
                    row((
                        link("Rename…", move || {
                            spawn_local(async move {
                                let name = prompt("Rename").default_text("notes.md").await;
                                log.set(format!("rename: {name:?}"));
                            });
                        }),
                        text(move || format!("Last action: {}", log.get())).style(|s| s.color(theme().text_muted)),
                    ))
                    .style(|s| s.gap(16.0)),
                ))
                .style(|s| s.gap(8.0).width(560.0)),
            ),
            row((
                card(
                    column((
                        text("Dates").bold(),
                        date_picker(date),
                        time_input(time),
                        text(move || format!("{} at {}", date.get().map(|d| d.to_string()).unwrap_or_default(), time.get())),
                    ))
                    .style(|s| s.gap(8.0)),
                ),
                card(
                    column((
                        text("Range and tags").bold(),
                        range_slider(low, high, 0.0..=100.0).step(1.0),
                        text(move || format!("{:.0} – {:.0}", low.get(), high.get())),
                        tag_input(tags),
                    ))
                    .style(|s| s.gap(8.0).width(280.0)),
                ),
            ))
            .align(Align::Start)
            .style(|s| s.gap(16.0)),
            row((
                card(
                    column((
                        text("Reorder (drag or Alt+Up/Down)").bold(),
                        reorderable_list(tasks, |t: &&'static str| *t, |t: &'static str| text(t)),
                    ))
                    .style(|s| s.gap(8.0).width(280.0)),
                ),
                card(
                    column((
                        stepper(step, ["Account", "Profile", "Done"]),
                        row((
                            button("Back").on_click(move || step.update(|s| *s = s.saturating_sub(1))),
                            button("Next").on_click(move || step.update(|s| *s = (*s + 1).min(2))),
                        ))
                        .style(|s| s.gap(8.0)),
                        accordion(section)
                            .section("Shipping", || text("Standard, 3–5 days"))
                            .section("Payment", || text("Card ending in 4242")),
                        pagination(page_number, || 12),
                        button("Open drawer").on_click(move || drawer_open.set(true)),
                    ))
                    .style(|s| s.gap(12.0).width(300.0)),
                ),
            ))
            .align(Align::Start)
            .style(|s| s.gap(16.0)),
            drawer(drawer_open, Edge::Left, move || {
                column((
                    text("Drawer").font_size(18.0).bold(),
                    markdown("Slides in from the edge. Press **Escape** or click outside to close.\n\n- Inbox\n- Settings"),
                ))
                .style(|s| s.gap(12.0))
            }),
        ))
        .style(|s| s.gap(16.0)),
    )
}
