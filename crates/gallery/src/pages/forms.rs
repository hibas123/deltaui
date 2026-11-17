//! Forms.

use super::*;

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
                        field("Name", text_input(name).capitalize(Capitalize::Words).autofill(Autofill::Name))
                            .required()
                            .validate(&form, move || validate::required(&name.get())),
                        field("Email", text_input(email).kind(InputKind::Email).autofill(Autofill::Email))
                            .required()
                            .help("We'll never share it.")
                            .validate(&form, move || validate::email(&email.get())),
                        field("Password", password_input(password).autofill(Autofill::NewPassword))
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
                card { headers_and_money() },
            }
        }
    }
}

/// An editable key/value table, and money typed and shown in the current language.
fn headers_and_money() -> impl View {
    let headers = signal(vec![
        ("Accept".to_string(), "application/json".to_string()),
        ("X-Trace".to_string(), "on".to_string()),
    ]);
    let price = signal(String::from("1234,5"));
    let shown = move || match deltaui::i18n::parse_money(&price.get(), "EUR") {
        Some(cents) => format!(
            "{} · {} · {}",
            deltaui::i18n::format_money(cents, "EUR"),
            deltaui::i18n::format_money(cents, "USD"),
            deltaui::i18n::format_money(cents * 160, "JPY"),
        ),
        None => "not an amount".into(),
    };
    column((
        text("Request headers").bold(),
        deltaui::key_value_editor(headers)
            .keys(&["Accept", "Authorization", "Content-Type", "X-Trace"])
            .headers("Header", "Value"),
        text(move || format!("{} headers", headers.with(Vec::len)))
            .style(|s| s.color(theme().text_muted)),
        text("Price").bold(),
        text_input(price).style(|s| s.width(cap(200.0))),
        text(shown).style(|s| s.color(theme().text_muted)),
    ))
    .style(|s| s.gap(8.0).width(cap(480.0)))
}
