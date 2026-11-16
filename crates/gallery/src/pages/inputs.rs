//! Inputs.

use super::*;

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
                ("Country", dropdown(country, DropdownOption::indexed(COUNTRIES)).into_any()),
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
                                style { gap: 4.0 },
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
