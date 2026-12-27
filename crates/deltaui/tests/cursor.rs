use deltaui::low_level::with_tree;
use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn a_cursor_set_under_the_pointer_shows_right_away() {
    let mut h = Harness::with_size(200, 100, || {
        button("area").style(|s| s.width(100.0).height(50.0))
    });
    let _ = h.render();
    let area = h.find_cursor(Cursor::Pointer)[0];
    h.hover(area);
    assert_eq!(h.cursor(), Cursor::Pointer);
    with_tree(|t| t.set_cursor(area, Cursor::Text));
    assert_eq!(h.cursor(), Cursor::Text);
    // Elsewhere it is not this node's to say.
    h.mouse_move((190.0, 95.0));
    with_tree(|t| t.set_cursor(area, Cursor::Pointer));
    assert_eq!(h.cursor(), Cursor::Default);
}
