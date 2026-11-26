//! Shadows look the same drawn by the GPU renderer as by the CPU renderer (VIS-01): box shadows
//! of several sizes, offsets and corner radii, text shadows and glows. Both blur for real now (the
//! GPU used to stack rounded rectangles and draw text nine times instead), so what is left is
//! rounding: the CPU blends in 8 bits, the GPU in floats, which puts even a plain translucent
//! fill one level off on some pixels. Exact equality would need the same arithmetic in both;
//! the bound here catches any real difference in shape or softness. Skipped without a GPU
//! adapter. `SHADOW_OUT=<dir>` saves both pictures.
#![cfg(feature = "testing")]

use deltaui::prelude::*;
use deltaui::testing::Harness;
use peniko::Color;

fn boxes(text_row: bool) -> impl View {
    let shadowed = |x: f64, y: f64, blur: f64, radius: f64| {
        container(empty()).style(move |s| {
            s.width(70.0)
                .height(50.0)
                .background(Color::from_rgb8(250, 250, 250))
                .radius(radius)
                .shadow(x, y, blur, Color::from_rgba8(0, 0, 0, 160))
        })
    };
    let label = |x: f64, y: f64, blur: f64, color: Color| {
        text("Shadow")
            .font_size(28.0)
            .bold()
            .style(move |s| s.text_shadow(x, y, blur, color))
    };
    column((
        (!text_row).then(|| {
            row((
                shadowed(0.0, 2.0, 4.0, 0.0),
                shadowed(0.0, 6.0, 12.0, 8.0),
                shadowed(4.0, 4.0, 24.0, 25.0),
                shadowed(-6.0, 10.0, 40.0, 4.0),
            ))
            .style(|s| s.gap(48.0))
        }),
        text_row.then(|| {
            row((
                label(2.0, 2.0, 0.0, Color::from_rgba8(0, 0, 0, 200)),
                label(3.0, 3.0, 4.0, Color::from_rgba8(0, 0, 0, 200)),
                label(0.0, 0.0, 8.0, Color::from_rgb8(0, 200, 255)),
            ))
            .style(|s| s.gap(24.0))
        }),
    ))
    .style(|s| {
        s.padding(40.0)
            .gap(56.0)
            .background(Color::from_rgb8(230, 232, 236))
            .color(Color::from_rgb8(30, 30, 30))
    })
}

#[test]
fn shadows_look_the_same_on_the_gpu() {
    compare(false, 4, "shadows");
}

/// Text on the GPU comes from the glyph atlas (rasterized once at a whole pixel, then one quad
/// per glyph), where the CPU draws the outlines: the edges of a glyph differ by a fraction of a
/// pixel. A glow (a text shadow without an offset) is also drawn as rings of copies of the
/// glyphs, each from the atlas. The halos have the same shape and softness, so the bound is
/// looser than for boxes.
#[test]
fn text_shadows_and_glows_look_about_the_same_on_the_gpu() {
    compare(true, 32, "text-shadows");
}

fn compare(text_row: bool, bound: u8, name: &str) {
    let mut h = Harness::with_size(560, 300, move || boxes(text_row));
    let cpu = h.render();
    let Some(gpu) = h.render_gpu() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    if let Ok(dir) = std::env::var("SHADOW_OUT") {
        cpu.save(format!("{dir}/{name}-cpu.png")).unwrap();
        gpu.save(format!("{dir}/{name}-gpu.png")).unwrap();
    }
    let mut hist = [0usize; 4];
    let mut max = 0u8;
    for (p, q) in cpu.pixels().zip(gpu.pixels()) {
        let d =
            p.0.iter()
                .zip(q.0)
                .map(|(a, b)| a.abs_diff(b))
                .max()
                .unwrap();
        max = max.max(d);
        hist[match d {
            0 => 0,
            1 => 1,
            2..=4 => 2,
            _ => 3,
        }] += 1;
    }
    eprintln!(
        "largest difference {max}; pixels the same {}, 1 off {}, 2 to 4 off {}, more {}",
        hist[0], hist[1], hist[2], hist[3]
    );
    assert!(max <= bound, "the largest difference is {max}");
    // Most of the picture is exactly the same; rounding differences sit in the soft parts.
    let total = hist.iter().sum::<usize>() as f64;
    assert!(hist[0] as f64 / total > 0.8, "{hist:?}");
}
