//! Text blended as in linear light.
//!
//! The renderers blend colors as they are stored (sRGB), also the partly covered pixels at the
//! edges of glyphs. That makes light text on a dark background look thinner than the light it
//! stands for, and dark text on a light one heavier. For a glyph run whose background is known,
//! the coverage of the glyphs can be reshaped such that blending the stored colors gives what
//! blending light would give.
//!
//! One coverage serves all three color channels, so it is found by the brightness of the two
//! colors: exact for grays, close for colors. Brightness is rounded to [`LEVELS`] steps, which
//! bounds the number of tables, and of copies of a glyph in the renderers' caches.

use std::sync::OnceLock;

use imaging::BrushRef;
use kurbo::Affine;
use peniko::Color;
use vello_common::strip_generator::CoverageTable;

/// The steps of brightness, from black to white.
const LEVELS: usize = 16;

/// What tells the marker apart from a brush transform: the matrix maps everything to one
/// point, which no brush is drawn with, and carries this value.
const MARK: f64 = -7.0e300;

/// Blends the glyphs of a run as in linear light, as kitty does: give the result as the
/// `brush_transform` of a glyph run with a solid brush, with the color that is behind the text.
///
/// Light text on a dark background looks fuller than by default, dark text on a light one
/// thinner. Color glyphs (emoji), strokes and runs with a gradient or image brush are drawn as
/// without it, as the transform is not used then. The renderers blend in linear light only the
/// glyphs of such runs: everything else, transparency included, is as before.
///
/// ```no_run
/// # use deltaui::low_level::imaging::{PaintSink, Painter};
/// # use deltaui::peniko::{Brush, FontData};
/// # use deltaui::Color;
/// # fn draw<S: PaintSink + ?Sized>(painter: &mut Painter<'_, S>, font: &FontData, brush: &Brush, background: Color) {
/// painter
///     .glyphs(font, brush)
///     .brush_transform(Some(deltaui::low_level::linear_text_over(background)));
/// # }
/// ```
pub fn linear_text_over(background: Color) -> Affine {
    let rgb = background.to_rgba8();
    let packed = u32::from_be_bytes([0, rgb.r, rgb.g, rgb.b]);
    Affine::new([0.0, 0.0, 0.0, 0.0, f64::from(packed), MARK])
}

/// The background [`linear_text_over`] put into a brush transform, if it is one of its.
pub(crate) fn background_of(brush_transform: Option<Affine>) -> Option<Color> {
    let [a, b, c, d, packed, mark] = brush_transform?.as_coeffs();
    if mark != MARK || [a, b, c, d] != [0.0; 4] {
        return None;
    }
    let [_, r, g, b] = (packed as u32).to_be_bytes();
    Some(Color::from_rgb8(r, g, b))
}

/// The coverage table for glyphs of this brush on this background. `None`: as they are.
pub(crate) fn table(brush: BrushRef<'_>, background: Color) -> Option<&'static CoverageTable> {
    let BrushRef::Solid(text) = brush else {
        return None;
    };
    table_of(level(text), level(background))
}

fn table_of(text: usize, background: usize) -> Option<&'static CoverageTable> {
    // Between equal brightnesses there is nothing to blend differently.
    if text == background {
        return None;
    }
    static TABLES: [[OnceLock<CoverageTable>; LEVELS]; LEVELS] =
        [const { [const { OnceLock::new() }; LEVELS] }; LEVELS];
    Some(TABLES[text][background].get_or_init(|| reshaped(value(text), value(background))))
}

/// For text and a background of these stored gray values (0 to 1): which coverage, blending
/// the stored values, gives what the true coverage gives blending light.
fn reshaped(text: f64, background: f64) -> CoverageTable {
    let (light_text, light_behind) = (to_light(text), to_light(background));
    std::array::from_fn(|n| {
        let covered = n as f64 / 255.0;
        let mixed = to_stored(light_behind + (light_text - light_behind) * covered);
        let wanted = (mixed - background) / (text - background);
        (wanted.clamp(0.0, 1.0) * 255.0).round() as u8
    })
}

fn level(color: Color) -> usize {
    let [r, g, b, _] = color.components.map(f64::from);
    let light = 0.2126 * to_light(r) + 0.7152 * to_light(g) + 0.0722 * to_light(b);
    (to_stored(light).clamp(0.0, 1.0) * (LEVELS - 1) as f64).round() as usize
}

fn value(level: usize) -> f64 {
    level as f64 / (LEVELS - 1) as f64
}

/// The sRGB transfer function and its inverse.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_keeps_the_ends_and_only_grows() {
        for text in 0..LEVELS {
            for behind in 0..LEVELS {
                let Some(table) = table_of(text, behind) else {
                    assert_eq!(text, behind);
                    continue;
                };
                // Areas covered fully or not at all are not looked up.
                assert_eq!((table[0], table[255]), (0, 255), "{text} on {behind}");
                assert!(table.is_sorted(), "{text} on {behind}");
            }
        }
    }

    #[test]
    fn blending_with_a_table_gives_what_blending_light_gives() {
        for (text, behind) in [(1.0, 0.0), (0.0, 1.0), (14.0 / 15.0, 1.0 / 15.0)] {
            let table = reshaped(text, behind);
            for n in [1, 32, 64, 128, 192, 254] {
                let covered = n as f64 / 255.0;
                let light = to_light(behind) + (to_light(text) - to_light(behind)) * covered;
                let blended = behind + (text - behind) * f64::from(table[n]) / 255.0;
                let off = (blended - to_stored(light)).abs() * 255.0;
                assert!(off < 1.0, "{text} on {behind} at {n}: off by {off}");
            }
        }
        // Light text gains weight, dark text loses it.
        assert!(reshaped(1.0, 0.0)[128] > 180);
        assert!(reshaped(0.0, 1.0)[128] < 80);
    }

    #[test]
    fn only_the_marker_is_read_as_one() {
        let color = Color::from_rgb8(22, 23, 24);
        assert_eq!(background_of(Some(linear_text_over(color))), Some(color));
        assert_eq!(background_of(None), None);
        assert_eq!(background_of(Some(Affine::IDENTITY)), None);
        assert_eq!(background_of(Some(Affine::scale(0.0))), None);
    }
}
