//! The examples from the README, kept compiling and working.

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn counter() -> impl View {
    let count = signal(0);
    column((
        text(move || format!("Count: {}", count.get()))
            .font_size(32.0)
            .bold(),
        row((
            button("−").on_click(move || count.update(|c| *c -= 1)),
            button("+").on_click(move || count.update(|c| *c += 1)),
        )),
        show(move || count.get() >= 10, || text("That's a lot!")),
    ))
    .style(|s| s.padding(24.0).gap(12.0))
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
}

#[derive(Store, Clone)]
struct Todo {
    title: String,
    done: bool,
}

#[derive(Store, Clone)]
struct State {
    filter: Filter,
    #[store(nested)]
    todos: Vec<Todo>,
}

#[test]
fn quick_start_counter() {
    let mut h = Harness::new(counter);
    h.click_text("+");
    assert!(h.find_text("Count: 1").is_some());
    for _ in 0..9 {
        h.click_text("+");
    }
    assert!(h.find_text("That's a lot!").is_some());
}

#[test]
fn stores_example() {
    let mut h = Harness::new(|| {
        let state = store(State {
            filter: Filter::All,
            todos: vec![],
        });
        state.todos.push(Todo {
            title: "Write docs".into(),
            done: false,
        });
        let _ = state.filter;
        for_each(
            move || state.todos.items(),
            |t| *t,
            |todo: TodoStore| checkbox(todo.done, move || todo.title.get()),
        )
    });
    h.click_text("Write docs");
    assert!(h.find_text("Write docs").is_some());
}

#[test]
fn styling_example() {
    let _h = Harness::new(|| {
        button("Save").style(|s| {
            s.background(theme().accent)
                .color(theme().on_accent)
                .radius(8.0)
                .when_hovered(|s| s.background(theme().accent_hover))
                .when_pressed(|s| s.background(theme().accent_active))
                .when_disabled(|s| s.background(theme().control_disabled))
        })
    });
}
