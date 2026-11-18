//! The calendar's title switches to months and years, so a far date is a few clicks away,
//! and `min`/`max` hold at every level.

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn cal(min: Option<Date>, max: Option<Date>) -> (Harness, Signal<Option<Date>>) {
    let mut v = None;
    let h = Harness::with_size(400, 420, || {
        let day = signal(Date::new(2026, 11, 18));
        v = Some(day);
        let mut c = calendar(day);
        if let Some(m) = min {
            c = c.min(m);
        }
        if let Some(m) = max {
            c = c.max(m);
        }
        column((c,)).style(|s| s.padding(16.0))
    });
    (h, v.unwrap())
}

#[test]
fn the_title_leads_to_months_and_years() {
    let (mut h, day) = cal(None, None);
    assert!(h.find_text("November 2026").is_some());
    assert!(h.find_text("Mo").is_some(), "weekdays above the days");

    // Months of the year.
    h.click_text("November 2026");
    assert!(h.find_text("2026").is_some());
    assert!(h.find_text("January").is_some() && h.find_text("December").is_some());
    assert!(h.find_text("Mo").is_none(), "no weekdays above the months");
    // The arrows move by a year here.
    h.click(h.find_label("Next year").unwrap());
    assert!(h.find_text("2027").is_some());
    h.click(h.find_label("Previous year").unwrap());

    // Years of the decade, the neighbours of each side too.
    h.click_text("2026");
    assert!(h.find_text("2020–2029").is_some());
    assert!(h.find_text("2019").is_some() && h.find_text("2030").is_some());
    h.click(h.find_label("Earlier years").unwrap());
    assert!(h.find_text("2010–2019").is_some());
    h.click(h.find_label("Later years").unwrap());
    h.click(h.find_label("Later years").unwrap());
    assert!(h.find_text("2030–2039").is_some());

    // A year, then a month: the days of that month, the value untouched until a day is chosen.
    h.click_text("2034");
    assert!(h.find_text("2034").is_some() && h.find_text("March").is_some());
    h.click_text("March");
    assert!(h.find_text("March 2034").is_some());
    assert_eq!(day.get_untracked(), Date::new(2026, 11, 18));
    h.click_text("9");
    assert_eq!(day.get_untracked(), Date::new(2034, 3, 9));
}

#[test]
fn min_and_max_hold_for_months_years_and_the_arrows() {
    let min = Date::new(2026, 11, 10);
    let max = Date::new(2027, 2, 15);
    let (mut h, _) = cal(min, max);
    let disabled = |h: &Harness, label: &str| h.is_disabled(h.find_label(label).unwrap());

    // November 2026 is the first month with a day in range.
    assert!(disabled(&h, "Previous month"));
    assert!(!disabled(&h, "Next month"));
    assert!(h.is_disabled(h.find_text("9").unwrap()), "before min");

    h.click_text("November 2026");
    let month = |h: &Harness, name: &str| h.is_disabled(h.find_text(name).unwrap());
    assert!(month(&h, "October"), "all of October is before min");
    assert!(!month(&h, "November") && !month(&h, "December"));
    assert!(disabled(&h, "Previous year"));
    h.click(h.find_label("Next year").unwrap());
    assert!(
        !month(&h, "February") && month(&h, "March"),
        "max is in February 2027"
    );
    assert!(disabled(&h, "Next year"));

    h.click_text("2027");
    let year = |h: &Harness, y: &str| h.is_disabled(h.find_text(y).unwrap());
    assert!(year(&h, "2025") && !year(&h, "2026") && !year(&h, "2027") && year(&h, "2028"));
    assert!(disabled(&h, "Earlier years") && disabled(&h, "Later years"));
}
