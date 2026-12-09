//! The widgets of the "More widgets" and "Table & tree" pages, end to end.

use std::time::Duration;

use deltaui::Modifiers;
use deltaui::testing::Harness;

#[test]
fn table_and_tree_select_several_rows() {
    let mut h = Harness::with_size(980, 900, gallery::app);
    h.click_text("Table & tree");
    assert!(h.find_text("0 files and 0 tree items selected").is_some());

    let first = h.find_text("file 0000.md").expect("first row");
    let third = h.find_text("file 0002.zip").expect("third row");
    h.click(first);
    h.click_with(third, Modifiers::CONTROL);
    assert!(
        h.find_text("2 files and 0 tree items selected").is_some(),
        "ctrl+click adds a row"
    );

    let home = h.find_text("Home").expect("tree root");
    let projects = h.find_text("Projects").expect("tree root");
    h.click(home);
    h.click_with(projects, Modifiers::CONTROL);
    assert!(h.find_text("2 files and 2 tree items selected").is_some());
}

#[test]
fn more_widgets_tabs_loading_and_alerts() {
    let mut h = Harness::with_size(980, 3200, gallery::app);
    h.click_text("More widgets");

    // Dynamic tabs and the status bar below them.
    assert!(h.find_text("3 tabs open").is_some());
    assert!(h.find_text("README.md").is_some());

    // "Load more" shows five more items after a pause.
    assert!(h.find_text("Item 5").is_some() && h.find_text("Item 6").is_none());
    h.click_text("Load more");
    h.pump_until(Duration::from_secs(3), |h| h.find_text("Item 10").is_some());

    // An alert is shown until it's closed.
    h.click_text("Show an alert");
    assert!(h.find_text("Backup finished").is_some());
    h.click_text("OK");
    assert!(h.find_text("Backup finished").is_none());
}

#[test]
fn dragging_the_list_scrollbar_lands_where_the_pointer_was_released() {
    let mut h = Harness::with_size(980, 680, gallery::app);
    h.click_text("Big lists");
    let id = h
        .scrollers()
        .into_iter()
        .find(|id| h.scroll_max(*id).1 > 100_000.0)
        .expect("the long list");
    let rect = {
        let w = h.widget(id);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    let first_row = |h: &Harness| {
        h.texts(id)
            .into_iter()
            .find_map(|t| {
                t.strip_prefix("Row number ")
                    .and_then(|n| n.parse::<u64>().ok())
            })
            .expect("rows are shown")
    };
    assert_eq!(first_row(&h), 0);

    let x = rect.x1 - 3.0;
    h.mouse_move((x, rect.y0 + 8.0));
    h.mouse_down();
    // Moves are applied once per frame; releasing right after a move still applies it.
    for step in 1..=6 {
        h.mouse_move((x, rect.y0 + 8.0 + step as f64 * 20.0));
    }
    h.mouse_up();
    let released = first_row(&h);
    assert!(released > 5_000, "the list followed the drag: {released}");

    // More frames change nothing.
    h.animate(16);
    h.animate(16);
    assert_eq!(first_row(&h), released);
}

#[test]
fn inventory_scrolls_and_keeps_offscreen_cards_unmounted() {
    let mut h = Harness::with_size(980, 680, gallery::app);
    h.click_text("Inventory");
    let list = h
        .scrollers()
        .into_iter()
        .max_by(|a, b| h.scroll_max(*a).1.total_cmp(&h.scroll_max(*b).1))
        .expect("inventory viewport");
    let bounds = h.rect_of(list);
    assert!(h.find_text("Cordless drill #1").is_some());
    assert!(h.find_text("Folding ladder #248").is_none());
    let short_extent = h.scroll_max(list).1;

    h.mouse_move(bounds.center());
    h.scroll_wheel(0.0, 1600.0);
    assert!(h.scroll_offset(list).1 > 0.0);
    assert!(h.find_text("Cordless drill #1").is_none());

    h.click_text("2 500");
    assert!(h.scroll_max(list).1 > short_extent * 5.0);
    h.click_text("250");
    assert!(h.scroll_max(list).1 < short_extent * 2.0);
}
