//! The harness renders a window as a display with a scale shows it (VIS-02 is checked with it).
#![cfg(feature = "testing")]

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn pixel_aligned_rect_clips_match_paths() {
    use deltaui::imaging::{Painter, record::Scene};
    use deltaui::kurbo::{Affine, Rect, Shape};
    use deltaui::testing::rasterize;

    let outer = Rect::new(1.0, 2.0, 12.0, 24.0);
    let inner = Rect::new(3.0, 1.0, 21.0, 16.0);
    let transform = Affine::translate((6.0, 4.0)) * Affine::scale(2.0);
    let draw = |mut painter: Painter<'_, Scene>| {
        painter.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0), Color::WHITE);
        painter.pop_clip();
        painter.pop_clip();
        // A draw after both pops must no longer be clipped.
        painter.fill_rect(Rect::new(0.0, 0.0, 2.0, 2.0), Color::WHITE);
    };
    let mut rects = Scene::new();
    let mut painter = Painter::new(&mut rects);
    painter.push_fill_clip_transformed(outer, transform);
    painter.push_fill_clip(inner);
    draw(painter);
    let mut paths = Scene::new();
    let mut painter = Painter::new(&mut paths);
    let outer_path = outer.to_path(0.1);
    let inner_path = inner.to_path(0.1);
    painter.push_fill_clip_transformed(&outer_path, transform);
    painter.push_fill_clip(&inner_path);
    draw(painter);
    assert_eq!(rasterize(&mut rects, 40, 40), rasterize(&mut paths, 40, 40));
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(actual) = deltaui::testing::rasterize_gpu(&rects, 40, 40) {
        assert_eq!(
            actual,
            deltaui::testing::rasterize_gpu(&paths, 40, 40).unwrap()
        );
    }
}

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

/// For standard widgets in this scene, painting at the device scale matches scaling the recorded
/// scene afterwards, including clips, opacity, transforms, scroll areas and shadows.
/// Custom drawings can snap to device pixels and are checked separately below.
#[test]
fn painting_at_the_scale_is_scaling_the_picture() {
    use deltaui::imaging::record::Scene;
    let mut h = Harness::with_size(240, 200, || {
        column((
            card(text("A card with a shadow"))
                .style(|s| s.shadow(0.0, 3.0, 6.0, Color::from_rgba8(0, 0, 0, 96))),
            row((button("ok"), button("cancel"))).style(|s| s.opacity(0.6)),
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

/// A custom drawing that puts its edges on device pixels (`PaintState::scale`) finds them there,
/// also where layout puts it on an odd logical pixel, half a device pixel off at a scale of 1.5.
/// Rows of one color that meet there are one color: no darker line between them (a terminal's
/// lines of background).
#[test]
fn custom_drawings_start_on_a_device_pixel() {
    use deltaui::Element;
    use deltaui::kurbo::Rect;
    use deltaui::low_level::{Custom, with_tree};
    use std::rc::Rc;

    let blue = Color::from_rgb8(40, 80, 200);
    let rows = move || {
        let node = with_tree(|t| {
            t.new_custom(Custom {
                measure: None,
                draw: Some(Rc::new(move |painter, size, paint| {
                    // Rows of 7 device pixels, each a rectangle of its own.
                    let height = 7.0 / paint.scale;
                    let mut y = 0.0;
                    while y + height <= size.height {
                        painter.fill_rect(Rect::new(0.0, y, size.width, y + height), blue);
                        y += height;
                    }
                })),
                inherit: false,
            })
        });
        Element::new(node)
            .style(|s| s.width(40.0).height(60.0))
            .build()
    };
    let mut h = Harness::with_size(60, 100, move || {
        column((empty().style(|s| s.height(21.0)), rows()))
            .style(|s| s.gap(0.0).background(Color::from_rgb8(0, 0, 0)))
    });
    for scale in [1.0, 1.25, 1.5, 1.75] {
        // As a host does when the window moves to such a display. Only the scale changes, and
        // the drawing is made again for it.
        let window = h.window();
        with_tree(|t| t.resize(window, (60.0, 100.0), scale));
        let image = h.render_scaled(scale);
        let x = (20.0 * scale) as u32;
        let (top, bottom) = ((22.0 * scale) as u32, (70.0 * scale) as u32);
        for y in top..bottom {
            assert_eq!(
                image.get_pixel(x, y).0,
                [40, 80, 200, 255],
                "{scale}: {x},{y}"
            );
        }
    }
}
