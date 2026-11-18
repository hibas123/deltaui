//! The devtools inspector: opening it, the element tree without itself, picking, the reactive tab.
#![cfg(feature = "devtools")]

use deltaui::devtools;
use deltaui::prelude::*;
use deltaui::testing::Harness;
use ui_events::keyboard::{Modifiers, NamedKey};

/// Whether some text in the active window contains `part`.
fn shows(h: &Harness, part: &str) -> bool {
    h.all_texts().iter().any(|t| t.contains(part))
}

fn app() -> Harness {
    Harness::with_size(400, 300, || {
        devtools::install();
        let count = signal(0).named("count");
        column((
            button("Add").on_click(move || count.update(|c| *c += 1)),
            text(move || format!("Count {}", count.get())),
        ))
    })
}

#[test]
fn ctrl_shift_i_opens_the_inspector_in_its_own_window() {
    let mut h = app();
    assert_eq!(h.window_titles(), ["main"]);
    h.press_char("I", Modifiers::CONTROL | Modifiers::SHIFT);
    assert!(devtools::is_open());
    assert_eq!(h.window_titles().len(), 2);
    assert!(h.window_titles().contains(&"deltaui devtools".to_string()));

    // The element tree has the app's window only, with its button and text.
    let windows = devtools::elements();
    assert_eq!(windows.len(), 1, "the inspector leaves its own window out");
    let nodes = &windows[0].nodes;
    assert!(nodes.iter().any(|n| n.text.as_deref() == Some("Count 0")));
    assert!(
        nodes
            .iter()
            .any(|n| n.kind == "Button" && n.name.as_deref() == Some("Add"))
    );

    h.press_char("I", Modifiers::CONTROL | Modifiers::SHIFT);
    assert!(!devtools::is_open());
    assert_eq!(h.window_titles(), ["main"]);
}

#[test]
fn the_reactive_tab_lists_named_signals_with_their_values() {
    let mut h = app();
    devtools::open();
    h.pump();
    h.switch_to_window("deltaui devtools");
    h.click_text("Reactive");
    // The signal sits deep in the owners of the app: the filter finds it.
    let filter = *h.inputs().last().unwrap();
    h.focus(filter);
    h.type_text("count");
    h.animate(600);
    assert!(
        shows(&h, "signal count = 0"),
        "the named signal shows with its value: {:?}",
        h.all_texts()
    );
    // The inspector's own signals stay out.
    let graph = deltaui::reactive::inspect::snapshot();
    assert!(
        graph
            .iter()
            .all(|n| !deltaui::reactive::inspect::is_hidden(n.id))
    );

    h.switch_to_window("main");
    h.click_text("Add");
    h.animate(600);
    h.switch_to_window("deltaui devtools");
    assert!(shows(&h, "signal count = 1"), "{:?}", h.all_texts());
}

#[test]
fn picking_selects_the_clicked_node_without_clicking_it() {
    let mut h = app();
    devtools::open();
    h.pump();
    h.switch_to_window("deltaui devtools");
    h.click_text("Pick");
    assert!(devtools::picking());
    assert!(h.find_text("Picking… (Esc)").is_some());

    h.switch_to_window("main");
    h.click_text("Add");
    h.pump();
    assert!(!devtools::picking());
    assert!(
        h.find_text("Count 0").is_some(),
        "the click picked, it didn't press"
    );

    h.switch_to_window("deltaui devtools");
    h.animate(32);
    assert!(h.find_text("Pick").is_some());
    // The details show the picked button.
    assert!(shows(&h, "Button \"Add\""), "{:?}", h.all_texts());
    assert!(
        shows(&h, "named by its text \"Add\""),
        "{:?}",
        h.all_texts()
    );
}

#[test]
fn both_trees_scroll_when_they_are_longer_than_the_window() {
    let mut h = Harness::with_size(400, 300, || {
        devtools::install();
        let names: Vec<_> = (0..120).map(|i| signal(i).named("item")).collect();
        column(
            names
                .into_iter()
                .map(|s| text(move || format!("Item {}", s.get())).into_any())
                .collect::<Vec<_>>(),
        )
    });
    devtools::open();
    h.pump();
    h.switch_to_window("deltaui devtools");
    h.animate(32);
    // Open the app's column: 120 rows.
    let column = h
        .all_texts()
        .into_iter()
        .find(|t| t.starts_with("column"))
        .unwrap();
    h.click_text(&column);
    h.press_key(NamedKey::ArrowRight);
    h.animate(32);
    // Wheel over the tree (left half, below the toolbar): the last rows come into view.
    let wheel = |h: &mut Harness| {
        h.mouse_move(deltaui::kurbo::Point::new(150.0, 400.0));
        for _ in 0..40 {
            h.scroll_wheel(0.0, 400.0);
        }
        h.animate(100);
    };
    wheel(&mut h);
    assert!(
        h.all_texts().iter().any(|t| t.contains("Item 119")),
        "the element tree scrolls to its end: {:?}",
        h.all_texts().iter().rev().take(3).collect::<Vec<_>>()
    );

    h.click_text("Reactive");
    let filter = *h.inputs().last().unwrap();
    h.focus(filter);
    h.type_text("item");
    h.animate(600);
    let before: Vec<String> = h.all_texts();
    wheel(&mut h);
    assert_ne!(h.all_texts(), before, "the reactive tree scrolls");
}
