//! Markdown tables: GitHub's pipe tables become a grid with the head row and column alignment.
#![cfg(feature = "testing")]

use deltaui::prelude::*;
use deltaui::testing::Harness;

const TABLE: &str = "Before\n\n| Name | Qty | Price |\n|:-----|:---:|------:|\n| Apple | 3 | 1.20 € |\n| Watermelon, large | 12 | 0.50 € |\n| Fig | 7 |\n\nAfter";

fn rect(h: &Harness, label: &str) -> kurbo::Rect {
    let id = h
        .find_text(label)
        .unwrap_or_else(|| panic!("{label:?} not shown: {:?}", h.all_texts()));
    h.rect_of(id)
}

#[test]
fn a_pipe_table_is_a_grid() {
    let mut h = Harness::with_size(520, 400, || markdown(TABLE));
    h.pump();
    if let Ok(dir) = std::env::var("SNAPSHOT_DIR") {
        h.render()
            .save(format!("{dir}/markdown_table.png"))
            .unwrap();
    }
    for label in [
        "Before",
        "Name",
        "Qty",
        "Price",
        "Apple",
        "Watermelon, large",
        "1.20 €",
        "Fig",
        "After",
    ] {
        rect(&h, label);
    }
    // Not the pipes as text.
    assert!(
        h.all_texts().iter().all(|t| !t.contains('|')),
        "{:?}",
        h.all_texts()
    );

    // Columns: the cells of a column start (left), center or end (right) together.
    let (name, apple, melon) = (
        rect(&h, "Name"),
        rect(&h, "Apple"),
        rect(&h, "Watermelon, large"),
    );
    assert!((name.x0 - apple.x0).abs() < 0.5 && (apple.x0 - melon.x0).abs() < 0.5);
    let (qty, three, twelve) = (rect(&h, "Qty"), rect(&h, "3"), rect(&h, "12"));
    let mid = |r: kurbo::Rect| (r.x0 + r.x1) / 2.0;
    assert!(
        (mid(qty) - mid(three)).abs() < 1.0 && (mid(three) - mid(twelve)).abs() < 1.0,
        "centered: {qty:?} {three:?} {twelve:?}"
    );
    let (price, cheap) = (rect(&h, "Price"), rect(&h, "1.20 €"));
    assert!(
        (price.x1 - cheap.x1).abs() < 0.5,
        "right aligned: {price:?} {cheap:?}"
    );
    // Rows: one line each, in order, the columns side by side.
    assert!(name.y1 <= apple.y0 && apple.y1 <= melon.y0);
    assert!(melon.x1 < qty.x0 && qty.x1 < price.x0);
    // The table sits between the paragraphs around it.
    assert!(rect(&h, "Before").y1 < name.y0 && rect(&h, "Fig").y1 < rect(&h, "After").y0);
    // …and right after it, not pushed to the bottom of the window.
    assert!(rect(&h, "After").y0 < rect(&h, "Fig").y1 + 40.0);
}

#[test]
fn a_wide_table_scrolls_instead_of_spilling() {
    let wide = "| a | b | c |\n|---|---|---|\n| a long cell with many words in it | another long cell with words | and a third long one |";
    let mut h = Harness::with_size(240, 300, move || markdown(wide));
    h.pump();
    let last = h.find_text("and a third long one").unwrap();
    let before = h.rect_of(last);
    assert!(before.x1 > 240.0, "wider than the window: {before:?}");
    h.mouse_move(h.center_of(h.find_text("a").unwrap()));
    h.scroll_wheel(200.0, 0.0);
    h.pump();
    let after = h.rect_of(last);
    assert!(
        after.x0 < before.x0 - 50.0,
        "scrolled sideways: {before:?} → {after:?}"
    );
}
