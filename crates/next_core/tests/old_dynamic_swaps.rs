//! A `dynamic` view that is swapped several times before the next frame.

use next_core::prelude::*;
use next_core::testing::Harness;

#[test]
fn a_dynamic_view_swapped_twice_in_one_frame_does_not_panic() {
    let which = signal(0);
    let mut h = Harness::new(move || {
        column((
            dynamic(move || which.get(), |n| text(format!("page {n}"))),
            dynamic(move || which.get(), |n| text(format!("other {n}"))),
        ))
    });
    h.pump_settled();
    // Without `batch` each write queues its own swap of the same wrapper.
    which.set(1);
    which.set(2);
    which.set(3);
    h.pump_settled();
    assert!(h.find_text("page 3").is_some());
    assert!(h.find_text("other 3").is_some());
    assert!(h.find_text("page 1").is_none());
}
