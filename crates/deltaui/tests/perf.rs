//! Coarse performance guards for list rendering (run with --release for real numbers).

use std::time::Instant;

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn for_each_with_thousands_of_items() {
    let n = 3000;
    let mut items_signal = None;
    let start = Instant::now();
    let mut h = Harness::with_size(400, 300, || {
        let items = signal((0..n).collect::<Vec<usize>>());
        items_signal = Some(items);
        scroll(for_each(
            move || items.get(),
            |i| *i,
            |i| text(format!("item {i}")),
        ))
    });
    let build = start.elapsed();
    let items = items_signal.unwrap();

    let start = Instant::now();
    items.update(|l| l.reverse());
    h.pump();
    let reverse = start.elapsed();

    let start = Instant::now();
    items.update(|l| l.retain(|i| i % 2 == 0));
    h.pump();
    let remove_half = start.elapsed();

    println!("build {build:?}, reverse {reverse:?}, remove half {remove_half:?}");
    assert_eq!(h.all_texts().len(), n / 2);
}

/// PERF-07: moving the pointer from one button to another rebuilds only what looks different
/// (the two buttons and their labels), not the rows and cards around them.
#[test]
fn hover_rebuilds_only_what_depends_on_it() {
    let mut h = Harness::with_size(800, 600, || {
        column(
            (0..4)
                .map(|i| card(row((text(format!("row {i}")), button("ok")))))
                .collect::<Vec<_>>(),
        )
    });
    let frame = |h: &mut Harness| {
        h.pump();
        let win = h.window();
        deltaui::low_level::with_tree(|t| t.frame(win));
    };
    frame(&mut h);
    let buttons = h.find_role(accesskit::Role::Button);
    h.hover(buttons[0]);
    frame(&mut h);
    let before = deltaui::low_level::with_tree(|t| t.stats.scene_builds);
    h.hover(buttons[1]);
    frame(&mut h);
    let builds = deltaui::low_level::with_tree(|t| t.stats.scene_builds) - before;
    assert!(builds <= 4, "{builds} scene builds for one hover change");
}
