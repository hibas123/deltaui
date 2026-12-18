//! Resizing table columns by the handles in the header.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use kurbo::Vec2;

fn x_of(h: &Harness, label: &str) -> f64 {
    let id = h
        .find_text(label)
        .unwrap_or_else(|| panic!("{label} not shown"));
    (h.widget(id).ctx().window_transform() * kurbo::Point::ORIGIN).x
}

/// A table of three columns A, B, C (cells "a1", "b1", …); `None` is a flexible column.
fn table_of(widths: [Option<f64>; 3], scroll_x: bool) -> Harness {
    Harness::with_size(600, 300, move || {
        let mut t = table(|| vec![1u32, 2, 3]);
        for (i, width) in widths.iter().enumerate() {
            let prefix = ["a", "b", "c"][i];
            let mut c = table_column(["A", "B", "C"][i], move |n: &u32| {
                text(format!("{prefix}{n}"))
            });
            if let Some(width) = width {
                c = c.width(*width);
            }
            t = t.column(c);
        }
        if scroll_x { t.scroll_x() } else { t }
    })
}

/// Drags the handle after column `index` by `dx` and returns where it started.
fn drag_handle(h: &mut Harness, index: usize, dx: f64) {
    let handle = h.find_cursor(deltaui::Cursor::ResizeH)[index];
    let p = h.center_of(handle);
    h.drag(p, p + Vec2::new(dx, 0.0), 6);
}

#[test]
fn two_flexible_columns_trade_width_at_their_handle() {
    let mut h = table_of([None, None, None], false);
    let (b, c) = (x_of(&h, "B"), x_of(&h, "C"));
    drag_handle(&mut h, 0, 60.0);
    assert_eq!(
        x_of(&h, "B"),
        b + 60.0,
        "the edge follows the pointer exactly"
    );
    assert_eq!(x_of(&h, "C"), c, "the column after the neighbor stays");
    // The cells of the rows follow the header.
    assert_eq!(x_of(&h, "b1"), x_of(&h, "B"));
    assert_eq!(x_of(&h, "c3"), x_of(&h, "C"));
}

#[test]
fn flexible_columns_keep_their_ratio_when_the_table_changes_its_width() {
    let mut h = table_of([None, None, None], false);
    drag_handle(&mut h, 0, 60.0);
    let (a, b) = (x_of(&h, "B") - x_of(&h, "A"), x_of(&h, "C") - x_of(&h, "B"));
    assert!(a > b, "A is wider than B now");
    h.resize(900, 300);
    let (a2, b2) = (x_of(&h, "B") - x_of(&h, "A"), x_of(&h, "C") - x_of(&h, "B"));
    assert!(a2 > a && b2 > b, "both grow with the window");
    assert!(a2 > b2, "A stays wider than B");
}

#[test]
fn a_fixed_column_moves_the_edge_by_exactly_the_drag() {
    let mut h = table_of([Some(100.0), Some(100.0), Some(100.0)], false);
    let (b, c) = (x_of(&h, "B"), x_of(&h, "C"));
    drag_handle(&mut h, 0, 60.0);
    assert_eq!(x_of(&h, "B"), b + 60.0);
    assert_eq!(x_of(&h, "C"), c + 60.0);
}

#[test]
fn a_column_at_its_minimum_does_not_run_away_from_the_pointer() {
    let mut h = table_of([Some(100.0), None, None], false);
    let handle = h.find_cursor(deltaui::Cursor::ResizeH)[0];
    let start = h.center_of(handle);
    // Far past the minimum width, then back to where the press was: the column has its
    // old width again.
    let b = x_of(&h, "B");
    h.mouse_move(start);
    h.mouse_down();
    for dx in [-20.0, -80.0, -200.0, -80.0, -20.0, 0.0] {
        h.mouse_move(start + Vec2::new(dx, 0.0));
    }
    h.mouse_up();
    assert_eq!(x_of(&h, "B"), b);
}

#[test]
fn a_flexible_column_before_a_fixed_one_resizes_it_from_the_other_side() {
    let mut h = table_of([None, None, Some(100.0)], false);
    let c = x_of(&h, "C");
    drag_handle(&mut h, 1, -40.0);
    assert_eq!(x_of(&h, "C"), c - 40.0);
}

#[test]
fn a_flexible_column_of_a_scrolling_table_becomes_fixed() {
    let mut h = table_of([None, None, None], true);
    let (a, b) = (x_of(&h, "A"), x_of(&h, "B"));
    drag_handle(&mut h, 0, 50.0);
    assert_eq!(x_of(&h, "A"), a);
    assert_eq!(x_of(&h, "B"), b + 50.0);
    assert_eq!(x_of(&h, "b2"), x_of(&h, "B"));
}
