//! A `virtual_list` with a huge row count leaves the layout around it alone.

use deltaui::prelude::*;
use deltaui::testing::Harness;

/// Bottom edge of the footer in: column(header, virtual_list(rows), footer) in an 800x600 window.
fn footer_bottom(rows: usize) -> f64 {
    let mut h = Harness::with_size(800, 600, move || {
        column((
            text("header"),
            virtual_list(move || rows, |i| text(format!("row {i}")))
                .style(|s| s.fill_width().fill_height())
                .flex(1.0),
            text("footer"),
        ))
        .style(|s| s.fill_width().fill_height())
    });
    for _ in 0..10 {
        h.pump();
    }
    let footer = h.find_text("footer").expect("footer is on screen");
    h.rect_of(footer).y1
}

#[test]
fn footer_stays_at_the_bottom_for_a_long_list() {
    let y = footer_bottom(1_000_000);
    assert!((y - 600.0).abs() < 1.0, "footer ends at {y}");
}

#[test]
fn footer_stays_at_the_bottom_for_a_huge_list() {
    for rows in [
        5_000_000,
        40_000_000,
        100_000_000,
        1_000_000_000,
        137_438_953_440,
    ] {
        let y = footer_bottom(rows);
        assert!((y - 600.0).abs() < 1.0, "{rows} rows: footer ends at {y}");
    }
}

const HUGE: usize = 137_438_953_440;

/// A bare list in an 800x600 window.
fn list(rows: usize) -> Harness {
    Harness::with_size(800, 600, move || {
        virtual_list(move || rows, |i| text(format!("row {i}")))
            .style(|s| s.fill_width().fill_height())
    })
}

/// The rows that are built, as (index, top edge relative to the viewport's top).
fn built(h: &Harness) -> Vec<(usize, f64)> {
    let area = h.scrollers()[0];
    let top = h.rect_of(area).y0;
    let mut rows: Vec<(usize, f64)> = h
        .all_texts()
        .iter()
        .filter_map(|t| t.strip_prefix("row ")?.parse().ok())
        .filter_map(|i: usize| Some((i, h.rect_of(h.find_text(&format!("row {i}"))?).y0 - top)))
        .collect();
    rows.sort_by_key(|r| r.0);
    rows
}

/// Every built row is where the scroll offset says, and some are in view.
fn assert_rows_follow_offset(h: &Harness, what: &str) {
    let area = h.scrollers()[0];
    let offset = h.scroll_offset(area).1;
    let rows = built(h);
    assert!(rows.len() >= 10, "{what}: only {} rows built", rows.len());
    let pitch = rows[1].1 - rows[0].1;
    assert!(pitch > 5.0, "{what}: row pitch {pitch}");
    for (i, y) in &rows {
        let want = *i as f64 * pitch - offset;
        assert!(
            (y - want).abs() < 1.5,
            "{what}: row {i} is at {y}, the offset {offset} puts it at {want} (pitch {pitch})"
        );
    }
    assert!(
        rows.iter().any(|(_, y)| (0.0..580.0).contains(y)),
        "{what}: no row in view: {rows:?}"
    );
}

#[test]
fn a_huge_list_shows_the_rows_at_the_scroll_offset() {
    let mut h = list(HUGE);
    let area = h.scrollers()[0];
    assert_rows_follow_offset(&h, "at the top");
    let (_, max) = h.scroll_max(area);
    // The range is the whole list, not what the layout holds.
    assert!(max > 2.0e12, "scroll range {max}");
    for v in [1.0e6, 3.3e9, 1.234_567_89e12, 2.0e12 + 0.25, max / 2.0] {
        h.scroll_area_to(area, 0.0, v);
        h.pump();
        h.pump();
        assert_eq!(h.scroll_offset(area).1, v, "the offset stays exact");
        assert_rows_follow_offset(&h, &format!("at {v}"));
    }
}

