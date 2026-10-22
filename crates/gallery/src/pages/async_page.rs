//! Async.

use super::*;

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
