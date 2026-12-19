//! A `virtual_list` in a tab that is selected later, or in a parent that does not constrain
//! it, builds only a bounded number of rows.

use std::cell::Cell;

use deltaui::prelude::*;
use deltaui::testing::Harness;

thread_local! {
    /// Per test: the tests run in parallel on their own threads.
    static BUILT: Cell<usize> = const { Cell::new(0) };
}

fn list() -> impl View {
    virtual_list(
        || 5_000,
        |i| {
            BUILT.with(|b| b.set(b.get() + 1));
            text(format!("row {i}"))
        },
    )
    .style(|s| s.fill_width().fill_height())
}

#[test]
fn list_in_later_tab_is_bounded() {
    BUILT.with(|b| b.set(0));
    let mut h = Harness::with_size(800, 600, || {
        let tab = signal(0);
        tabs(tab)
            .tab(0, "Other", || text("other"))
            .tab(1, "List", list)
            .style(|s| s.fill_width().fill_height())
    });
    for _ in 0..10 {
        h.pump();
    }
    h.click_text("List");
    for _ in 0..10 {
        h.pump();
    }
    let built = BUILT.with(Cell::get);
    assert!(built < 200, "built {built} of 5000 rows");
}

/// A list that a parent lays out as tall as all its rows stays bounded and fast.
#[test]
fn a_list_laid_out_too_tall_builds_a_bounded_number_of_rows() {
    BUILT.with(|b| b.set(0));
    let mut h = Harness::with_size(800, 600, || {
        scroll(
            virtual_list(
                || 1_000_000,
                |i| {
                    BUILT.with(|b| b.set(b.get() + 1));
                    text(format!("row {i}"))
                },
            )
            .style(|s| s.fill_width()),
        )
    });
    for _ in 0..10 {
        h.pump();
    }
    let built = BUILT.with(Cell::get);
    assert!(built <= 4_000, "built {built} of 1000000 rows");
}