#[test]
fn a_huge_list_scrolls_in_small_steps_across_its_windows() {
    let mut h = list(HUGE);
    let area = h.scrollers()[0];
    h.scroll_area_to(area, 0.0, 9.0e11);
    h.pump();
    h.mouse_move((100.0, 100.0));
    let mut previous = h.scroll_offset(area).1;
    // Far more than one window of content (about 4M px), in steps a mouse wheel makes.
    for step in 0..400 {
        h.scroll_wheel(0.0, 50_000.0);
        let now = h.scroll_offset(area).1;
        assert!(now > previous, "step {step}: {previous} -> {now}");
        previous = now;
        assert_rows_follow_offset(&h, &format!("step {step}"));
    }
    assert!(previous - 9.0e11 > 1.0e7, "scrolled {}", previous - 9.0e11);
    // And back up.
    for step in 0..400 {
        h.scroll_wheel(0.0, -50_000.0);
        assert_rows_follow_offset(&h, &format!("back, step {step}"));
    }
    assert!((h.scroll_offset(area).1 - 9.0e11).abs() < 1.0);
}

#[test]
fn the_end_of_a_huge_list_can_be_reached() {
    let mut h = list(HUGE);
    let area = h.scrollers()[0];
    let (_, max) = h.scroll_max(area);
    h.scroll_area_to(area, 0.0, max);
    h.pump();
    h.pump();
    assert_eq!(h.scroll_offset(area).1, max);
    assert_rows_follow_offset(&h, "at the end");
    let rows = built(&h);
    let (last, y) = *rows.last().unwrap();
    assert_eq!(last, HUGE - 1, "the last row is built");
    let bottom = h.rect_of(h.find_text(&format!("row {last}")).unwrap()).y1 - h.rect_of(area).y0;
    let view = h.rect_of(area).height();
    assert!(
        (bottom - view).abs() < 2.0,
        "the last row ends at {bottom} of {view} (starts {y})"
    );
}

/// What a list shows at `offset`, as pixels without the scroll bar.
fn picture(rows: usize, offset: f64, tiles: bool) -> (u32, u32, Vec<u8>) {
    let mut h = Harness::with_size(800, 600, move || {
        // A set height: that of a line of text depends on the system's fonts.
        virtual_list(
            move || rows,
            |_| text("same on every row").style(|s| s.height(20.0)),
        )
        .style(|s| s.fill_width().fill_height())
    });
    h.force_scroll_tiles(Some(tiles));
    h.pump();
    let area = h.scrollers()[0];
    h.scroll_area_to(area, 0.0, offset);
    for _ in 0..8 {
        h.pump();
    }
    let mut image = h.render();
    for _ in 0..4 {
        image = h.render();
    }
    let (w, h) = image.dimensions();
    (w, h, image.into_raw())
}

/// The same row boundary in a huge list and in a short one looks the same.
#[test]
fn a_huge_list_is_drawn_like_a_short_one() {
    for tiles in [false, true] {
        // The rows are 20 px: the same distance from a row's top.
        let (w, h, near) = picture(10_000, 20.0 * 300.0 + 7.0, tiles);
        let (_, _, far) = picture(HUGE, 20.0 * 90_000_000_000.0 + 7.0, tiles);
        let at = |img: &[u8], x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [img[i], img[i + 1], img[i + 2], img[i + 3]]
        };
        // Left of the scroll bar.
        let area: Vec<(u32, u32)> = (0..h)
            .flat_map(|y| (0..w - 16).map(move |x| (x, y)))
            .collect();
        let ink = area
            .iter()
            .filter(|&&(x, y)| at(&near, x, y) != at(&near, w - 20, y))
            .count();
        assert!(ink > 500, "tiles {tiles}: the short list is empty ({ink})");
        let differing = area
            .iter()
            .filter(|&&(x, y)| at(&near, x, y) != at(&far, x, y))
            .count();
        assert_eq!(differing, 0, "tiles {tiles}: {differing} pixels differ");
    }
}
