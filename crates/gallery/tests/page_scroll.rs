//! Switching from a scrolled long page to a short one leaves the short one in view.

use deltaui::persist::persisted;
use deltaui::testing::Harness;

#[test]
fn a_short_page_after_a_scrolled_long_one_is_in_view() {
    let page = persisted("page", String::new());
    page.set("visuals".to_string());
    let mut h = Harness::with_size(1000, 700, gallery::app);
    h.animate(100);
    h.mouse_move((700.0, 400.0));
    for _ in 0..40 {
        h.scroll_wheel(0.0, 400.0);
    }
    h.animate(200);
    let scrolled = h
        .scrollers()
        .into_iter()
        .find(|&s| h.scroll_offset(s).1 > 300.0);
    assert!(scrolled.is_some(), "the long page scrolled");

    h.click_text("Counter");
    h.animate(300);
    for s in h.scrollers() {
        let (off, max) = (h.scroll_offset(s).1, h.scroll_max(s).1);
        assert!(off <= max, "offset {off} past the end {max}");
    }
    let reset = h.find_text("Reset").expect("the counter page shows");
    let r = h.rect_of(reset);
    assert!(
        r.y0 >= 0.0 && r.y1 <= 700.0,
        "the counter is in view: {r:?}"
    );
}
