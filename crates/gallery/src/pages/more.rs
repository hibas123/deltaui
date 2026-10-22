//! More widgets.

use super::*;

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
