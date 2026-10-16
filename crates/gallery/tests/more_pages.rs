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
