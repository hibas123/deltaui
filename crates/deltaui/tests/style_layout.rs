//! MIS-08: margins, height limits, aspect ratio, absolute placement, per-side borders and
//! gradient backgrounds.

use std::cell::Cell;
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{AnyView, Inset, NodeId, kurbo::Rect};

/// Builds `view` with a box styled by `style` inside, and returns the box's rect in the window.
fn rect_of(h: &Harness, id: NodeId) -> Rect {
    let w = h.widget(id);
    w.border_box() + w.window_transform().translation()
}

fn with_box(
    style: impl Fn(Style) -> Style + 'static,
    around: impl FnOnce(AnyView) -> AnyView,
) -> (Harness, NodeId) {
    let id = Rc::new(Cell::new(None));
    let i = id.clone();
    let h = Harness::with_size(300, 300, move || {
        let b = container(empty()).style(style).build();
        i.set(Some(b.id()));
        around(b.into_any())
    });
    (h, id.get().unwrap())
}

#[test]
fn margin_pushes_the_neighbours_away() {
    let (h, b) = with_box(
        |s| s.size(40.0, 20.0).margin_each(10.0, 0.0, 0.0, 6.0),
        |b| {
            column((container(empty()).style(|s| s.size(40.0, 20.0)), b))
                .style(|s| s.gap(0.0).padding(0.0))
                .into_any()
        },
    );
    let r = rect_of(&h, b);
    assert_eq!((r.x0, r.y0), (6.0, 30.0));
}

#[test]
fn height_limits_and_aspect_ratio() {
    // Content of 100 px would be taller.
    let tall = Rc::new(Cell::new(None));
    let t2 = tall.clone();
    let h = Harness::with_size(300, 300, move || {
        let b = container(container(empty()).style(|s| s.size(20.0, 100.0)))
            .style(|s| s.width(50.0).max_height(40.0))
            .clip()
            .build();
        t2.set(Some(b.id()));
        column(b)
    });
    assert_eq!(rect_of(&h, tall.get().unwrap()).height(), 40.0);

    let (h, b) = with_box(|s| s.width(50.0).min_height(30.0), |b| column(b).into_any());
    assert_eq!(rect_of(&h, b).height(), 30.0);

    let (h, b) = with_box(
        |s| s.width(200.0).aspect_ratio(2.0),
        |b| column(b).into_any(),
    );
    assert_eq!(rect_of(&h, b).height(), 100.0);
}

#[test]
fn absolute_places_in_the_parent_corner() {
    let (h, b) = with_box(
        |s| {
            s.size(20.0, 20.0)
                .absolute(Inset::new().top(8.0).right(8.0))
        },
        |b| {
            column((column((text("in the flow"), b)).style(|s| s.size(200.0, 100.0).padding(0.0)),))
                .style(|s| s.padding(0.0))
                .into_any()
        },
    );
    let r = rect_of(&h, b);
    assert_eq!((r.x0, r.y0), (172.0, 8.0));
    // The text in the flow still starts at the top left: the badge takes no room.
    let t = h.find_text("in the flow").unwrap();
    assert_eq!(rect_of(&h, t).y0, 0.0);
}

#[test]
fn border_each_lays_out_and_paints_its_sides() {
    let red = Color::from_rgb8(255, 0, 0);
    let (mut h, b) = with_box(
        move |s| {
            s.size(100.0, 40.0)
                .border_each(0.0, 0.0, 4.0, 10.0, red)
                .background(Color::from_rgb8(0, 0, 255))
        },
        |b| column(b).style(|s| s.padding(0.0)).into_any(),
    );
    let img = h.render();
    let r = rect_of(&h, b);
    let px = |x: f64, y: f64| img.get_pixel((r.x0 + x) as u32, (r.y0 + y) as u32).0;
    assert_eq!(px(50.0, 38.0), [255, 0, 0, 255], "bottom side");
    assert_eq!(px(5.0, 20.0), [255, 0, 0, 255], "left side");
    assert_eq!(px(50.0, 1.0), [0, 0, 255, 255], "no top side");
    assert_eq!(px(98.0, 20.0), [0, 0, 255, 255], "no right side");
}

#[test]
fn linear_gradient_runs_left_to_right() {
    let (mut h, b) = with_box(
        |s| {
            s.size(100.0, 20.0).linear_gradient(
                90.0,
                [Color::from_rgb8(0, 0, 0), Color::from_rgb8(255, 255, 255)],
            )
        },
        |b| column(b).style(|s| s.padding(0.0)).into_any(),
    );
    let img = h.render();
    let r = rect_of(&h, b);
    let px = |x: f64| img.get_pixel((r.x0 + x) as u32, (r.y0 + 10.0) as u32).0[0];
    assert!(px(2.0) < 20, "dark on the left: {}", px(2.0));
    assert!(px(97.0) > 235, "light on the right: {}", px(97.0));
    assert!(
        (100..160).contains(&px(50.0)),
        "between in the middle: {}",
        px(50.0)
    );
}

#[test]
fn linear_gradient_at_180_degrees_runs_top_to_bottom() {
    let (mut h, b) = with_box(
        |s| {
            s.size(20.0, 100.0).linear_gradient(
                180.0,
                [Color::from_rgb8(0, 0, 0), Color::from_rgb8(255, 255, 255)],
            )
        },
        |b| column(b).style(|s| s.padding(0.0)).into_any(),
    );
    let img = h.render();
    let r = rect_of(&h, b);
    let px = |y: f64| img.get_pixel((r.x0 + 10.0) as u32, (r.y0 + y) as u32).0[0];
    assert!(px(2.0) < 20, "first color at the top: {}", px(2.0));
    assert!(px(97.0) > 235, "last at the bottom: {}", px(97.0));
}

/// `fill_width().max_width(..)` in a centred column is centred once the cap applies, and full
/// width below it; in a start-aligned column it sits at the start.
#[test]
fn capped_fill_width_follows_the_parent_alignment() {
    for (align, window, x0, width) in [
        (Align::Center, 600, 150.0, 300.0),
        (Align::Center, 200, 0.0, 200.0),
        (Align::Start, 600, 0.0, 300.0),
    ] {
        let r = NodeRef::new();
        let r2 = r.clone();
        let mut h = Harness::with_size(window, 300, move || {
            column((empty()
                .node_ref(&r2)
                .style(|s| s.fill_width().max_width(300.0).height(20.0)),))
            .align(align)
            .style(|s| s.fill_width())
        });
        h.pump_settled();
        let b = r.rect().unwrap();
        assert_eq!((b.x0, b.width()), (x0, width), "{align:?} in {window} px");
    }
}
