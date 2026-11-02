//! `scroll(..).max_height(..)`: as tall as its content, up to a cap.

use next_core::prelude::*;
use next_core::testing::Harness;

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
