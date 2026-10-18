//! The gallery on a phone-sized window.

use deltaui::testing::Harness;

#[test]
fn page_fits_a_narrow_window() {
    let mut h = Harness::with_size(360, 800, gallery::app);
    if let Ok(dir) = std::env::var("NARROW_OUT") {
        h.render().save(format!("{dir}/narrow.png")).unwrap();
    }
    // The menu button replaces the sidebar, and the page stays inside the window.
    assert!(h.find_text("deltaui").is_none(), "sidebar is in the drawer");
    let reset = h.find_text("Reset").expect("counter buttons");
    let widget = h.widget(reset);
    let ctx = widget.ctx();
    let rect = ctx.window_transform().transform_rect_bbox(ctx.border_box());
    assert!(rect.x1 <= 360.0, "buttons fit: {rect:?}");
}
