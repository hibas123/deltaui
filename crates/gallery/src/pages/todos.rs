//! To-dos.

use super::*;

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
        ui! {
            button(label,
                on_click: move || state.filter.set(filter),
                style: move |s| s.when(state.filter.get() == filter, primary_style),
            )
        }
    };
    let todo_row = move |todo: TodoStore| {
        ui! {
            row(align: Align::Center) {
                checkbox(todo.done, move || todo.title.get()),
                spacer(),
                button("×", on_click: move || state.todos.retain(|t| *t != todo)),
            }
        }
    };

    ui! {
        page("To-dos", "A store with a nested list: editing one item only updates that item.") {
            card {
                column {
                    style { gap: 10.0, width: cap(480.0) },
                    row {
                        text_input(state.draft, placeholder: "What needs to be done?")
                            .on_submit(move |_| add())
                            .flex(1.0),
                        button("Add",
                            on_click: add,
                            disabled: move || state.draft.with(|d| d.trim().is_empty()),
                            style: primary_style,
                        ),
                    },
                    row {
                        filter_button(Filter::All, "All"),
                        filter_button(Filter::Open, "Open"),
                        filter_button(Filter::Done, "Done"),
                    },
                    for todo in visible(), key = *todo, style { gap: 6.0 } {
                        todo_row(todo)
                    },
                    text("{remaining} remaining", style: { color: theme().text_muted }),
                }
            }
        }
    }
}
