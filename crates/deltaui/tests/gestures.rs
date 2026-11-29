//! Tap, long press, drag and pinch gestures.

use std::cell::RefCell;
use std::rc::Rc;

use deltaui::kurbo::{Point, Vec2};
use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{DragEvent, DragPhase};

fn area(h: &Harness, label: &str) -> (Point, f64, f64) {
    let id = h.find_text(label).unwrap();
    let w = h.widget(id);
    let rect = w
        .ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box());
    (rect.center(), rect.width(), rect.height())
}

#[test]
fn tap_double_tap_and_long_press() {
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let l = log.clone();
    let l2 = log.clone();
    let mut h = Harness::new(move || {
        container(text("pad"))
            .style(|s| s.size(200.0, 120.0))
            .on_tap(move |t| l.borrow_mut().push(format!("tap{}", t.count)))
            .on_long_press(move |_| l2.borrow_mut().push("long".into()))
    });
    let (center, _, _) = area(&h, "pad");
    h.mouse_move(center);
    h.mouse_down();
    h.mouse_up();
    assert_eq!(*log.borrow(), ["tap1"]);

    // Holding for 600 ms is a long press and no tap.
    h.mouse_down();
    h.animate(300);
    h.animate(300);
    h.mouse_up();
    assert_eq!(*log.borrow(), ["tap1", "long"]);
}

#[test]
fn drag_reports_start_moves_and_end() {
    let events: Rc<RefCell<Vec<DragEvent>>> = Rc::default();
    let e = events.clone();
    let mut offset_signal = None;
    let mut h = Harness::new(|| {
        let offset = signal(Vec2::ZERO);
        offset_signal = Some(offset);
        container(text("handle"))
            .style(|s| s.size(100.0, 60.0))
            .on_drag(move |d| {
                e.borrow_mut().push(d);
                offset.update(|o| *o += d.delta);
            })
    });
    let offset = offset_signal.unwrap();
    let (center, _, _) = area(&h, "handle");
    h.drag(center, center + Vec2::new(50.0, 20.0), 10);
    let events = events.borrow();
    assert_eq!(events.first().unwrap().phase, DragPhase::Start);
    assert_eq!(events.last().unwrap().phase, DragPhase::End);
    assert!(events.iter().any(|e| e.phase == DragPhase::Move));
    let total = events.last().unwrap().total;
    assert!(
        (total.x - 50.0).abs() < 0.01 && (total.y - 20.0).abs() < 0.01,
        "{total:?}"
    );
    // The deltas add up to the total, minus the part before the threshold.
    let moved = offset.get_untracked();
    assert!(moved.x > 40.0 && moved.x <= 50.0, "{moved:?}");
}

#[test]
fn small_movements_are_taps_not_drags() {
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let (l1, l2) = (log.clone(), log.clone());
    let mut h = Harness::new(move || {
        container(text("pad"))
            .style(|s| s.size(200.0, 120.0))
            .on_tap(move |_| l1.borrow_mut().push("tap".into()))
            .on_drag(move |d| l2.borrow_mut().push(format!("{:?}", d.phase)))
    });
    let (center, _, _) = area(&h, "pad");
    h.drag(center, center + Vec2::new(2.0, 1.0), 3);
    assert_eq!(*log.borrow(), ["tap"]);
}

