//! Coarse performance guards for list rendering (run with --release for real numbers).

use std::time::Instant;

use next_core::prelude::*;
use next_core::testing::Harness;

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
    assert_eq!(
        h.find_all::<next_core::masonry::widgets::Label>().len(),
        n / 2
    );
}
