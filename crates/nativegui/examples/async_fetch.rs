//! Async: suspense for the first load, resources that re-fetch (and cancel stale
//! requests) when inputs change, a debounced search and an action with a pending state.
//! The "network" is simulated with `sleep`.

use nativegui::prelude::*;

const NAMES: [&str; 8] = [
    "Ada", "Grace", "Linus", "Margaret", "Ken", "Barbara", "Dennis", "Radia",
];

async fn fetch_user(id: usize) -> String {
    sleep(Duration::from_millis(400)).await;
    format!("User #{id}: {}", NAMES[id % NAMES.len()])
}

async fn search(query: String) -> Vec<&'static str> {
    sleep(Duration::from_millis(250)).await;
    let query = query.to_lowercase();
    NAMES
        .iter()
        .copied()
        .filter(|n| n.to_lowercase().contains(&query))
        .collect()
}

fn user_card() -> impl View {
    let user_id = signal(1usize);
    let user = resource(move || user_id.get(), fetch_user);
    let save = action(|name: String| async move {
        sleep(Duration::from_millis(800)).await;
        format!("Saved “{name}”")
    });

    ui! {
        column {
            row(align: Align::Center) {
                button("◀", on_click: move || user_id.update(|id| *id = id.saturating_sub(1))),
                text("id = {user_id}"),
                button("▶", on_click: move || user_id.update(|id| *id += 1)),
                if user.loading() { spinner() },
            },
            text("{user.get().unwrap_or_default()}").font_size(20.0),
            row(align: Align::Center) {
                button(text(move || if save.pending() { "Saving…" } else { "Save" }),
                    on_click: move || {
                        if let Some(name) = user.get() {
                            save.dispatch(name);
                        }
                    },
                    disabled: move || save.pending() || user.loading(),
                ),
                text("{save.value().unwrap_or_default()}", style: { color: theme().success }),
            },
        }
    }
}

fn search_box() -> impl View {
    let query = signal(String::new());
    let debounced_query = debounced(Duration::from_millis(200), move || query.get());
    let results = resource(move || debounced_query.get(), search);
    ui! {
        column {
            text_input(query, placeholder: "Search people…"),
            text(move || match (results.get(), results.loading()) {
                    (_, true) => "Searching…".to_string(),
                    (Some(r), false) if r.is_empty() => "No matches".to_string(),
                    (Some(r), false) => r.join(", "),
                    (None, false) => String::new(),
                },
                style: { color: theme().text_muted },
            ),
        }
    }
}

fn app() -> impl View {
    ui! {
        column {
            style { padding: 24.0, gap: 14.0 },
            text("Async").font_size(26.0).bold(),
            suspense(
                || ui! { row(align: Align::Center) { spinner(), text("Loading user…") } },
                user_card,
            ),
            divider(),
            search_box(),
        }
    }
}

fn main() {
    App::new("Async").size(460.0, 340.0).run(app).unwrap();
}
