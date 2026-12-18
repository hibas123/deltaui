//! A whole set of colors from a few seeds: an accent, a mode and, if wanted, a tint for the
//! neutrals. The neutrals are stepped evenly in OKLCH lightness, so surfaces, controls and
//! borders keep their order and spacing whatever the hue.

use deltaui::theme_serde::ColorSpec;
use deltaui::{Color, Theme};
use serde_json::{Map, Value};

// --- MARK: OKLCH

fn to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// `(lightness 0–1, chroma, hue in degrees)` of a color.
pub fn to_oklch(c: Color) -> (f32, f32, f32) {
    let [r, g, b, _] = c.components;
    let (r, g, b) = (to_linear(r), to_linear(g), to_linear(b));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let lab_l = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let bb = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (
        lab_l,
        a.hypot(bb),
        bb.atan2(a).to_degrees().rem_euclid(360.0),
    )
}

fn from_oklch_unclamped(l: f32, c: f32, h: f32) -> [f32; 3] {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// The color with this lightness and hue and as much of `chroma` as fits in sRGB.
pub fn from_oklch(l: f32, chroma: f32, hue: f32) -> Color {
    let (mut lo, mut hi) = (0.0_f32, chroma.max(0.0));
    let fits = |c: f32| {
        from_oklch_unclamped(l, c, hue)
            .iter()
            .all(|v| (-0.0005..=1.0005).contains(v))
    };
    let c = if fits(hi) {
        hi
    } else {
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    };
    let [r, g, b] = from_oklch_unclamped(l, c, hue).map(|v| from_linear(v.clamp(0.0, 1.0)));
    Color::new([r, g, b, 1.0])
}

// --- MARK: Palette

fn mix(a: Color, b: Color, t: f32) -> Color {
    let (x, y) = (a.components, b.components);
    Color::new([
        x[0] + (y[0] - x[0]) * t,
        x[1] + (y[1] - x[1]) * t,
        x[2] + (y[2] - x[2]) * t,
        x[3],
    ])
}

/// A shade of `accent` for hover or pressed: a step toward `first`, as far as `on` stays as
/// readable on it as on the accent itself (at most 4.5:1 is asked); if no step does, one toward
/// `second`.
fn readable_shade(accent: Color, on: Color, first: Color, second: Color) -> Color {
    let wanted = crate::audit::contrast(on, accent).min(4.5);
    [
        (first, 0.2),
        (first, 0.12),
        (first, 0.06),
        (second, 0.12),
        (second, 0.06),
    ]
    .into_iter()
    .map(|(toward, amount)| mix(accent, toward, amount))
    .find(|c| crate::audit::contrast(on, *c) >= wanted)
    .unwrap_or(accent)
}

/// What a palette is made from.
pub struct Seeds {
    /// A dark theme (otherwise light).
    pub dark: bool,
    /// The accent color.
    pub accent: Color,
    /// A color whose hue tints the neutrals (backgrounds, borders, text). `None`: the accent's
    /// hue, very faint.
    pub tint: Option<Color>,
}

/// The color tokens for `seeds`, as the `colors` object of a theme file, plus `is_dark`.
pub fn generate(seeds: &Seeds) -> Value {
    let (_, accent_chroma, accent_hue) = to_oklch(seeds.accent);
    let (hue, chroma) = match seeds.tint {
        Some(t) => {
            let (_, c, h) = to_oklch(t);
            (h, c.min(0.04))
        }
        // A grey accent has no hue worth following.
        None => (accent_hue, (accent_chroma * 0.1).clamp(0.004, 0.02)),
    };
    let neutral = |l: f32| from_oklch(l, chroma, hue);
    // Lightness of the neutrals, dark and light (see the built-in themes for the spacing).
    let n = |dark: f32, light: f32| neutral(if seeds.dark { dark } else { light });

    // The accent's shades, the focus ring and the text on it start from the library's own rule
    // (`Theme::with_accent`); the hover and pressed shades are then kept readable under the
    // text on them, which the library only asks to be 3:1 there.
    let base = if seeds.dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    let mut t = base.with_accent(seeds.accent);
    t.accent_hover = readable_shade(seeds.accent, t.on_accent, Color::WHITE, Color::BLACK);
    t.accent_active = readable_shade(seeds.accent, t.on_accent, Color::BLACK, Color::WHITE);

    // Danger, success and warning keep their hues; only lightness follows the mode.
    let signal = |hue: f32| from_oklch(if seeds.dark { 0.72 } else { 0.55 }, 0.17, hue);

    let colors: [(&str, Color); 22] = [
        ("background", n(0.17, 0.985)),
        ("surface", n(0.21, 1.0)),
        ("control", n(0.27, 0.95)),
        ("control_hover", n(0.32, 0.92)),
        ("control_active", n(0.37, 0.89)),
        ("control_disabled", n(0.23, 0.96)),
        ("border", n(0.33, 0.85)),
        ("border_hover", n(0.45, 0.78)),
        ("border_input", n(0.53, 0.64)),
        ("input_background", n(0.15, 1.0)),
        ("text", n(0.95, 0.22)),
        ("text_muted", n(0.74, 0.46)),
        ("text_disabled", n(0.52, 0.68)),
        ("placeholder", n(0.62, 0.52)),
        ("accent", t.accent),
        ("accent_hover", t.accent_hover),
        ("accent_active", t.accent_active),
        ("on_accent", t.on_accent),
        ("focus", t.focus),
        ("danger", signal(25.0)),
        ("success", signal(150.0)),
        ("warning", signal(75.0)),
    ];
    let mut map = Map::new();
    let mut c = Map::new();
    for (name, color) in colors {
        c.insert(name.into(), Value::String(ColorSpec(color).to_hex()));
    }
    map.insert("is_dark".into(), Value::Bool(seeds.dark));
    map.insert("colors".into(), Value::Object(c));
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{audit, doc::ThemeDoc};

    #[test]
    fn a_palette_sets_exactly_the_color_tokens() {
        let palette = generate(&Seeds {
            dark: true,
            accent: deltaui::rgb(16, 185, 129),
            tint: None,
        });
        let mut set: Vec<_> = palette["colors"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        let mut tokens: Vec<_> = crate::tokens::COLORS
            .iter()
            .map(|t| t.name.to_string())
            .collect();
        set.sort();
        tokens.sort();
        assert_eq!(set, tokens);
    }

    #[test]
    fn oklch_round_trips() {
        for c in [
            deltaui::rgb(16, 185, 129),
            deltaui::rgb(220, 38, 38),
            deltaui::rgb(40, 40, 40),
        ] {
            let (l, ch, h) = to_oklch(c);
            let back = from_oklch(l, ch, h).to_rgba8();
            let c = c.to_rgba8();
            for (a, b) in [(back.r, c.r), (back.g, c.g), (back.b, c.b)] {
                assert!(a.abs_diff(b) <= 1, "{back:?} vs {c:?}");
            }
        }
    }

    #[test]
    fn a_generated_palette_is_a_valid_theme_and_reads_well() {
        for dark in [true, false] {
            for accent in [
                deltaui::rgb(16, 185, 129),
                deltaui::rgb(99, 102, 241),
                deltaui::rgb(250, 204, 21),
            ] {
                let mut doc = ThemeDoc::default();
                doc.patch(&generate(&Seeds {
                    dark,
                    accent,
                    tint: None,
                }))
                .unwrap();
                let theme = doc.theme();
                assert_eq!(theme.is_dark, dark);
                assert_eq!(theme.accent, accent);
                // Text on the accent can only be as readable as the accent allows (a mid tone
                // like indigo gets 4.4:1 from white as well as from black); its shades must
                // not be worse than that. Likewise how the accent itself stands out from the background.
                let on = audit::contrast(theme.on_accent, accent).min(4.5);
                for shade in [theme.accent_hover, theme.accent_active] {
                    assert!(audit::contrast(theme.on_accent, shade) >= on - 1e-9);
                }
                let bad: Vec<_> = audit::audit(&theme)
                    .into_iter()
                    .filter(|p| {
                        !p.passes()
                            && !p.name.starts_with("on_accent")
                            && !p.name.starts_with("accent on")
                    })
                    .map(|p| (p.name, p.ratio))
                    .collect();
                assert!(bad.is_empty(), "dark {dark}, accent {accent:?}: {bad:?}");
            }
        }
    }
}
