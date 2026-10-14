//! `#[derive(Store)]`: per-field reactivity, nested stores and store lists.

use std::cell::Cell;
use std::rc::Rc;

use nativegui::prelude::*;
use nativegui::testing::Harness;

#[derive(Store, Clone, Debug, PartialEq)]
struct Address {
    city: String,
}

#[derive(Store, Clone, Debug, PartialEq)]
struct User {
    name: String,
    age: u32,
    #[store(nested)]
    address: Address,
}

#[derive(Store, Clone, Debug, PartialEq)]
struct Todo {
    title: String,
    done: bool,
}

#[derive(Store, Clone, Debug, PartialEq)]
struct State {
    filter: String,
    #[store(nested)]
    todos: Vec<Todo>,
}

fn counter() -> (Rc<Cell<u32>>, impl Fn() + Clone) {
    let count = Rc::new(Cell::new(0));
    let c = count.clone();
    (count, move || c.set(c.get() + 1))
}

#[test]
fn fields_are_tracked_individually() {
    let (name_runs, inc_name) = counter();
    let (city_runs, inc_city) = counter();
    let ((), owner) = nativegui::reactive::create_root(|| {
        let user = store(User {
            name: "Ada".into(),
            age: 36,
            address: Address {
                city: "London".into(),
            },
        });
        effect(move || {
            user.name.get();
            inc_name();
        });
        effect(move || {
            user.address.city.get();
            inc_city();
        });
        user.age.set(37);
        assert_eq!((name_runs.get(), city_runs.get()), (1, 1));
        user.address.city.set("Cambridge".into());
        assert_eq!((name_runs.get(), city_runs.get()), (1, 2));
        user.update(|u| u.name = "Ada L.".into());
        assert_eq!(user.get_untracked().name, "Ada L.");
        assert_eq!(user.get_untracked().address.city, "Cambridge");
    });
    owner.dispose();
}

#[test]
fn store_vec_items_keep_identity() {
    let (title_runs, inc) = counter();
    let ((), owner) = nativegui::reactive::create_root(|| {
        let state = store(State {
            filter: "all".into(),
            todos: vec![
                Todo {
                    title: "a".into(),
                    done: false,
                },
                Todo {
                    title: "b".into(),
                    done: false,
                },
            ],
        });
        let first = state.todos.get(0).unwrap();
        effect(move || {
            first.title.get();
            inc();
        });
        // Editing another item doesn't notify readers of the first one.
        state.todos.get(1).unwrap().done.set(true);
        assert_eq!(title_runs.get(), 1);
        state.todos.push(Todo {
            title: "c".into(),
            done: false,
        });
        state.todos.retain(|t| !t.done.get_untracked());
        assert_eq!(
            state
                .todos
                .snapshot_untracked()
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>(),
            ["a", "c"]
        );
        assert_eq!(state.todos.get(0), Some(first));
    });
    owner.dispose();
}

#[test]
fn store_list_in_ui() {
    let mut ids = None;
    let mut handle = None;
    let mut h = Harness::new(|| {
        let state = store(State {
            filter: String::new(),
            todos: vec![],
        });
        handle = Some(state);
        let list = for_each(
            move || state.todos.items(),
            |t| *t,
            |t: TodoStore| {
                text(move || {
                    format!(
                        "{} [{}]",
                        t.title.get(),
                        if t.done.get() { "x" } else { " " }
                    )
                })
            },
        )
        .build();
        ids = Some(list.id());
        column((list,))
    });
    let list = ids.unwrap();
    let state = handle.unwrap();

    state.todos.push(Todo {
        title: "write docs".into(),
        done: false,
    });
    state.todos.push(Todo {
        title: "ship".into(),
        done: false,
    });
    h.pump();
    assert_eq!(h.texts(list), ["write docs [ ]", "ship [ ]"]);

    state.todos.get(1).unwrap().done.set(true);
    h.pump();
    assert_eq!(h.texts(list), ["write docs [ ]", "ship [x]"]);

    state.todos.move_item(1, 0);
    h.pump();
    assert_eq!(h.texts(list), ["ship [x]", "write docs [ ]"]);
}