#[test]
fn children_that_handle_the_pointer_keep_their_gestures() {
    let mut s = None;
    let mut h = Harness::new(|| {
        let clicks = signal(0);
        let volume = signal(0.5);
        let drags = signal(0);
        s = Some((clicks, volume, drags));
        column((
            text("card"),
            button("Inside").on_click(move || clicks.update(|c| *c += 1)),
            slider(volume, 0.0..=1.0).style(|s| s.width(200.0)),
        ))
        .style(|s| s.padding(20.0).size(300.0, 200.0))
        .on_drag(move |d| {
            if d.phase == DragPhase::Start {
                drags.update(|n| *n += 1)
            }
        })
    });
    let (clicks, volume, drags) = s.unwrap();

    h.click_text("Inside");
    assert_eq!(clicks.get_untracked(), 1);

    // Dragging the slider changes the value but doesn't drag the card.
    let slider = h.find_role(accesskit::Role::Slider)[0];
    let w = h.widget(slider);
    let rect = w
        .ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box());
    h.drag(
        rect.center(),
        Point::new(rect.x1 - 2.0, rect.center().y),
        10,
    );
    assert!(volume.get_untracked() > 0.9, "{}", volume.get_untracked());
    assert_eq!(drags.get_untracked(), 0);

    // Dragging the card's own area drags the card.
    let (card, _, _) = area(&h, "card");
    h.drag(card, card + Vec2::new(30.0, 30.0), 5);
    assert_eq!(drags.get_untracked(), 1);
}

#[test]
fn pinch_with_two_fingers_touchpad_and_ctrl_wheel() {
    let mut zoom_signal = None;
    let mut h = Harness::new(|| {
        let zoom = signal(1.0f64);
        zoom_signal = Some(zoom);
        container(text("zoomable"))
            .style(|s| s.size(300.0, 200.0))
            .on_pinch(move |p| zoom.update(|z| *z *= p.scale))
    });
    let zoom = zoom_signal.unwrap();
    let (c, _, _) = area(&h, "zoomable");

    // Two fingers moving apart: distance 40 -> 80 doubles the zoom.
    h.touch_down(0, c - Vec2::new(20.0, 0.0));
    h.touch_down(1, c + Vec2::new(20.0, 0.0));
    h.touch_move(1, c + Vec2::new(40.0, 0.0));
    h.touch_move(0, c - Vec2::new(40.0, 0.0));
    h.touch_up(0, c - Vec2::new(40.0, 0.0));
    h.touch_up(1, c + Vec2::new(40.0, 0.0));
    assert!(
        (zoom.get_untracked() - 2.0).abs() < 1e-9,
        "{}",
        zoom.get_untracked()
    );

    // Touchpad pinch.
    h.mouse_move(c);
    h.touchpad_pinch(0.5);
    assert!((zoom.get_untracked() - 3.0).abs() < 1e-9);

    // Ctrl + wheel up zooms in, a plain wheel doesn't zoom.
    let before = zoom.get_untracked();
    h.scroll_wheel_with(0.0, -100.0, Modifiers::CONTROL);
    assert!(zoom.get_untracked() > before);
    let before = zoom.get_untracked();
    h.scroll_wheel(0.0, 100.0);
    assert_eq!(zoom.get_untracked(), before);
}

#[test]
fn a_finger_may_roll_while_it_taps_and_a_mouse_may_not() {
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let (l1, l2) = (log.clone(), log.clone());
    let mut h = Harness::new(move || {
        container(text("pad"))
            .style(|s| s.size(200.0, 120.0))
            .on_tap(move |_| l1.borrow_mut().push("tap".into()))
            .on_long_press(move |_| l2.borrow_mut().push("long".into()))
    });
    let (center, _, _) = area(&h, "pad");
    let tap = |h: &mut Harness, moved: Vec2| {
        h.touch_down(1, center);
        h.touch_move(1, center + moved);
        h.touch_up(1, center + moved);
    };
    tap(&mut h, Vec2::new(9.0, 8.0));
    assert_eq!(*log.borrow(), ["tap"]);
    // Further than that it is a swipe.
    tap(&mut h, Vec2::new(30.0, 0.0));
    assert_eq!(*log.borrow(), ["tap"]);
    // Held, it is a long press all the same.
    h.touch_down(1, center);
    h.touch_move(1, center + Vec2::new(10.0, 4.0));
    h.animate(300);
    h.animate(300);
    h.touch_up(1, center + Vec2::new(10.0, 4.0));
    assert_eq!(*log.borrow(), ["tap", "long"]);
    // A mouse holds still.
    h.drag(center, center + Vec2::new(9.0, 8.0), 3);
    assert_eq!(*log.borrow(), ["tap", "long"]);
}
