//! In-app drag and drop.

use nativegui::masonry::kurbo::{Point, Vec2};
use nativegui::prelude::*;
use nativegui::testing::Harness;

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
                            // Move the dragged item in front of this one.
                            items.update(|list| {
                                list.retain(|x| *x != dragged);
                                let at = list.iter().position(|x| *x == i).unwrap_or(list.len());
                                list.insert(at, dragged);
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
