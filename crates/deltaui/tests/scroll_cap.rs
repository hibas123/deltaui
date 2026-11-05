//! `scroll(..).max_height(..)`: as tall as its content, up to a cap.

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn y_of(h: &Harness, label: &str) -> f64 {
    let id = h.find_text(label).unwrap();
    let w = h.widget(id);
    w.ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box())
        .y0
}

fn page(lines: usize) -> Harness {
    Harness::with_size(300, 700, move || {
        column((
            scroll(column(
                (0..lines)
                    .map(|i| text(format!("line {i}")))
                    .collect::<Vec<_>>(),
            ))
            .max_height(200.0),
            text("below"),
        ))
    })
}

#[test]
fn a_short_content_keeps_its_height_and_a_long_one_is_capped() {
    let short = y_of(&page(2), "below");
    let long = y_of(&page(60), "below");
    assert!(short < 100.0, "two lines take their own height: {short}");
    assert!(
        (long - 200.0).abs() < 12.0,
        "sixty lines stop at the cap: {long}"
    );
}

#[test]
fn ellipsized_text_does_not_widen_the_scroll_extent() {
    use std::{cell::Cell, rc::Rc};
    let long =
        "A very long notification title that goes on and on and on and on and on and on and on";
    let id = Rc::new(Cell::new(None));
    let id2 = id.clone();
    let mut h = Harness::with_size(360, 400, move || {
        let s = scroll(
            column((
                row((
                    text("ic"),
                    column((text(long).ellipsis(),)).flex(1.0),
                    button(text("X")),
                )),
                text("second"),
            ))
            .style(|s| s.fill_width()),
        )
        .style(|s| s.fill_width().fill_height())
        .build();
        id2.set(Some(s.id()));
        s
    });
    h.pump();
    assert_eq!(h.scroll_max(id.get().unwrap()).0, 0.0);
}

#[test]
fn flex_equal_gives_equal_widths() {
    use std::{cell::RefCell, rc::Rc};
    let ids: Rc<RefCell<Vec<deltaui::NodeId>>> = Rc::default();
    let ids2 = ids.clone();
    let mut h = Harness::with_size(400, 100, move || {
        let bs: Vec<_> = ["1", "10", "100"]
            .into_iter()
            .map(|l| {
                let b = button(text(l)).flex_equal(1.0).build();
                ids2.borrow_mut().push(b.id());
                b
            })
            .collect();
        row(bs).style(|s| s.fill_width())
    });
    h.pump();
    let ids = ids.borrow();
    let w: Vec<f64> = ids.iter().map(|i| h.rect_of(*i).width()).collect();
    assert!(
        (w[0] - w[1]).abs() < 0.5 && (w[1] - w[2]).abs() < 0.5,
        "{w:?}"
    );
}
