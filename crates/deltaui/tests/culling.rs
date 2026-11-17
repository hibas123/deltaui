//! Paint and hit testing skip subtrees that are out of view (PERF-02), but not what reaches into
//! the view from them: children that overflow their row, shadows, transforms.
#![cfg(feature = "testing")]

use deltaui::prelude::*;
use deltaui::testing::Harness;

const RED: Color = Color::from_rgb8(255, 0, 0);

fn is_red(p: &image::Rgba<u8>) -> bool {
    p[0] > 200 && p[1] < 60 && p[2] < 60
}

/// A 200 × 200 window: a 220 px block, then a 20 px row (220 to 240, below the window) whose
/// 140 px child is centered on it, so it spans 160 to 300 and reaches into the view.
fn overflowing(tapped: Signal<u32>) -> impl View {
    column((
        container(empty()).style(|s| s.height(220.0)),
        row((container(empty())
            .style(|s| s.width(40.0).height(140.0).background(RED))
            .align_self(UnitPoint::CENTER)
            .on_tap(move |_| tapped.update(|n| *n += 1)),))
        .style(|s| s.height(20.0)),
    ))
    .style(|s| s.gap(0.0))
}

#[test]
fn a_row_out_of_view_still_draws_and_hits_what_reaches_into_view() {
    let tapped = signal(0u32);
    let mut h = Harness::with_size(200, 200, move || overflowing(tapped));
    let img = h.render();
    assert!(
        is_red(img.get_pixel(20, 190)),
        "the child reaching up from the row below the window is drawn"
    );
    h.click_at((20.0, 190.0));
    assert_eq!(tapped.get(), 1, "and it takes the click");
}

#[test]
fn a_shadow_from_out_of_view_is_drawn() {
    let mut h = Harness::with_size(200, 200, || {
        column((
            container(empty()).style(|s| s.height(205.0)),
            // A row below the window with a card whose shadow is cast 20 px upwards.
            row((container(empty())
                .style(|s| s.width(60.0).height(20.0).shadow(0.0, -20.0, 0.0, RED)),))
            .style(|s| s.height(20.0)),
        ))
        .style(|s| s.gap(0.0))
    });
    let img = h.render();
    assert!(
        is_red(img.get_pixel(20, 195)),
        "the shadow of the card below the window is drawn"
    );
}

#[test]
fn a_transformed_child_from_out_of_view_is_drawn() {
    let mut h = Harness::with_size(200, 200, || {
        column((
            container(empty()).style(|s| s.height(220.0)),
            row((container(empty()).style(|s| {
                s.width(60.0)
                    .height(20.0)
                    .background(RED)
                    .translate(0.0, -40.0)
            }),))
            .style(|s| s.height(20.0)),
        ))
        .style(|s| s.gap(0.0))
    });
    let img = h.render();
    assert!(
        is_red(img.get_pixel(20, 190)),
        "the child moved up into the window is drawn"
    );
}

#[test]
fn a_long_list_skips_what_is_out_of_view() {
    let mut h = Harness::with_size(400, 300, || {
        scroll(column(
            (0..2000)
                .map(|i| row((text(format!("row {i}")), button("ok"))))
                .collect::<Vec<_>>(),
        ))
    });
    h.pump();
    let win = h.window();
    deltaui::low_level::with_tree(|t| t.frame(win));
    let before = deltaui::low_level::with_tree(|t| t.stats.culled);
    deltaui::low_level::with_tree(|t| t.frame(win));
    let culled = deltaui::low_level::with_tree(|t| t.stats.culled) - before;
    // One visit per row out of view, none for the label and button inside it.
    assert!(culled < 2100, "{culled} nodes visited out of view");
}

#[test]
fn a_following_scroll_area_keeps_its_end_in_view() {
    let lines = signal(vec![String::from("first")]);
    let mut h = Harness::with_size(300, 100, move || {
        terminal(move || {
            lines
                .get()
                .into_iter()
                .map(|l| TerminalLine::new(LineKind::Output, l))
                .collect::<Vec<_>>()
        })
    });
    h.pump();
    for i in 0..50 {
        lines.update(|l| l.push(format!("line {i}")));
    }
    h.pump();
    let area = h.scrollers()[0];
    let (_, max) = h.scroll_max(area);
    assert!(max > 0.0);
    assert_eq!(h.scroll_offset(area).1, max, "the newest line is in view");
}
