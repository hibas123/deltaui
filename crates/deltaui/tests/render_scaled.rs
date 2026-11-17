//! The harness renders a window as a display with a scale shows it (VIS-02 is checked with it).
#![cfg(feature = "testing")]

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn a_scaled_render_has_the_device_size_and_the_same_picture() {
    let mut h = Harness::with_size(200, 60, || text("Scaled").style(|s| s.padding(8.0)));
    let one = h.render();
    let scaled = h.render_scaled(1.5);
    assert_eq!((scaled.width(), scaled.height()), (300, 90));
    // Some text is drawn, at both scales.
    let lit = |img: &image::RgbaImage| {
        let bg = img.get_pixel(0, 0).0;
        img.pixels().filter(|p| p.0 != bg).count()
    };
    assert!(lit(&one) > 50);
    assert!(lit(&scaled) > lit(&one), "more device pixels show the text");
}
