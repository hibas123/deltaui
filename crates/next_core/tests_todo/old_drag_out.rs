//! Dragging data out of the app.

use next_core::masonry::kurbo::{Point, Vec2};
use next_core::prelude::*;
use next_core::testing::Harness;

fn center(h: &Harness, label: &str) -> Point {
    let id = h.find_text(label).unwrap();
    let w = h.widget(id);
    w.ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box())
        .center()
}

#[test]
fn drag_out_requests_an_os_drag_with_the_data() {
    let mut result = None;
    let mut h = Harness::new(|| {
        let ended = signal(None::<bool>);
        result = Some(ended);
        text("export")
            .drag_out(|| {
                DragData::file_contents("a.txt", "text/plain", b"hi".to_vec()).with_text("hi")
            })
            .on_drag_out_end(move |dropped| ended.set(Some(dropped)))
    });
    let ended = result.unwrap();

    // A click is not a drag.
    h.click_text("export");
    assert!(h.take_drag_outs().is_empty());

    let start = center(&h, "export");
    h.mouse_move(start);
    h.mouse_down();
    h.mouse_move(start + Vec2::new(20.0, 0.0));
    let drags = h.take_drag_outs();
    assert_eq!(drags.len(), 1);
    assert_eq!(drags[0].text_value(), Some("hi"));

    // The OS takes the pointer: the app sees it leave and the gesture is cancelled.
    h.finish_drag_out(true);
    assert_eq!(ended.get_untracked(), Some(true));
}
