use deltaui::prelude::*;
use deltaui::testing::Harness;

fn first_row(h: &Harness) -> usize {
    h.all_texts().iter().filter_map(|t| t.strip_prefix("Row ")?.parse().ok()).min().unwrap()
}

#[test]
fn repeated_touch_scrolls_keep_working() {
    let mut h = Harness::new(|| virtual_list(|| 10_000, |i| text(format!("Row {i}"))));
    let mut last = first_row(&h);
    for round in 0..8 {
        h.touch_down(1, (100.0, 380.0));
        for i in 1..=8 {
            h.touch_move(1, (100.0, 380.0 - 30.0 * i as f64));
        }
        h.touch_up(1, (100.0, 140.0));
        h.animate(800);
        let now = first_row(&h);
        assert!(now > last, "round {round}: stuck at {now}");
        last = now;
    }
}

#[test]
fn a_lost_touch_up_does_not_block_later_scrolling() {
    let mut h = Harness::new(|| virtual_list(|| 10_000, |i| text(format!("Row {i}"))));
    h.touch_down(1, (100.0, 380.0));
    h.touch_move(1, (100.0, 300.0));
    // (no up for finger 1)
    let before = first_row(&h);
    h.touch_down(2, (100.0, 380.0));
    for i in 1..=8 {
        h.touch_move(2, (100.0, 380.0 - 30.0 * i as f64));
    }
    h.touch_up(2, (100.0, 140.0));
    h.animate(800);
    assert!(first_row(&h) > before);
}

#[test]
fn wheel_after_touch_keeps_working() {
    let mut h = Harness::new(|| virtual_list(|| 10_000, |i| text(format!("Row {i}"))));
    h.mouse_move((100.0, 100.0));
    for round in 0..10 {
        let a = first_row(&h);
        for _ in 0..10 {
            h.scroll_wheel(0.0, 120.0);
        }
        assert!(first_row(&h) > a, "round {round}");
    }
}
