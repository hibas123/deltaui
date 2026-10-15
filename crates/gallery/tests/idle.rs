//! An idle app must not keep animating (that would burn CPU/GPU continuously).

use nativegui::masonry::widgets::Button;
use nativegui::testing::Harness;

#[test]
fn idle_gallery_requests_no_frames() {
    let mut h = Harness::with_size(980, 680, gallery::app);
    for _ in 0..3 {
        h.animate(16);
    }
    assert!(
        !h.root().needs_anim(),
        "hidden spinners or timers keep the app animating"
    );

    // A visible spinner animates; hiding it again stops the animation.
    h.click_text("Layout");
    h.animate(16);
    assert!(
        h.root().needs_anim(),
        "the visible spinner on the Layout page should animate"
    );
    h.click_text("Counter");
    h.animate(16);
    h.animate(16);
    assert!(!h.root().needs_anim());
    assert!(!h.find_all::<Button>().is_empty());
}
