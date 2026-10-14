//! Async: a resource that re-fetches when its input changes (stale requests are
//! cancelled) and an action with a pending state. The "network" is simulated by a
//! sleeping background thread.

use std::time::Duration;

use nativegui::prelude::*;

async fn fetch_user(id: u32) -> String {
    unblock(move || {
        std::thread::sleep(Duration::from_millis(600));
        format!(
            "User #{id}: {}",
            ["Ada", "Grace", "Linus", "Margaret", "Ken"][id as usize % 5]
        )
    })
    .await
}

fn app() -> impl View {
    let user_id = signal(1u32);
    let user = resource(move || user_id.get(), fetch_user);

    let save = action(|name: String| async move {
        unblock(move || std::thread::sleep(Duration::from_millis(1000))).await;
        format!("Saved “{name}”")
    });

    column((
        row((
            button("◀").on_click(move || user_id.update(|id| *id = id.saturating_sub(1))),
            text(move || format!("id = {}", user_id.get())),
            button("▶").on_click(move || user_id.update(|id| *id += 1)),
        ))
        .align(Align::Center)
        .style(|s| s.gap(8.0)),
        text(move || match (user.get(), user.loading()) {
            (None, _) => "Loading…".to_string(),
            (Some(name), true) => format!("{name} (refreshing…)"),
            (Some(name), false) => name,
        })
        .size(20.0),
        button(text(
            move || if save.pending() { "Saving…" } else { "Save" },
        ))
        .on_click(move || {
            if let Some(name) = user.get() {
                save.dispatch(name);
            }
        })
        .disabled(move || save.pending() || user.loading()),
        text(move || save.value().unwrap_or_default()),
    ))
    .style(|s| s.padding(24.0).gap(12.0))
}

fn main() {
    App::new("Async").size(420.0, 260.0).run(app).unwrap();
}
