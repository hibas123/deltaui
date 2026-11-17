//! CON-01: views that adapt to the room they have, and the theme's breakpoints.

use std::cell::Cell;
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{Breakpoints, responsive, size_class};

fn labelled() -> impl View {
    responsive(|class| {
        text(match class {
            SizeClass::Compact => "compact",
            SizeClass::Regular => "regular",
            SizeClass::Wide => "wide",
        })
    })
}

#[test]
fn responsive_follows_its_own_width() {
    set_theme(Theme::dark());
    let mut h = Harness::with_size(300, 200, labelled);
    assert!(h.find_text("compact").is_some());
    h.resize(1000, 200);
    assert!(h.find_text("regular").is_some());
    h.resize(1300, 200);
    assert!(h.find_text("wide").is_some());
}

#[test]
fn responsive_in_a_narrow_pane_of_a_wide_window() {
    set_theme(Theme::dark());
    let mut h = Harness::with_size(1300, 200, || {
        row((column(labelled()).style(|s| s.width(300.0)), text("rest")))
    });
    // Built for the window first, corrected by the first layout, before anything is drawn.
    h.pump();
    assert!(h.find_text("compact").is_some());
    assert!(h.find_text("wide").is_none());
}

#[test]
fn breakpoints_come_from_the_theme() {
    set_theme(Theme {
        breakpoints: Breakpoints {
            compact: 200.0,
            wide: 250.0,
        },
        ..Theme::dark()
    });
    let class = Rc::new(Cell::new(None));
    let c = class.clone();
    let h = Harness::with_size(300, 200, move || {
        c.set(Some((is_compact(), size_class())));
        labelled()
    });
    assert_eq!(class.get(), Some((false, SizeClass::Wide)));
    assert!(h.find_text("wide").is_some());
    set_theme(Theme::dark());
}

#[test]
fn on_width_reports_the_laid_out_width() {
    let seen = Rc::new(Cell::new(0.0));
    let s = seen.clone();
    let mut h = Harness::with_size(400, 200, move || {
        column(
            container(empty())
                .style(|s| s.width_ratio(0.5).height(10.0))
                .on_width(move |w| s.set(w)),
        )
        .style(|s| s.padding(0.0))
    });
    h.pump();
    assert_eq!(seen.get(), 200.0);
    h.resize(600, 200);
    assert_eq!(seen.get(), 300.0);
}
