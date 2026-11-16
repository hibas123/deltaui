//! Text arguments take `impl IntoText` everywhere, so they can follow a signal (API-02).

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{avatar, link, markdown};

#[test]
fn markdown_link_and_avatar_follow_their_text() {
    let answer = signal(String::from("Thinking"));
    let label = signal("Docs");
    let name = signal("Ada Lovelace");
    let mut h = Harness::with_size(400, 300, move || {
        column((
            markdown(move || answer.get()),
            link(move || label.get().to_string(), || {}),
            avatar(move || name.get().to_string()),
        ))
    });
    h.pump_settled();
    assert!(h.find_text("Thinking").is_some());
    assert!(h.find_text("Docs").is_some());
    assert!(h.find_text("AL").is_some());

    answer.set("Thinking about **it**".into());
    label.set("Guide");
    name.set("Grace Hopper");
    h.pump_settled();
    assert!(h.find_text("Thinking about it").is_some() || h.find_text("Thinking about ").is_some());
    assert!(h.find_text("Guide").is_some());
    assert!(h.find_text("GH").is_some());
}

#[test]
fn a_borrowed_string_is_text() {
    let name = String::from("borrowed");
    let mut h = Harness::with_size(300, 100, move || text(&name));
    h.pump_settled();
    assert!(h.find_text("borrowed").is_some());
}

#[test]
fn read_only_values_take_a_value_a_signal_or_a_closure() {
    let total = signal(3_usize);
    let busy = signal(false);
    let mut h = Harness::with_size(400, 200, move || {
        column((
            progress(Some(0.5)),
            progress(move || Some(0.25)),
            deltaui::segmented_progress(1, total).style(|s| s.width(300.0)),
            button("Fixed").disabled(true),
            button("Busy").disabled(busy),
        ))
    });
    h.pump_settled();
    let fixed = h.find_text("Fixed").unwrap();
    let b = h.find_text("Busy").unwrap();
    assert!(h.is_disabled(fixed));
    assert!(!h.is_disabled(b));
    busy.set(true);
    h.pump_settled();
    assert!(h.is_disabled(b));
    // The segments follow the total.
    let count = || deltaui::low_level::with_tree(|t| t.node_count());
    let before = count();
    total.set(5);
    h.pump_settled();
    // Two more segments of two nodes each (a container and its content).
    assert_eq!(count(), before + 4);
}
