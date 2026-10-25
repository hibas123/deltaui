//! Layout gaps found while building a dashboard: fill-width content inside a scroll area,
//! tables that grow with their rows, and clipped column headers.

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn extent(h: &Harness, id: masonry::core::WidgetId) -> masonry::kurbo::Rect {
    let w = h.widget(id);
    w.ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box())
}

#[derive(Clone, PartialEq, Debug)]
struct Key {
    name: String,
}

fn keys(n: usize) -> Vec<Key> {
    (0..n)
        .map(|i| Key {
            name: format!("key-{i}"),
        })
        .collect()
}

#[test]
fn fill_width_inside_a_vertical_scroll_takes_the_viewport_width() {
    let mut h = Harness::with_size(1300, 600, || {
        scroll(
            column((
                text("short"),
                table(|| keys(3))
                    .column(table_column("Name", |k: &Key| text(k.name.clone())).flex(1.0))
                    .auto_height(),
            ))
            .style(|s| s.fill_width()),
        )
    });
    h.pump();
    let name = h.find_text("Name").expect("header shown");
    // The flexible column reaches far right instead of hugging the text.
    let x1 = extent(&h, name).x1;
    assert!(x1 > 1000.0, "the Name column ends at {x1} of 1300");
}

#[test]
fn an_auto_height_table_shows_all_its_rows_even_with_buttons() {
    let mut h = Harness::with_size(800, 800, || {
        column((
            table(|| keys(4))
                .column(table_column("Name", |k: &Key| text(k.name.clone())))
                .column(
                    table_column("Action", |_: &Key| button("Revoke"))
                        .width(120.0),
                )
                .auto_height(),
            text("below"),
        ))
    });
    h.pump();
    let last = h.find_text("key-3").expect("last row shown");
    let below = h.find_text("below").expect("text below shown");
    assert!(
        extent(&h, last).y1 <= extent(&h, below).y0 + 0.5,
        "the last row overlaps what follows the table"
    );
    let buttons: Vec<_> = (0..4).filter(|_| h.find_text("Revoke").is_some()).collect();
    assert!(!buttons.is_empty());
}

#[test]
fn an_auto_height_table_stops_growing_at_max_rows() {
    let mut h = Harness::with_size(800, 800, || {
        column((
            table(|| keys(50))
                .column(table_column("Name", |k: &Key| text(k.name.clone())))
                .auto_height()
                .max_rows(5),
            text("below"),
        ))
    });
    h.pump();
    assert!(h.find_text("key-4").is_some());
    assert!(h.find_text("key-20").is_none(), "rows past the limit are not shown");
    let below = h.find_text("below").unwrap();
    assert!(extent(&h, below).y0 < 400.0);
}

fn ellipsis_shown(h: &Harness) -> bool {
    h.find_text("…")
        .is_some_and(|id| !h.widget(id).ctx().is_stashed())
}

#[test]
fn a_narrow_column_header_is_cut_with_an_ellipsis() {
    let mut h = Harness::with_size(600, 300, || {
        table(|| keys(1))
            .column(table_column("Backend", |k: &Key| text(k.name.clone())).width(60.0))
            .column(table_column("Status", |_: &Key| text("ok")))
    });
    h.pump();
    assert!(ellipsis_shown(&h), "the cut header shows an ellipsis");
    let mut wide = Harness::with_size(600, 300, || {
        table(|| keys(1)).column(table_column("Backend", |k: &Key| text(k.name.clone())).width(300.0))
    });
    wide.pump();
    assert!(!ellipsis_shown(&wide), "a header that fits has none");
}
