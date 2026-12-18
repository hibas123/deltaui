//! Contrast checks of a theme's color pairs (WCAG 2.x).

use deltaui::{Color, Theme};

/// One foreground on one background.
#[derive(Clone, Debug)]
pub struct Pair {
    /// What is checked, e.g. `text on surface`.
    pub name: &'static str,
    /// The text (or outline) color.
    pub fg: Color,
    /// What it is on.
    pub bg: Color,
    /// The contrast ratio, 1 to 21.
    pub ratio: f64,
    /// The ratio the pair should reach: 4.5 for text, 3 for controls and outlines.
    pub required: f64,
    /// Whether WCAG asks anything of the pair (disabled things are exempt).
    pub exempt: bool,
}

impl Pair {
    /// Whether the pair is fine.
    pub fn passes(&self) -> bool {
        self.exempt || self.ratio >= self.required
    }
}

fn luminance(c: Color) -> f64 {
    let c = c.to_rgba8();
    let lin = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// `top` laid over `bottom` (a translucent color looks like this on the background).
fn over(top: Color, bottom: Color) -> Color {
    let (t, b) = (top.components, bottom.components);
    let a = t[3];
    Color::new([
        t[0] * a + b[0] * (1.0 - a),
        t[1] * a + b[1] * (1.0 - a),
        t[2] * a + b[2] * (1.0 - a),
        1.0,
    ])
}

/// WCAG contrast ratio of `fg` on `bg` (1 to 21); a translucent `fg` is mixed with `bg` first.
pub fn contrast(fg: Color, bg: Color) -> f64 {
    let bg = over(bg, Color::BLACK);
    let (a, b) = (luminance(over(fg, bg)), luminance(bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The pairs that matter in a theme, with their contrast.
pub fn audit(t: &Theme) -> Vec<Pair> {
    let mut out = Vec::new();
    let mut add = |name, fg, bg, required, exempt| {
        out.push(Pair {
            name,
            fg,
            bg,
            ratio: contrast(fg, bg),
            required,
            exempt,
        });
    };
    add("text on background", t.text, t.background, 4.5, false);
    add("text on surface", t.text, t.surface, 4.5, false);
    add(
        "muted text on background",
        t.text_muted,
        t.background,
        4.5,
        false,
    );
    add("muted text on surface", t.text_muted, t.surface, 4.5, false);
    add("text on control", t.text, t.control, 4.5, false);
    add(
        "text on control (hover)",
        t.text,
        t.control_hover,
        4.5,
        false,
    );
    add(
        "text on control (pressed)",
        t.text,
        t.control_active,
        4.5,
        false,
    );
    add("text on input", t.text, t.input_background, 4.5, false);
    add(
        "placeholder on input",
        t.placeholder,
        t.input_background,
        4.5,
        false,
    );
    add("on_accent on accent", t.on_accent, t.accent, 4.5, false);
    add(
        "on_accent on accent (hover)",
        t.on_accent,
        t.accent_hover,
        4.5,
        false,
    );
    add(
        "on_accent on accent (pressed)",
        t.on_accent,
        t.accent_active,
        4.5,
        false,
    );
    add("accent on background", t.accent, t.background, 3.0, false);
    add("accent on surface", t.accent, t.surface, 3.0, false);
    add(
        "focus ring on background",
        t.focus,
        t.background,
        3.0,
        false,
    );
    add(
        "input border on input",
        t.border_input,
        t.input_background,
        3.0,
        false,
    );
    add("border on background", t.border, t.background, 1.5, false);
    add("danger on surface", t.danger, t.surface, 3.0, false);
    add("success on surface", t.success, t.surface, 3.0, false);
    add("warning on surface", t.warning, t.surface, 3.0, false);
    add(
        "disabled text on disabled control",
        t.text_disabled,
        t.control_disabled,
        4.5,
        true,
    );
    out
}

/// The audit as text: every pair with its ratio, failures first.
pub fn report(t: &Theme) -> String {
    let mut pairs = audit(t);
    pairs.sort_by_key(|p| p.passes());
    let failing = pairs.iter().filter(|p| !p.passes()).count();
    let mut s = if failing == 0 {
        format!("All {} contrast checks pass.\n", pairs.len())
    } else {
        format!("{failing} of {} contrast checks fail:\n", pairs.len())
    };
    for p in &pairs {
        let mark = if p.exempt {
            "–"
        } else if p.passes() {
            "ok"
        } else {
            "FAIL"
        };
        s.push_str(&format!(
            "{mark:>4}  {:>5.2}:1 (needs {:.1})  {}\n",
            p.ratio, p.required, p.name
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_on_white_is_21() {
        assert!((contrast(Color::BLACK, Color::WHITE) - 21.0).abs() < 1e-9);
        assert!((contrast(Color::WHITE, Color::WHITE) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn translucent_text_is_judged_on_what_it_looks_like() {
        let faint = Color::BLACK.with_alpha(0.1);
        assert!(contrast(faint, Color::WHITE) < 1.5);
    }

    #[test]
    fn the_built_in_themes_read_well() {
        for t in [Theme::dark(), Theme::light()] {
            let r = report(&t);
            assert!(r.contains("text on background"), "{r}");
            let bad: Vec<_> = audit(&t)
                .into_iter()
                .filter(|p| !p.passes() && p.name.starts_with("text on"))
                .collect();
            assert!(bad.is_empty(), "{bad:?}");
        }
    }
}
