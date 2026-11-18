# Async work and actions

Futures run on the UI thread with `spawn_local`. No runtime like tokio is needed.

A task belongs to the component it was started in, from its body, an effect or an event
handler (a click, a key, a submit): it is cancelled when the component is removed. So the code
after an `.await` never finds the component's signals gone. While it runs, the task sees the
component's contexts.

- Entries of a menu and the action button of a toast run in the component that opened the menu
  or showed the toast, not in the menu or toast (which close on the click): what they start
  goes on after they closed.
- Work that must finish after its component is gone (a dialog's "Save" that also closes the
  dialog) goes to `spawn_detached(future)`, which belongs to nobody, or to `spawn_in(owner,
  future)` with a longer-lived owner. An [action](#actions) belongs to the component that
  created it: create the "Save" action in the page, not in the dialog it opens.

## Resources

A resource loads a value from a source signal, and loads again when the source changes:

```rust,no_run
# use deltaui::prelude::*;
# mod api { pub async fn user_name(id: u32) -> String { format!("user {id}") } }
fn profile(user_id: Signal<u32>) -> impl View {
    let name = resource(move || user_id.get(), |id| async move { api::user_name(id).await });
    text(move || name.get().unwrap_or_else(|| "Loading…".into()))
}
# fn main() {}
```

`suspense(fallback, content)` shows the fallback until every resource read inside `content` has
loaded.

## Actions

An action is async work started by the user: saving, deleting, sending. `dispatch` starts it,
`pending()` tells whether it runs, `value()` holds the last result.

```rust,no_run
# use deltaui::prelude::*;
# mod api { pub async fn save(doc: String) -> Result<(), String> { Ok(()) } pub async fn delete(id: u32) -> Result<(), String> { Ok(()) } }
fn editor(doc: Signal<String>, id: u32) -> impl View {
    // A toast for every finished save: "Saved", or the error.
    let save = action(|doc: String| async move { api::save(doc).await }).toast("Saved");
    let delete = action(|id: u32| async move { api::delete(id).await }).toast("Deleted");
    row((
        // Disabled, with a spinner, while it runs.
        button("Save").primary().action(save, doc.get_untracked()),
        button("Delete").danger().on_click(move || {
            confirm("Delete the document?").danger().then(move || delete.dispatch(id))
        }),
    ))
}
# fn main() {}
```

`.toast_with(success, error)` builds both texts (to translate an error, say), and
`.on_result(|result| ..)` runs any code after each dispatch.

To stop handler work together with a component, spawn it with `spawn_in(owner, ..)`, or keep
the `TaskHandle` and abort it in an `on_cleanup`.

## Timers and threads

```rust,no_run
# use deltaui::prelude::*;
# use std::time::Duration;
# fn main() {
let seconds = signal(0);
interval(Duration::from_secs(1), move || seconds.update(|s| *s += 1));

let query = signal(String::new());
let settled = debounced(Duration::from_millis(300), move || query.get());

spawn_local(async move {
    sleep(Duration::from_millis(500)).await;
    let sum = unblock(|| (1..=1_000_000_u64).sum::<u64>()).await;   // on a thread
    println!("{sum}");
});
# }
```

`interval_while(active, period, f)` pauses while `active` is false (a hidden page), `timeout`
runs once, and `tween` and `animate` move a value smoothly for animations. To write a signal from
another thread, use `signal.remote_setter()`.

## HTTP

With the `net` feature, `deltaui::net` sends requests from UI tasks on every platform (a thread
natively, `fetch` in the browser):

```rust,no_run
# use deltaui::prelude::*;
# #[cfg(feature = "net")]
# fn main() {
use deltaui::net::{self, Request};

let body = signal(String::new());
spawn_local(async move {
    match net::send(Request::get("https://example.org/data.json")).await {
        Ok(response) if response.ok => body.set(response.text().unwrap_or("").to_string()),
        Ok(response) => body.set(format!("HTTP {}", response.status)),
        Err(e) => body.set(e.to_string()),
    }
});
# }
# #[cfg(not(feature = "net"))]
# fn main() {}
```

`net::stream` delivers a response in parts (server-sent events, a model's answer).
