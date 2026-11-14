//! Table paging, `stick_to_bottom` and the number/date validators.

use deltaui::prelude::*;
use deltaui::reactive::Signal;
use deltaui::testing::Harness;
use deltaui::validate;

fn table_harness(page: Signal<usize>, sort: Signal<Option<(usize, bool)>>) -> Harness {
    Harness::with_size(480, 520, move || {
        table(|| (0..120u32).collect::<Vec<_>>())
            .column(table_column("Id", |i: &u32| text(format!("id {i}"))).sort_by_key(|i| *i))
            .page_size(50)
            .page(page)
            .sort(sort)
    })
}

#[test]
fn a_paged_table_shows_one_page_and_a_footer() {
    let page = Signal::new(0usize);
    let sort = Signal::new(None);
    let mut h = table_harness(page, sort);
    h.pump();
    assert!(h.find_text("1–50 of 120").is_some());
    assert!(h.find_text("id 0").is_some());
    assert!(h.find_text("id 60").is_none());

    h.click(h.find_label("Next page").expect("next button"));
    assert_eq!(page.get(), 1);
    assert!(h.find_text("51–100 of 120").is_some());
    assert!(h.find_text("id 60").is_some());
    assert!(h.find_text("id 0").is_none());

    h.click(h.find_label("Next page").unwrap());
    h.click(h.find_label("Next page").unwrap());
    assert_eq!(page.get(), 2, "stops at the last page");
    assert!(h.find_text("101–120 of 120").is_some());

    // Another sort order starts at the first page again; sorting covers all rows.
    sort.set(Some((0, false)));
    h.pump();
    assert_eq!(page.get(), 0);
    assert!(h.find_text("id 119").is_some());
    h.click(h.find_label("Previous page").unwrap());
    assert_eq!(page.get(), 0, "stays on the first page");
}

#[test]
fn validators() {
    assert!(validate::number(" 12.5 ").is_ok());
    assert!(validate::number("-3").is_ok());
    assert!(validate::number("1,5").is_err());
    assert!(validate::number("").is_err());
    assert!(validate::number("NaN").is_err());
    assert!(validate::integer("42").is_ok());
    assert!(validate::integer("4.2").is_err());
    assert!(validate::range("5", 1.0, 10.0).is_ok());
    assert!(validate::range("11", 1.0, 10.0).is_err());
    assert!(validate::range("x", 1.0, 10.0).is_err());
    assert!(validate::date("2026-02-28").is_ok());
    assert!(validate::date("2024-02-29").is_ok());
    assert!(validate::date("2026-02-30").is_err());
    assert!(validate::date("2026-2-3").is_err());
    assert!(validate::date("26-02-03").is_err());
    assert!(validate::date("2026-13-01").is_err());
    assert!(validate::date("2026-01-01-01").is_err());
}

#[test]
fn stick_to_bottom_follows_new_lines() {
    let lines = Signal::new(30usize);
    let mut h = Harness::with_size(300, 200, move || {
        scroll(dynamic(
            move || lines.get(),
            |n| {
                column(
                    (0..n)
                        .map(|i| text(format!("line {i}")))
                        .collect::<Vec<_>>(),
                )
            },
        ))
        .stick_to_bottom()
    });
    h.pump();
    let area = h.scrollers()[0];
    // Not scrolled yet: scroll to the end once, as a user would.
    h.scroll_wheel(0.0, 100_000.0);
    h.pump();
    let (_, max) = h.scroll_max(area);
    assert!(h.scroll_offset(area).1 >= max - 1.0);
    lines.set(60);
    h.pump();
    let (_, max2) = h.scroll_max(area);
    assert!(max2 > max);
    assert!(
        h.scroll_offset(area).1 >= max2 - 1.0,
        "followed the new end"
    );
    // Scrolling up stops the following.
    h.scroll_wheel(0.0, -200.0);
    h.pump();
    let before = h.scroll_offset(area).1;
    lines.set(90);
    h.pump();
    assert!(
        h.scroll_offset(area).1 <= before + 1.0,
        "stays where the user is"
    );
}
