//! A to-do list: keyed `for_each`, two-way bound text input, derived counts.

use nativegui::prelude::*;

#[derive(Clone)]
struct Todo {
    id: u64,
    title: String,
    done: Signal<bool>,
}

fn todo_item(todo: Todo, todos: Signal<Vec<Todo>>) -> impl View {
    let id = todo.id;
    let done = todo.done;
    row((
        checkbox(done, todo.title).flex(1.0),
        button("✕").on_click(move || todos.update(|list| list.retain(|t| t.id != id))),
    ))
    .align(Align::Center)
    .style(move |s| {
        s.padding_xy(8.0, 4.0)
            .gap(8.0)
            .radius(6.0)
            .when(done.get(), |s| s.background(rgb(20, 83, 45)))
    })
}

fn app() -> impl View {
    let todos: Signal<Vec<Todo>> = signal(Vec::new());
    let draft = signal(String::new());
    let next_id = StoredValue::new(0u64);

    let add = move || {
        let title = draft.get_untracked().trim().to_string();
        if title.is_empty() {
            return;
        }
        let id = next_id.update_value(|n| {
            *n += 1;
            *n
        });
        batch(|| {
            todos.update(|list| list.push(Todo { id, title, done: signal(false) }));
            draft.set(String::new());
        });
    };

    let remaining = memo(move || todos.with(|l| l.iter().filter(|t| !t.done.get()).count()));

    column((
        text("To-dos").size(28.0).bold(),
        row((
            text_input(draft)
                .placeholder("What needs to be done?")
                .on_submit(move |_| add())
                .flex(1.0),
            button("Add")
                .on_click(add)
                .disabled(move || draft.with(|d| d.trim().is_empty())),
        ))
        .style(|s| s.gap(8.0)),
        for_each(move || todos.get(), |t| t.id, move |t| todo_item(t, todos))
            .style(|s| s.gap(4.0)),
        show(move || todos.with(Vec::is_empty), || text("Nothing to do 🎉")),
        row((
            text(move || format!("{} remaining", remaining.get())),
            spacer(),
            button("Clear completed")
                .on_click(move || todos.update(|l| l.retain(|t| !t.done.get_untracked())))
                .disabled(move || remaining.get() == todos.with(Vec::len)),
        ))
        .align(Align::Center),
    ))
    .style(|s| s.padding(20.0).gap(12.0))
}

fn main() {
    App::new("To-dos").size(480.0, 560.0).run(app).unwrap();
}
