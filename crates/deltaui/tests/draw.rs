//! D-2 / FORK-07: the canvas painter (`deltaui::draw`), checked by the pixels it draws.

use deltaui::kurbo::{Affine, Circle, Line, Rect, RoundedRect, Stroke};
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn px(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 4] {
    img.get_pixel(x, y).0
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3)
}

const RED: Color = Color::from_rgb8(255, 0, 0);
const BLUE: Color = Color::from_rgb8(0, 0, 255);
const WHITE: Color = Color::WHITE;

fn draw_in(f: impl Fn(&mut deltaui::draw::Painter<'_>) + 'static) -> image::RgbaImage {
    let mut h = Harness::with_size(200, 200, move || {
        canvas(move |p, size| {
            p.fill_rect(Rect::from_origin_size((0.0, 0.0), size), WHITE);
            f(p);
        })
        .style(|s| s.size(200.0, 200.0))
    });
    h.pump_settled();
    h.render()
}

#[test]
fn fills_strokes_and_shapes() {
    let img = draw_in(|p| {
        p.fill(Circle::new((50.0, 50.0), 20.0), RED).draw();
        p.fill(RoundedRect::new(100.0, 30.0, 160.0, 70.0, 8.0), BLUE)
            .draw();
        p.stroke(
            Line::new((0.0, 150.0), (200.0, 150.0)),
            &Stroke::new(4.0),
            RED,
        )
        .draw();
    });
    assert!(near(px(&img, 50, 50), [255, 0, 0, 255]));
    assert!(near(px(&img, 130, 50), [0, 0, 255, 255]));
    assert!(near(px(&img, 100, 150), [255, 0, 0, 255]));
    assert!(near(px(&img, 100, 100), [255, 255, 255, 255]));
}

#[test]
fn transform_clip_and_opacity_nest() {
    let img = draw_in(|p| {
        p.with_transform(Affine::translate((100.0, 100.0)), |p| {
            // At 100..120 after the move.
            p.fill_rect(Rect::new(0.0, 0.0, 20.0, 20.0), RED);
            // The fill's own transform comes after the painter's.
            p.fill(Rect::new(0.0, 0.0, 10.0, 10.0), BLUE)
                .transform(Affine::translate((50.0, 0.0)))
                .draw();
        });
        p.with_clip(Rect::new(0.0, 0.0, 30.0, 200.0), |p| {
            p.fill_rect(Rect::new(0.0, 0.0, 60.0, 20.0), BLUE);
        });
        p.with_opacity(0.5, |p| {
            p.fill_rect(Rect::new(0.0, 180.0, 40.0, 200.0), RED);
            // Overlapping inside the group: still half red, not three quarters.
            p.fill_rect(Rect::new(20.0, 180.0, 40.0, 200.0), RED);
        });
    });
    assert!(
        near(px(&img, 110, 110), [255, 0, 0, 255]),
        "{:?}",
        px(&img, 110, 110)
    );
    assert!(
        near(px(&img, 155, 105), [0, 0, 255, 255]),
        "{:?}",
        px(&img, 155, 105)
    );
    assert!(near(px(&img, 10, 10), [0, 0, 255, 255]));
    assert!(
        near(px(&img, 45, 10), [255, 255, 255, 255]),
        "the clip let a fill through"
    );
    assert!(
        near(px(&img, 10, 190), px(&img, 30, 190)),
        "the group's overlap added up"
    );
    let half = px(&img, 30, 190);
    assert!((120..=135).contains(&half[1]), "{half:?}");
}

#[test]
fn text_and_shadow_draw_and_measure() {
    let img = draw_in(|p| {
        let size = p.text("Hello", (10.0, 10.0), 20.0, RED);
        assert!(size.width > 30.0 && size.height > 15.0, "{size:?}");
        p.shadow(Rect::new(100.0, 100.0, 160.0, 160.0), 6.0, 12.0, BLUE);
    });
    let measured = deltaui::draw::text_size("Hello", 20.0);
    // Some red ink inside the text's box.
    let inked = (10..10 + measured.width as u32)
        .flat_map(|x| (10..10 + measured.height as u32).map(move |y| (x, y)))
        .any(|(x, y)| {
            let [r, g, b, _] = px(&img, x, y);
            r > 200 && g < 80 && b < 80
        });
    assert!(inked, "no text drawn");
    // The shadow is solid in the middle and fades outside the rectangle.
    assert!(near(px(&img, 130, 130), [0, 0, 255, 255]));
    let edge = px(&img, 165, 130);
    assert!(edge[2] > edge[0] && edge[0] > 0, "{edge:?}");
}
