//! Layout gaps found while building a dashboard: fill-width content inside a scroll area,
//! tables that grow with their rows, and clipped column headers.

use next_core::prelude::*;
use next_core::testing::Harness;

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
                .column(table_column("Action", |_: &Key| button("Revoke")).width(120.0))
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
    assert!(
        h.find_text("key-20").is_none(),
        "rows past the limit are not shown"
    );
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
        table(|| keys(1))
            .column(table_column("Backend", |k: &Key| text(k.name.clone())).width(300.0))
    });
    wide.pump();
    assert!(!ellipsis_shown(&wide), "a header that fits has none");
}

/// Leaf widgets reaching past `width`, ignoring what sits inside a nested scroller.
fn past_right(h: &Harness, width: f64) -> Vec<(String, f64, f64, String)> {
    let mut out = Vec::new();
    let past = |id| {
        let w = h.widget(id);
        let r = w
            .ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box());
        r.width() > 0.0 && r.x1 > width + 1.0
    };
    let mut stack = vec![(h.layer_roots()[0], 0usize)];
    while let Some((id, scrollers)) = stack.pop() {
        let w = h.widget(id);
        let r = extent(h, id);
        let children = w.children();
        let scrollers = scrollers + usize::from(w.short_type_name() == "Portal");
        if scrollers > 1 {
            continue;
        }
        if past(id) && !children.iter().any(|c| past(c.id())) {
            out.push((
                w.short_type_name().to_string(),
                r.x0,
                r.x1,
                h.texts(id).join("|").chars().take(40).collect(),
            ));
        }
        for c in children {
            stack.push((c.id(), scrollers));
        }
    }
    out
}

#[derive(Clone, PartialEq)]
struct Person {
    email: String,
    requests: u32,
}

fn dashboard() -> impl View {
    let page = signal(0);
    let data = || {
        next_core::ChartData::new(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]).series(
            next_core::series("requests", [3.0, 5.0, 0.0, 8.0, 2.0, 4.0, 6.0]),
        )
    };
    row((
        sidebar(page)
            .text_item(0, "Overview")
            .text_item(1, "Users")
            .collapse_below(700.0),
        scroll(
            column((
                wrap((
                    text("Total requests 12,345").style(|s| s.width(500.0)),
                    text("Tokens 99,999").style(|s| s.width(500.0)),
                    text("Cost 123.45").style(|s| s.width(500.0)),
                )),
                bar_chart(data),
                donut_chart(data),
                table(|| {
                    (0..3)
                        .map(|i| Person {
                            email: format!("user{i}@example.com"),
                            requests: i,
                        })
                        .collect::<Vec<_>>()
                })
                .column(table_column("Email", |p: &Person| text(p.email.clone())).flex(1.0))
                .column(
                    table_column("Requests", |p: &Person| text(p.requests.to_string())).width(90.0),
                )
                .auto_height(),
            ))
            .style(|s| s.fill_width()),
        )
        .flex(1.0),
    ))
}

#[test]
fn a_dashboard_fits_a_phone_width() {
    for width in [360, 412, 600] {
        let mut h = Harness::with_size(width, 800, dashboard);
        h.pump();
        h.render();
        let over = past_right(&h, f64::from(width));
        assert!(over.is_empty(), "at {width}: {over:#?}");
    }
}

fn people() -> Vec<Person> {
    vec![Person {
        email: "someone.long@example.com".into(),
        requests: 10,
    }]
}

#[test]
fn a_table_with_scroll_x_scrolls_when_its_columns_are_wider_than_the_window() {
    let mut h = Harness::with_size(360, 400, || {
        table(people)
            .column(table_column("Email", |p: &Person| text(p.email.clone())).width(300.0))
            .column(
                table_column("Requests", |p: &Person| text(p.requests.to_string())).width(200.0),
            )
            .scroll_x()
            .auto_height()
    });
    h.pump();
    h.render();
    let at = |h: &Harness| extent(h, h.find_text("Requests").expect("header"));
    assert!(
        at(&h).x0 > 300.0,
        "the second column keeps its width: {:?}",
        at(&h)
    );
    let before = at(&h).x0;
    h.mouse_move((100.0, 10.0));
    h.scroll_wheel(-150.0, 0.0);
    h.animate(300);
    assert!(at(&h).x0 < before, "the header scrolls with the table");
}

#[test]
fn a_table_with_scroll_x_still_fills_a_wide_window() {
    let mut h = Harness::with_size(1000, 400, || {
        table(people)
            .column(table_column("Email", |p: &Person| text(p.email.clone())).flex(1.0))
            .column(
                table_column("Requests", |p: &Person| text(p.requests.to_string())).width(100.0),
            )
            .scroll_x()
            .auto_height()
    });
    h.pump();
    h.render();
    let x1 = extent(&h, h.find_text("Requests").expect("header")).x1;
    assert!(x1 > 850.0, "the table reaches the right edge: {x1}");
}
