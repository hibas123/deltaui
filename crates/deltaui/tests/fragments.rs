//! `show`, `dynamic` and `for_each` inside rows and columns: their widgets are children of the
//! row or column itself, so its gap applies and nothing is left behind when they show nothing.

use deltaui::kurbo::Point;
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn pos(h: &Harness, label: &str) -> Point {
    let id = h
        .find_text(label)
        .unwrap_or_else(|| panic!("{label:?} is not shown"));
    h.widget(id).ctx().window_transform() * Point::ORIGIN
}

fn y(h: &Harness, label: &str) -> f64 {
    pos(h, label).y
}

fn order(h: &Harness, labels: &[&str]) -> Vec<String> {
    let mut found: Vec<(f64, &str)> = labels
        .iter()
        .filter(|l| h.find_text(l).is_some())
        .map(|l| (y(h, l), *l))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, l)| l.to_string()).collect()
}

#[test]
fn an_absent_show_leaves_no_gap_and_a_shown_one_gets_the_gap() {
    let mut visible = None;
    let mut h = Harness::with_size(300, 300, || {
        let on = signal(false);
        visible = Some(on);
        column((text("A"), show(move || on.get(), || text("B")), text("C"))).style(|s| s.gap(20.0))
    });
    let on = visible.unwrap();
    let height = {
        let id = h.find_text("A").unwrap();
        h.widget(id).ctx().border_box().height()
    };
    let gap_without = y(&h, "C") - y(&h, "A");
    assert!(
        (gap_without - (height + 20.0)).abs() < 0.5,
        "A and C are one gap apart: {gap_without} vs {}",
        height + 20.0
    );

    on.set(true);
    h.pump();
    assert_eq!(order(&h, &["A", "B", "C"]), ["A", "B", "C"]);
    let step = y(&h, "B") - y(&h, "A");
    assert!((step - (height + 20.0)).abs() < 0.5, "{step}");
    assert!((y(&h, "C") - y(&h, "B") - step).abs() < 0.5);

    on.set(false);
    h.pump();
    assert!((y(&h, "C") - y(&h, "A") - gap_without).abs() < 0.5);
}

#[test]
fn a_list_between_siblings_follows_the_columns_gap() {
    let mut items_signal = None;
    let mut h = Harness::with_size(300, 400, || {
        let items = signal(vec!["x1", "x2", "x3"]);
        items_signal = Some(items);
        column((
            text("head"),
            for_each(move || items.get(), |i| *i, text),
            text("foot"),
        ))
        .style(|s| s.gap(10.0))
    });
    let items = items_signal.unwrap();
    let all = ["head", "x1", "x2", "x3", "x4", "x5", "foot"];
    assert_eq!(order(&h, &all), ["head", "x1", "x2", "x3", "foot"]);
    let step = y(&h, "x2") - y(&h, "x1");
    assert!((y(&h, "x3") - y(&h, "x2") - step).abs() < 0.5, "even gaps");
    assert!(
        (y(&h, "foot") - y(&h, "x3") - step).abs() < 0.5,
        "the footer follows with the same gap"
    );

    items.set(vec!["x3", "x1", "x4", "x5"]);
    h.pump();
    assert_eq!(order(&h, &all), ["head", "x3", "x1", "x4", "x5", "foot"]);

    items.set(vec![]);
    h.pump();
    assert_eq!(order(&h, &all), ["head", "foot"]);
    let height = {
        let id = h.find_text("head").unwrap();
        h.widget(id).ctx().border_box().height()
    };
    assert!((y(&h, "foot") - y(&h, "head") - (height + 10.0)).abs() < 0.5);

    items.set(vec!["x2"]);
    h.pump();
    assert_eq!(order(&h, &all), ["head", "x2", "foot"]);
}

#[test]
fn neighboring_fragments_find_their_positions_independently() {
    let mut signals = None;
    let mut h = Harness::with_size(300, 500, || {
        let left = signal(vec!["a1", "a2"]);
        let right = signal(vec!["b1"]);
        let mid = signal(true);
        signals = Some((left, right, mid));
        column((
            text("top"),
            for_each(move || left.get(), |i| *i, text),
            show(move || mid.get(), || text("mid")),
            for_each(move || right.get(), |i| *i, text),
            text("end"),
        ))
    });
    let (left, right, mid) = signals.unwrap();
    let all = ["top", "a1", "a2", "a3", "mid", "b1", "b2", "end"];
    assert_eq!(order(&h, &all), ["top", "a1", "a2", "mid", "b1", "end"]);

    // Growing the first list shifts everything after it, not the order.
    left.update(|l| l.push("a3"));
    right.update(|r| r.push("b2"));
    mid.set(false);
    h.pump();
    assert_eq!(
        order(&h, &all),
        ["top", "a1", "a2", "a3", "b1", "b2", "end"]
    );

    mid.set(true);
    left.set(vec![]);
    h.pump();
    assert_eq!(order(&h, &all), ["top", "mid", "b1", "b2", "end"]);

    right.update(|r| r.insert(0, "b0"));
    h.pump();
    assert!(h.find_text("b0").is_some());
    let all = ["top", "mid", "b0", "b1", "b2", "end"];
    assert_eq!(order(&h, &all), all);
}

