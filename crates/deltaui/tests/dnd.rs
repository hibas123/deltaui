//! In-app drag and drop.

use deltaui::kurbo::{Point, Vec2};
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn center(h: &Harness, label: &str) -> Point {
    let id = h.find_text(label).unwrap();
    let w = h.widget(id);
    w.ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box())
        .center()
}

#[derive(Clone, Debug, PartialEq)]
struct Item(u32);

#[test]
fn sortable_list() {
    let mut s = None;
    let mut h = Harness::with_size(400, 400, || {
        let items = signal(vec![1u32, 2, 3, 4]);
        let hovered = signal(None::<u32>);
        let dragging = memo(is_dragging);
        s = Some((items, hovered, dragging));
        column((
            for_each(
                move || items.get(),
                |i| *i,
                move |i| {
                    let over = signal(false);
                    effect(move || {
                        if over.get() {
                            hovered.set(Some(i));
                        }
                    });
                    container(text(format!("Item {i}")))
                        .style(|s| s.padding(8.0).fill_width())
                        .draggable(move || Item(i))
                        .drag_preview(move || text(format!("Moving {i}")))
                        .drop_target(move |Item(dragged)| {
                            // The dragged item takes this one's place.
                            items.update(|list| {
                                let at = |id: u32| list.iter().position(|x| *x == id);
                                if let (Some(from), Some(to)) = (at(dragged), at(i)) {
                                    move_item(list, from, to);
                                }
                            });
                        })
                        .drag_over(over)
                },
            )
            .style(|s| s.gap(4.0).fill_width()),
            text(move || if dragging.get() { "dragging" } else { "idle" }),
        ))
    });
    let (items, hovered, dragging) = s.unwrap();

    let from = center(&h, "Item 4");
    let to = center(&h, "Item 2");
    h.mouse_move(from);
    h.mouse_down();
    h.mouse_move(from + Vec2::new(0.0, -10.0));
    assert!(dragging.get_untracked());
    assert!(h.find_text("Moving 4").is_some(), "preview layer is shown");
    // Move over "Item 2": it reports the hover.
    for step in 1..=10 {
        h.mouse_move(from.lerp(to, f64::from(step) / 10.0));
    }
    assert_eq!(hovered.get_untracked(), Some(2));
    h.mouse_up();

    assert_eq!(items.get_untracked(), [1, 4, 2, 3]);
    assert!(!dragging.get_untracked());
    assert!(h.find_text("Moving 4").is_none(), "preview is removed");
    assert!(h.find_text("idle").is_some());

    // Down onto the last item: the dragged one ends up last, not in front of it.
    let from = center(&h, "Item 1");
    let to = center(&h, "Item 3");
    h.mouse_move(from);
    h.mouse_down();
    h.mouse_move(from + Vec2::new(0.0, 10.0));
    for step in 1..=10 {
        h.mouse_move(from.lerp(to, f64::from(step) / 10.0));
    }
    h.mouse_up();
    assert_eq!(items.get_untracked(), [4, 2, 3, 1]);
}

#[test]
fn touch_drag_and_drop_wins_over_pull_to_refresh() {
    let (dropped, refreshed) = (signal(None::<u32>), signal(0));
    let mut h = Harness::with_size(300, 400, move || {
        scroll(column((
            container(button("Source").on_click(|| {})).draggable(|| 42u32),
            empty().style(|s| s.height(170.0)),
            text("Target").drop_target(move |value| dropped.set(Some(value))),
            empty().style(|s| s.height(800.0)),
        )))
        .pull_to_refresh(move || refreshed.update(|n| *n += 1), || false)
    });

    let from = center(&h, "Source");
    let to = center(&h, "Target");
    assert!(to.y - from.y > 140.0, "enough travel to trigger a refresh");
    h.touch_down(0, from);
    for step in 1..=12 {
        h.touch_move(0, from.lerp(to, f64::from(step) / 12.0));
    }
    h.touch_up(0, to);
    assert_eq!(dropped.get_untracked(), Some(42));
    assert_eq!(refreshed.get_untracked(), 0);

    // A downward drag beginning in the gap still goes to pull-to-refresh.
    h.touch_down(0, (150.0, 100.0));
    h.touch_move(0, (150.0, 280.0));
    h.touch_up(0, (150.0, 280.0));
    assert_eq!(refreshed.get_untracked(), 1);
}

#[test]
fn move_item_moves_to_the_index_in_both_directions() {
    let mut v = vec![1, 2, 3, 4];
    move_item(&mut v, 0, 3);
    assert_eq!(v, [2, 3, 4, 1]);
    move_item(&mut v, 3, 0);
    assert_eq!(v, [1, 2, 3, 4]);
    move_item(&mut v, 1, 2);
    assert_eq!(v, [1, 3, 2, 4]);
    // Nothing for equal or out-of-range indices.
    move_item(&mut v, 2, 2);
    move_item(&mut v, 0, 9);
    move_item(&mut v, 9, 0);
    assert_eq!(v, [1, 3, 2, 4]);
}

#[test]
fn targets_only_accept_their_payload_type() {
    let mut s = None;
    let mut h = Harness::new(|| {
        let numbers = signal(Vec::<u32>::new());
        let words = signal(Vec::<String>::new());
        s = Some((numbers, words));
        column((
            text("number source").draggable(|| 42u32),
            text("word source").draggable(|| String::from("hello")),
            container(text("numbers here"))
                .style(|s| s.size(200.0, 60.0))
                .drop_target(move |n: u32| numbers.update(|l| l.push(n))),
        ))
        .style(|s| s.gap(20.0).padding(10.0))
    });
    let (numbers, words) = s.unwrap();
    let target = center(&h, "numbers here");
    h.drag(center(&h, "word source"), target, 10);
    assert!(numbers.get_untracked().is_empty());
    h.drag(center(&h, "number source"), target, 10);
    assert_eq!(numbers.get_untracked(), [42]);
    // Dropping outside any target does nothing.
    h.drag(center(&h, "number source"), Point::new(470.0, 390.0), 10);
    assert_eq!(numbers.get_untracked(), [42]);
    let _ = words;
}
