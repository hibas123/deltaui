use std::time::Duration;

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn idle_time_grows_until_the_next_input() {
    let name = signal(String::new());
    let mut h = Harness::with_size(200, 100, move || text_input(name));
    h.render();
    deltaui::idle_time();
    let minute = Duration::from_secs(60);
    deltaui::reactive::advance_clock(minute);
    assert!(deltaui::idle_time() >= minute);
    h.mouse_move((10.0, 10.0));
    assert!(deltaui::idle_time() < minute);
    deltaui::reactive::advance_clock(minute);
    h.type_text("a");
    assert!(deltaui::idle_time() < minute);
}
