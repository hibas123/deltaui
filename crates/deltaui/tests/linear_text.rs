//! Text blended as in linear light, on the CPU and the GPU renderer.

use deltaui::Color;
use deltaui::kurbo::{Affine, Rect};
use deltaui::low_level::imaging::Painter;
use deltaui::low_level::imaging::record::{Glyph, Scene};
use deltaui::low_level::{TextStyle, linear_text_over, shape};
use deltaui::parley::PositionedLayoutItem;
use deltaui::peniko::Brush;
use deltaui::testing::{rasterize, rasterize_gpu};
use image::RgbaImage;

const WIDTH: u32 = 320;
const ROW: u32 = 40;

/// The same line of text in rows of the given colors, each as it is (left) and blended as in
/// linear light (right).
fn scene(rows: &[(Color, Color)], size: f32) -> Scene {
    let style = TextStyle {
        size,
        mono: true,
        ..TextStyle::default()
    };
    // Apart: where two glyphs cover the same pixel, each is reshaped on its own, and the
    // two together come out a little heavier.
    let mut layout = shape("W @ 8 / x", &style, 1.0);
    layout.break_all_lines(None);
    let mut scene = Scene::new();
    let mut painter = Painter::new(&mut scene);
    for (row, (text, behind)) in rows.iter().enumerate() {
        let top = f64::from(ROW) * row as f64;
        painter.fill_rect(
            Rect::new(0.0, top, f64::from(WIDTH), top + f64::from(ROW)),
            *behind,
        );
        for blended in [false, true] {
            let left = if blended { f64::from(WIDTH / 2) } else { 0.0 };
            for line in layout.lines() {
                for item in line.items() {
                    let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                        continue;
                    };
                    let run = glyph_run.run();
                    let mut x = glyph_run.offset();
                    let y = glyph_run.baseline();
                    let glyphs: Vec<Glyph> = glyph_run
                        .glyphs()
                        .map(|g| {
                            let placed = Glyph {
                                id: g.id,
                                x: x + g.x,
                                y: y + g.y,
                            };
                            x += g.advance;
                            placed
                        })
                        .collect();
                    painter
                        .glyphs(run.font(), &Brush::Solid(*text))
                        .pixel_snap(imaging::GlyphPixelSnap::Hinted)
                        .transform(Affine::translate((left + 4.0, top + 6.0)))
                        .brush_transform(blended.then(|| linear_text_over(*behind)))
                        .font_size(run.font_size())
                        .normalized_coords(
                            &run.normalized_coords()
                                .iter()
                                .map(|c| c.to_bits())
                                .collect::<Vec<_>>(),
                        )
                        .fill_glyphs(glyphs);
                }
            }
        }
    }
    scene
}

fn to_light(stored: f64) -> f64 {
    if stored <= 0.040_45 {
        stored / 12.92
    } else {
        ((stored + 0.055) / 1.055).powf(2.4)
    }
}

fn to_stored(light: f64) -> f64 {
    if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * light.powf(1.0 / 2.4) - 0.055
    }
}

/// Checks a row of gray text: every pixel on the right is what the coverage that shows on the
/// left gives when light is blended. Returns how many pixels are partly covered.
fn check(image: &RgbaImage, row: u32, text: u8, behind: u8, tolerance: f64) -> usize {
    let (text, behind) = (f64::from(text) / 255.0, f64::from(behind) / 255.0);
    let mut partly = 0;
    for y in row * ROW..(row + 1) * ROW {
        for x in 0..WIDTH / 2 {
            let plain = f64::from(image.get_pixel(x, y)[0]) / 255.0;
            let covered = ((plain - behind) / (text - behind)).clamp(0.0, 1.0);
            let light = to_light(behind) + (to_light(text) - to_light(behind)) * covered;
            let wanted = to_stored(light) * 255.0;
            let got = f64::from(image.get_pixel(x + WIDTH / 2, y)[0]);
            assert!(
                (got - wanted).abs() <= tolerance,
                "at {x},{y}: coverage {covered:.2}, wanted {wanted:.0}, got {got}"
            );
            if covered > 0.1 && covered < 0.9 {
                partly += 1;
            }
        }
    }
    partly
}

/// White on black and black on white are steps of brightness of their own, so exact; the
/// second pair of grays is rounded to them.
const ROWS: [(u8, u8); 3] = [(255, 0), (0, 255), (242, 22)];

fn colors() -> Vec<(Color, Color)> {
    ROWS.iter()
        .map(|&(t, b)| (Color::from_rgb8(t, t, t), Color::from_rgb8(b, b, b)))
        .collect()
}

fn check_all(image: &RgbaImage, renderer: &str) {
    if let Ok(dir) = std::env::var("SNAPSHOT_DIR") {
        image
            .save(format!("{dir}/linear_text_{renderer}.png"))
            .unwrap();
    }
    for (row, &(text, behind)) in ROWS.iter().enumerate() {
        // Rounding twice, and for the last pair the nearest step of brightness.
        let tolerance = if row < 2 { 3.0 } else { 6.0 };
        let partly = check(image, row as u32, text, behind, tolerance);
        assert!(partly > 100, "{renderer}, row {row}: {partly} edge pixels");
    }
}

#[test]
fn the_cpu_renderer_blends_text_as_light() {
    for size in [11.0, 14.0, 22.0] {
        let image = rasterize(&mut scene(&colors(), size), WIDTH, ROW * 3);
        check_all(&image, "cpu");
    }
}

#[test]
fn the_gpu_renderer_blends_text_as_light() {
    // One renderer and its glyph atlas for all: blended and plain copies of a glyph, and
    // copies for other colors, must not be taken for each other.
    for size in [11.0, 14.0, 22.0, 14.0] {
        let Some(image) = rasterize_gpu(&scene(&colors(), size), WIDTH, ROW * 3) else {
            eprintln!("no GPU adapter: skipped");
            return;
        };
        check_all(&image, "gpu");
    }
}

#[test]
fn text_of_the_backgrounds_brightness_is_left_as_it_is() {
    let gray = Color::from_rgb8(90, 90, 90);
    let image = rasterize(&mut scene(&[(gray, gray)], 14.0), WIDTH, ROW);
    for (x, y, pixel) in image.enumerate_pixels() {
        assert_eq!(pixel[0], 90, "at {x},{y}");
    }
}
