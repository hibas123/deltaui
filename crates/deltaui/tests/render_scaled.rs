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

/// The host paints a window straight at its scale (`frame_into`): the same pixels as scaling the
/// window's scene afterwards, with clips, opacity, transforms, scroll areas and shadows in it.
#[test]
fn painting_at_the_scale_is_scaling_the_picture() {
    use deltaui::imaging::record::Scene;
    let mut h = Harness::with_size(240, 200, || {
        column((
            card(text("A card with a shadow")),
            row((button("ok"), checkbox(signal(true), "on"))).style(|s| s.opacity(0.6)),
            container(text("moved")).style(|s| s.translate(10.0, 4.0).rotate(0.1)),
            scroll(column(
                (0..30)
                    .map(|i| text(format!("line {i}")))
                    .collect::<Vec<_>>(),
            ))
            .style(|s| s.height(60.0)),
        ))
    });
    h.pump();
    let win = h.window();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let logical = deltaui::low_level::with_tree(|t| t.frame(win));
        let mut after = Scene::new();
        after.append_transformed(&logical, deltaui::kurbo::Affine::scale(scale));
        let mut direct = Scene::new();
        deltaui::low_level::with_tree(|t| t.frame_into(win, scale, &mut direct));
        let size = ((240.0 * scale) as u32, (200.0 * scale) as u32);
        let draw = |scene: &mut Scene| deltaui::testing::rasterize(scene, size.0, size.1);
        assert!(draw(&mut after) == draw(&mut direct), "at scale {scale}");
    }
}
