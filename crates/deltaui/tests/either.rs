//! Different views without `.into_any()`: `Either` for branches, `Children` for lists (API-01).

use deltaui::TextView;
use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn either_switches_between_two_widget_types() {
    let busy = signal(true);
    let mut h = Harness::with_size(300, 100, move || {
        column((dynamic(
            move || busy.get(),
            |busy| {
                if busy {
                    Either::Left(text("Loading"))
                } else {
                    Either::Right(button("Done"))
                }
            },
        ),))
    });
    h.pump_settled();
    assert!(h.find_text("Loading").is_some());
    busy.set(false);
    h.pump_settled();
    assert!(h.find_text("Loading").is_none());
    assert!(h.find_text("Done").is_some());
}

#[test]
fn children_collect_views_of_different_types() {
    let mut h = Harness::with_size(300, 200, move || {
        let mut parts: Children = ["a", "b"].into_iter().map(text).collect();
        parts.push(button("c"));
        parts.push(None::<TextView>);
        parts.extend([checkbox(signal(false), "e")]);
        assert_eq!(parts.len(), 5);
        column(parts)
    });
    h.pump_settled();
    for label in ["a", "b", "c", "e"] {
        assert!(h.find_text(label).is_some(), "{label}");
    }
}
