use deltaui::prelude::*;
use deltaui::testing::Harness;

fn first_row(h: &Harness) -> usize {
    h.all_texts()
        .iter()
        .filter_map(|t| t.strip_prefix("Row ")?.parse().ok())
        .min()
        .unwrap()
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

#[test]
fn wheel_scrolls_while_a_tooltip_is_open() {
    let mut h = Harness::new(|| {
        column((
            button("Hover").tooltip("A hint"),
            virtual_list(|| 10_000, |i| text(format!("Row {i}"))).style(|s| s.height(300.0)),
        ))
    });
    h.press_key(ui_events::keyboard::NamedKey::Tab);
    h.animate(1500);
    assert!(h.find_text("A hint").is_some(), "tooltip open");
    let before = first_row(&h);
    // The pointer is over the list now, with the tooltip still open for a moment.
    h.mouse_move((100.0, 200.0));
    for _ in 0..20 {
        h.scroll_wheel(0.0, 120.0);
    }
    assert!(first_row(&h) > before);
}

#[test]
fn a_tap_leaves_no_focus_ring_but_the_keyboard_brings_it_back() {
    use ui_events::keyboard::NamedKey;
    let mut h = Harness::new(|| column((button("One"), button("Two"))));
    let one = h.find_text("One").unwrap();
    let r = h.rect_of(one);
    h.touch_down(1, r.center());
    h.touch_up(1, r.center());
    let img = h.render().into_raw();
    let mut fresh = Harness::new(|| column((button("One"), button("Two"))));
    assert_eq!(img, fresh.render().into_raw(), "no ring after a tap");
    h.press_key(NamedKey::ArrowRight);
    assert_ne!(img, h.render().into_raw(), "the ring is back after a key");
}

/// VIS-07: after a touch, focus that code moves (a drawer focusing its first item) shows no ring
/// either; a mouse press brings rings back for code-moved focus.
#[test]
fn focus_moved_by_code_after_a_touch_has_no_ring() {
    let ui = || column((button("One"), button("Two")));
    let mut h = Harness::new(ui);
    let (one, two) = (h.find_text("One").unwrap(), h.find_text("Two").unwrap());
    let plain = Harness::new(ui).render().into_raw();
    let r = h.rect_of(one);
    h.touch_down(1, r.center());
    h.touch_up(1, r.center());
    h.focus(two);
    assert_eq!(h.render().into_raw(), plain, "no ring after a touch");
    h.click(one);
    h.focus(two);
    assert_ne!(
        h.render().into_raw(),
        plain,
        "the ring shows after a mouse press"
    );
}
