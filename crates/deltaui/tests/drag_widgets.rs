//! Widgets dragged with the pointer (slider, range slider, split divider) follow it from a
//! press of the primary button to its release, wherever the release happens, and nothing else
//! moves them.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{NodeId, kurbo::Point};

/// A slider, a range slider and a split, each with what tells how far it is.
struct Fixture {
    h: Harness,
    value: Signal<f64>,
    low: Signal<f64>,
    left: NodeId,
}

fn fixture() -> Fixture {
    let mut st = None;
    let h = Harness::with_size(400, 400, || {
        let value = signal(0.5);
        let (low, high) = (signal(20.0), signal(80.0));
        let l = container(text("left")).build();
        st = Some((value, low, l.id()));
        column((
            slider(value, 0.0..=1.0).style(|s| s.width(200.0)),
            range_slider(low, high, 0.0..=100.0).style(|s| s.width(200.0)),
            split(l, container(text("right"))).style(|s| s.width(400.0).height(150.0)),
        ))
        .style(|s| s.gap(20.0))
    });
    let (value, low, left) = st.unwrap();
    Fixture {
        h,
        value,
        low,
        left,
    }
}

fn sliders(h: &Harness) -> Vec<deltaui::kurbo::Rect> {
    let mut v: Vec<_> = h
        .find_role(deltaui::accesskit::Role::Slider)
        .into_iter()
        .map(|id| h.rect_of(id))
        .collect();
    v.sort_by(|a, b| a.y0.total_cmp(&b.y0));
    v
}

#[test]
fn a_release_outside_ends_the_drag() {
    let mut f = fixture();
    let h = &mut f.h;
    let s = sliders(h)[0];
    let y = s.center().y;
    // Press on the slider, leave it, release far away.
    h.mouse_move(Point::new(s.center().x, y));
    h.mouse_down();
    h.mouse_move(Point::new(s.x1 + 100.0, y + 200.0));
    h.mouse_up();
    let after = f.value.get_untracked();
    // Coming back over it changes nothing.
    h.mouse_move(Point::new(s.x0 + 20.0, y));
    h.mouse_move(Point::new(s.x0 + 40.0, y));
    assert_eq!(f.value.get_untracked(), after, "slider");

    let r = sliders(h)[1];
    let y = r.center().y;
    h.mouse_move(Point::new(r.x0 + 0.2 * r.width(), y));
    h.mouse_down();
    h.mouse_move(Point::new(r.x1 + 100.0, y + 200.0));
    h.mouse_up();
    let low = f.low.get_untracked();
    h.mouse_move(Point::new(r.x0 + 5.0, y));
    assert_eq!(f.low.get_untracked(), low, "range slider");

    let x = h.rect_of(f.left).x1 + 3.0;
    let y = h.rect_of(f.left).center().y;
    h.mouse_move(Point::new(x, y));
    h.mouse_down();
    h.mouse_move(Point::new(x, y + 300.0));
    h.mouse_up();
    let width = h.rect_of(f.left).width();
    h.mouse_move(Point::new(x - 2.0, y));
    h.mouse_move(Point::new(60.0, y));
    h.pump();
    assert_eq!(h.rect_of(f.left).width(), width, "split");
}

#[test]
fn only_the_primary_button_drags() {
    let mut f = fixture();
    let h = &mut f.h;
    let s = sliders(h)[0];
    h.right_click_at(Point::new(s.x0 + 10.0, s.center().y));
    h.middle_click_at(Point::new(s.x0 + 10.0, s.center().y));
    assert_eq!(f.value.get_untracked(), 0.5, "slider");

    let r = sliders(h)[1];
    h.right_click_at(Point::new(r.x0 + 5.0, r.center().y));
    assert_eq!(f.low.get_untracked(), 20.0, "range slider");

    let before = h.rect_of(f.left).width();
    let x = h.rect_of(f.left).x1 + 3.0;
    h.right_click_at(Point::new(x, h.rect_of(f.left).center().y));
    h.mouse_move(Point::new(60.0, h.rect_of(f.left).center().y));
    h.pump();
    assert_eq!(h.rect_of(f.left).width(), before, "split");
}