#[test]
fn a_list_in_a_row_lays_out_horizontally() {
    let h = Harness::with_size(400, 100, || {
        row((
            text("L"),
            for_each(move || vec!["p", "q", "r"], |i| *i, text),
            text("R"),
        ))
        .style(|s| s.gap(10.0))
    });
    let (p, q, r) = (pos(&h, "p"), pos(&h, "q"), pos(&h, "r"));
    assert!(
        p.x < q.x && q.x < r.x,
        "items are side by side: {p:?} {q:?} {r:?}"
    );
    assert!((p.y - q.y).abs() < 0.5 && (q.y - r.y).abs() < 0.5);
    assert!(pos(&h, "L").x < p.x && r.x < pos(&h, "R").x);
}

#[test]
fn a_list_with_its_own_container_keeps_it() {
    let mut items_signal = None;
    let mut h = Harness::with_size(300, 400, || {
        let items = signal(vec!["m1", "m2"]);
        items_signal = Some(items);
        column((
            text("head"),
            for_each(move || items.get(), |i| *i, text).horizontal(),
            text("foot"),
        ))
        .style(|s| s.gap(10.0))
    });
    let items = items_signal.unwrap();
    // `horizontal` makes it a row of its own, inside the column.
    assert!((pos(&h, "m1").y - pos(&h, "m2").y).abs() < 0.5);
    assert!(pos(&h, "m1").x < pos(&h, "m2").x);
    items.update(|l| l.push("m3"));
    h.pump();
    assert!(pos(&h, "m2").x < pos(&h, "m3").x);
    assert!(y(&h, "foot") > y(&h, "m3"));
}

#[test]
fn fragments_add_no_widgets_of_their_own() {
    let h = Harness::with_size(300, 300, || {
        column((
            text("A"),
            show(|| false, || text("B")),
            for_each(move || vec!["x", "y"], |i| *i, text),
        ))
    });
    assert_eq!(h.all_texts().len(), 3);
}

#[test]
fn a_show_inside_a_container_still_works() {
    let mut visible = None;
    let mut h = Harness::with_size(300, 300, || {
        let on = signal(true);
        visible = Some(on);
        container(show(move || on.get(), || text("inside")))
    });
    assert!(h.find_text("inside").is_some());
    visible.unwrap().set(false);
    h.pump();
    assert!(h.find_text("inside").is_none());
    visible.unwrap().set(true);
    h.pump();
    assert!(h.find_text("inside").is_some());
}

/// INC-06: keys must be unique, but a list with duplicates still shows exactly its items.
#[test]
fn for_each_with_duplicate_keys_shows_exactly_the_items() {
    let mut sig = None;
    let mut h = Harness::with_size(400, 300, || {
        let items = signal(vec![1, 1, 2]);
        sig = Some(items);
        column((for_each(
            move || items.get(),
            |i| *i,
            |i| text(format!("item {i}")),
        ),))
    });
    let items = sig.unwrap();
    assert_eq!(h.all_texts(), ["item 1", "item 1", "item 2"]);
    items.set(vec![2, 1, 1, 3]);
    h.pump();
    assert_eq!(h.all_texts(), ["item 2", "item 1", "item 1", "item 3"]);
    items.set(vec![1]);
    h.pump();
    assert_eq!(h.all_texts(), ["item 1"]);
    items.set(vec![3, 3, 3]);
    h.pump();
    assert_eq!(h.all_texts(), ["item 3", "item 3", "item 3"]);
    items.set(vec![]);
    h.pump();
    assert!(h.all_texts().is_empty());
}

/// API-06: a single view is a list of children too, no one-tuple needed.
#[test]
fn a_single_view_is_a_list_of_children() {
    let h = Harness::with_size(400, 300, || {
        column(row(for_each(
            || vec![1, 2],
            |i| *i,
            |i| text(format!("item {i}")),
        )))
    });
    assert_eq!(h.all_texts(), ["item 1", "item 2"]);
}
