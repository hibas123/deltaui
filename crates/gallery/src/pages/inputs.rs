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
    let message = signal(String::new());
    let sent = signal(String::from("nothing sent yet"));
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

    // Label beside control, one row height; on a small page the label sits above its control.
    let form = move || {
        form_grid()
            .row("Name", ui! { text_input(name, placeholder: "Your name") })
            .row("Country", dropdown(country, DropdownOption::indexed(COUNTRIES)))
            .row("Volume", slider(volume, 0.0..=1.0).step(0.05))
            .row("Notifications", switch(notifications))
            .row(
                "Plan",
                radio_group(plan, [("free", "Free"), ("pro", "Pro"), ("team", "Team")])
                    .horizontal(),
            )
            .row("Seats", number_input(seats, 1..=50).step(1))
            .row(
                "Bio",
                ui! { text_area(bio, placeholder: "Tell us about yourself", style: { height: 90.0 }) },
            )
    };
    ui! {
        page("Inputs", "Every control is bound two-way to a signal.") {
            column {
                card { form() },
                checkbox(newsletter, "Subscribe to the newsletter"),
                checkbox_demo(),
                progress(move || Some(volume.get()), style: { fill_width }),
                text(summary, style: { color: theme().accent }).wrap(),
                // As in a chat: Enter sends, Shift+Enter starts a new line (on a phone's
                // on-screen keyboard Enter is a new line, the button sends).
                row(style: { gap: 8.0 }) {
                    text_area(message, placeholder: "Message (Enter sends)", on_submit: move |t: String| {
                        sent.set(format!("sent: {}", t.replace('\n', " / ")));
                        message.set(String::new());
                    }, style: { height: 60.0, min_width: 0.0 }, flex: 1.0).submit_on_enter(),
                    button("Send", on_click: move || {
                        sent.set(format!("sent: {}", message.get_untracked().replace('\n', " / ")));
                        message.set(String::new());
                    }),
                },
                text(move || sent.get()).wrap(),
                markdown_demo(),
                files_and_clipboard(),
            }
        }
    }
}

/// A note that is formatted while it is edited, with a small toolbar.
fn markdown_demo() -> impl View {
    let note = signal(String::from(
        "## Garden\n\n- [x] Buy *seeds*\n- [ ] Water the **tomatoes**\n\nSee [[Plants|the plan]], #garden and `soil.csv`.\n\n| Plant | Rows |\n|---|--:|\n| Beans | 2 |",
    ));
    let editor = MarkdownHandle::new();
    let tool = |label: &'static str, command: MarkdownCommand| {
        let editor = editor.clone();
        button(label).on_click(move || editor.run(command))
    };
    ui! {
        column(style: { gap: 8.0, fill_width }) {
            row(style: { gap: 8.0 }) {
                tool("Bold", MarkdownCommand::Bold),
                tool("Heading", MarkdownCommand::Heading(2)),
                tool("Task", MarkdownCommand::TaskList),
            },
            markdown_editor(note)
                .placeholder("Markdown…")
                .handle(&editor)
                .style(|s| s.fill_width().height(200.0)),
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
