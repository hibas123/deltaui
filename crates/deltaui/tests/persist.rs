//! State that survives a restart.

use deltaui::persist::{persisted, simulate_restart};
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn app(name: Signal<String>, count: Signal<i32>) -> impl View {
    column((
        text_input(name),
        button("+1").on_click(move || count.update(|c| *c += 1)),
        text(move || format!("count {}", count.get())),
    ))
}

#[test]
fn values_are_restored_after_a_restart() {
    let (name, count) = (
        std::rc::Rc::new(std::cell::Cell::new(None)),
        std::rc::Rc::new(std::cell::Cell::new(None)),
    );
    let (n, c) = (name.clone(), count.clone());
    let mut h = Harness::with_size(300, 200, move || {
        let (name, count) = (
            persisted("name", String::from("Ada")),
            persisted("count", 0i32),
        );
        n.set(Some(name));
        c.set(Some(count));
        app(name, count)
    });
    assert!(h.find_text("count 0").is_some());
    h.click_text("+1");
    h.click_text("+1");
    assert!(h.find_text("count 2").is_some());
    name.get().unwrap().set("Grace".to_owned());

    // Saved shortly after the change; a new process finds it.
    h.animate(1000);
    simulate_restart();
    drop(h);

    let mut h = Harness::with_size(300, 200, move || {
        app(
            persisted("name", String::from("Ada")),
            persisted("count", 0i32),
        )
    });
    assert!(h.find_text("count 2").is_some(), "count is back");
    let input = h.find_all::<masonry::widgets::TextInput>()[0];
    assert_eq!(h.input_text(input), "Grace");
}

#[test]
fn changes_are_written_shortly_after_without_any_flush() {
    let mut h = Harness::with_size(300, 200, || {
        let count = persisted("count", 0i32);
        button("+1").on_click(move || count.update(|c| *c += 1))
    });
    h.click_text("+1");
    // Not yet: writing is debounced.
    assert!(
        deltaui::persist::saved_text()
            .unwrap_or_default()
            .is_empty()
    );
    let saved = |n: i32| {
        deltaui::persist::saved_text()
            .unwrap_or_default()
            .contains(&format!("count\t{n}"))
    };
    h.pump_until(std::time::Duration::from_secs(3), |_| saved(1));

    // And the next change is written too (the debounce doesn't stay stuck).
    h.click_text("+1");
    h.pump_until(std::time::Duration::from_secs(3), |_| saved(2));
}

#[test]
fn a_value_that_no_longer_fits_the_type_is_ignored() {
    let mut h = Harness::with_size(300, 100, || {
        let _text = persisted("shared", String::from("not a number"));
        deltaui::persist::flush();
        simulate_restart();
        let number = persisted("shared", 7i32);
        text(move || format!("number {}", number.get()))
    });
    assert!(h.find_text("number 7").is_some());
}
