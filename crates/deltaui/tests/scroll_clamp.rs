//! A scroll offset follows content that shrinks: switching a scrolled page to a shorter one
//! leaves nothing out of reach.

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn shorter_content_pulls_the_offset_back_to_its_end() {
    let mut rows = None;
    let mut h = Harness::with_size(300, 200, || {
        let n = signal(60usize);
        rows = Some(n);
        scroll(column(for_each(
            move || (0..n.get()).collect::<Vec<_>>(),
            |i| *i,
            |i| text(format!("Row {i}")),
        )))
        .style(|s| s.fill_width().fill_height())
    });
    let rows = rows.unwrap();
    let area = h.scrollers()[0];
    h.mouse_move((100.0, 100.0));
    for _ in 0..30 {
        h.scroll_wheel(0.0, 400.0);
    }
    h.animate(100);
    let (_, max) = h.scroll_max(area);
    assert!(h.scroll_offset(area).1 > 500.0 && h.scroll_offset(area).1 <= max);

    // A shorter page: still scrollable, the offset moves to its new end.
    rows.set(15);
    h.pump();
    let (_, max) = h.scroll_max(area);
    assert!(max > 0.0);
    assert_eq!(h.scroll_offset(area).1, max);
    assert!(h.find_text("Row 14").is_some());

    // Content that fits: back at the top, the first row shows.
    rows.set(3);
    h.pump();
    assert_eq!(h.scroll_offset(area).1, 0.0);
    let first = h.find_text("Row 0").unwrap();
    assert!(h.rect_of(first).y0 >= 0.0, "the first row is in view");
}
