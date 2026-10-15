//! A to-do list built on a store: per-item reactivity, keyed lists, filters,
//! a two-way bound text input and a theme toggle.

use nativegui::prelude::*;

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
struct State {
    filter: Filter,
    draft: String,
    #[store(nested)]
    todos: Vec<Todo>,
}

fn todo_item(todo: TodoStore, state: StateStore) -> impl View {
    row((
        checkbox(todo.done, move || todo.title.get()),
        spacer(),
        button("×")
            .on_click(move || state.todos.retain(|t| *t != todo))
            .style(|s| {
                s.padding_xy(8.0, 2.0)
                    .background(Color::TRANSPARENT)
                    .border_color(Color::TRANSPARENT)
                    .hovered(|s| s.background(theme().danger).border_color(theme().danger))
            }),
    ))
    .align(Align::Center)
    .style(move |s| {
        s.padding_xy(10.0, 6.0)
            .radius(theme().radius)
            .background(theme().surface)
            .when(todo.done.get(), |s| s.background(theme().control_disabled))
    })
}

fn filter_button(state: StateStore, filter: Filter, label: &'static str) -> impl View {
    button(label)
        .on_click(move || state.filter.set(filter))
        .style(move |s| {
            s.when(state.filter.get() == filter, |s| {
                s.background(theme().accent)
                    .border_color(theme().accent)
                    .color(theme().on_accent)
                    .hovered(|s| s.background(theme().accent_hover))
            })
        })
}

fn app() -> impl View {
    let state = store(State {
        filter: Filter::All,
        draft: String::new(),
        todos: vec![],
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

    column((
        row((
            text("To-dos").font_size(28.0).bold().flex(1.0),
            button(text(move || {
                if theme().is_dark {
                    "Light mode"
                } else {
                    "Dark mode"
                }
            }))
            .on_click(|| {
                set_theme(if theme().is_dark {
                    Theme::light()
                } else {
                    Theme::dark()
                })
            }),
        ))
        .align(Align::Center),
        row((
            text_input(state.draft)
                .placeholder("What needs to be done?")
                .on_submit(move |_| add())
                .flex(1.0),
            button("Add")
                .on_click(add)
                .disabled(move || state.draft.with(|d| d.trim().is_empty()))
                .style(|s| {
                    s.background(theme().accent)
                        .border_color(theme().accent)
                        .color(theme().on_accent)
                        .hovered(|s| s.background(theme().accent_hover))
                        .pressed(|s| s.background(theme().accent_active))
                        .disabled(|s| {
                            s.background(theme().control_disabled)
                                .color(theme().text_disabled)
                        })
                }),
        )),
        row((
            filter_button(state, Filter::All, "All"),
            filter_button(state, Filter::Open, "Open"),
            filter_button(state, Filter::Done, "Done"),
        )),
        for_each(visible, |t| *t, move |t| todo_item(t, state)).style(|s| s.gap(6.0)),
        show(
            move || state.todos.is_empty(),
            || text("Nothing to do 🎉").style(|s| s.color(theme().text_muted)),
        ),
        row((
            text(move || format!("{} remaining", remaining.get()))
                .style(|s| s.color(theme().text_muted)),
            spacer(),
            button("Clear completed")
                .on_click(move || state.todos.retain(|t| !t.done.get_untracked()))
                .disabled(move || remaining.get() == state.todos.len()),
        ))
        .align(Align::Center),
    ))
    .style(|s| s.padding(20.0).gap(12.0))
}

fn main() {
    App::new("To-dos").size(520.0, 600.0).run(app).unwrap();
}
