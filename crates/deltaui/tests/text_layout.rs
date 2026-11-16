//! Text alignment and a maximum line count (MIS-04).

use deltaui::TextAlign;
use deltaui::prelude::*;
use deltaui::testing::Harness;

/// The x of the leftmost and rightmost red pixel (the text's color).
fn ink_span(h: &mut Harness) -> (u32, u32) {
    let img = h.render();
    let (mut lo, mut hi) = (u32::MAX, 0);
    for (x, _, p) in img.enumerate_pixels() {
        if p[0] > 150 && p[1] < 90 && p[2] < 90 {
            lo = lo.min(x);
            hi = hi.max(x);
        }
    }
    (lo, hi)
}

#[test]
fn align_moves_the_lines_in_the_box() {
    let label = |align| {
        move || {
            text("Hi")
                .align(align)
                .style(|s| s.width(200.0).color(rgb(255, 0, 0)))
        }
    };
    let mut start = Harness::with_size(200, 40, label(TextAlign::Start));
    let mut center = Harness::with_size(200, 40, label(TextAlign::Center));
    let mut end = Harness::with_size(200, 40, label(TextAlign::End));
    let (s, c, e) = (
        ink_span(&mut start),
        ink_span(&mut center),
        ink_span(&mut end),
    );
    assert!(s.0 < 10, "start: {s:?}");
    assert!(c.0 > 80 && c.1 < 120, "center: {c:?}");
    assert!(e.1 > 190, "end: {e:?}");
}

#[test]
fn max_lines_cuts_with_an_ellipsis() {
    let long = "one two three four five six seven eight nine ten eleven twelve thirteen";
    let mut free = Harness::with_size(120, 400, move || {
        column((text(long).wrap().style(|s| s.width(120.0)),))
    });
    let mut two = Harness::with_size(120, 400, move || {
        column((text(long).max_lines(2).style(|s| s.width(120.0)),))
    });
    free.pump_settled();
    two.pump_settled();
    let (a, b) = (free.find_text(long).unwrap(), two.find_text(long).unwrap());
    let (ha, hb) = (free.rect_of(a).height(), two.rect_of(b).height());
    assert!(ha > hb * 1.5, "all lines {ha}, two lines {hb}");
    assert!(two.is_ellipsized(b));
    assert!(!free.is_ellipsized(a));
}

/// VIS-05: items of different heights in a `wrap` start at the top of their line.
#[test]
fn wrap_aligns_items_to_the_top() {
    let (a, b) = (deltaui::NodeRef::new(), deltaui::NodeRef::new());
    let (ra, rb) = (a.clone(), b.clone());
    let mut h = Harness::with_size(300, 200, move || {
        wrap((
            container(empty())
                .style(|s| s.size(50.0, 20.0))
                .node_ref(&ra),
            container(empty())
                .style(|s| s.size(50.0, 60.0))
                .node_ref(&rb),
        ))
    });
    h.pump_settled();
    assert_eq!(a.rect().unwrap().y0, b.rect().unwrap().y0);
}
