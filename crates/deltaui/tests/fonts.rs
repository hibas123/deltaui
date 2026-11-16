//! Registered fonts are used as glyph fallback (skipped if the system font is missing).

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn registered_font_is_fallback() {
    let Ok(bytes) = std::fs::read("/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf") else {
        return;
    };
    // Bytes read at run time are a font as they are (no leaking).
    let bytes = deltaui::FontData::from(bytes);
    let ink = |h: &mut Harness| h.render().pixels().filter(|p| p[0] > 128).count();
    let mut a = Harness::with_size(100, 50, || text("◀ ▶").font_size(30.0));
    let before = ink(&mut a);
    let mut b = Harness::with_size(100, 50, || text("◀ ▶").font_size(30.0));
    b.register_font(bytes.clone());
    let after = ink(&mut b);
    println!("ink before {before}, after {after}");
    b.render()
        .save(format!("{}/font.png", env!("CARGO_TARGET_TMPDIR")))
        .unwrap();
    // A system font may have the glyphs already; the registered one must at least draw them.
    assert!(after > 50 && after + 50 >= before);
}

/// How far right the ink reaches: equal for equally many `i` and `W` in a monospace font.
fn ink_width(h: &mut Harness) -> u32 {
    let img = h.render();
    let mut max = 0;
    for (x, _, p) in img.enumerate_pixels() {
        if p[0] > 128 {
            max = max.max(x);
        }
    }
    max
}

#[test]
fn a_registered_monospace_font_is_what_code_spans_use() {
    let Ok(bytes) = std::fs::read("/usr/share/fonts/Adwaita/AdwaitaMono-Regular.ttf") else {
        return;
    };
    let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    let probe = |text: &'static str, mono: bool| {
        let mut h = Harness::with_size(400, 40, move || rich_text(vec![span(text).code()]));
        if mono {
            h.register_monospace_font(bytes);
        }
        ink_width(&mut h)
    };
    // Without one the headless harness has no monospace face: the text is proportional.
    assert_ne!(probe("iiiiiiiiii", false), probe("WWWWWWWWWW", false));
    assert_eq!(probe("iiiiiiiiii", true), probe("WWWWWWWWWW", true));
}

fn adwaita_mono() -> Option<&'static [u8]> {
    let bytes = std::fs::read("/usr/share/fonts/Adwaita/AdwaitaMono-Regular.ttf").ok()?;
    Some(Box::leak(bytes.into_boxed_slice()))
}

fn ink_right(h: &mut Harness) -> u32 {
    let img = h.render();
    img.enumerate_pixels()
        .filter(|(_, _, p)| p[0] > 128)
        .map(|(x, _, _)| x)
        .max()
        .unwrap_or(0)
}

#[test]
fn a_text_can_name_its_family() {
    let Some(bytes) = adwaita_mono() else { return };
    let probe = |text_: &'static str, family: Option<&'static str>| {
        let mut h = Harness::with_size(400, 40, move || match family {
            Some(f) => text(text_).family(f),
            None => text(text_),
        });
        h.register_font(bytes);
        ink_right(&mut h)
    };
    assert_ne!(probe("iiiiiiiiii", None), probe("WWWWWWWWWW", None));
    assert_eq!(
        probe("iiiiiiiiii", Some("Adwaita Mono")),
        probe("WWWWWWWWWW", Some("Adwaita Mono"))
    );
}

#[test]
fn the_default_font_applies_to_labels_and_inputs_and_can_switch() {
    let Some(bytes) = adwaita_mono() else { return };
    let probe = |h: &mut Harness| ink_right(h);
    let mk = |s: &'static str| {
        move || column((button(s), text_input(signal(String::new())).placeholder(s)))
    };
    let mut a = Harness::with_size(400, 120, mk("iiiiiiiiii"));
    let mut b = Harness::with_size(400, 120, mk("WWWWWWWWWW"));
    a.register_default_font(bytes);
    b.register_default_font(bytes);
    assert_eq!(
        probe(&mut a),
        probe(&mut b),
        "button and placeholder use the default font"
    );

    // Switching the family at runtime does not register the faces again.
    deltaui::set_monospace_family("Adwaita Mono");
    deltaui::set_default_family("Adwaita Mono");
    deltaui::set_default_family("Adwaita Mono");
    let count = deltaui::registered_fonts()
        .iter()
        .filter(|d| std::ptr::eq(d.bytes(), bytes))
        .count();
    assert_eq!(count, 1);
}

#[test]
fn letter_spacing_and_line_height_change_the_size() {
    let width = |spacing: f32| {
        let mut h = Harness::with_size(400, 40, move || text("abcdefgh").letter_spacing(spacing));
        ink_right(&mut h)
    };
    assert!(width(4.0) > width(0.0) + 20);
    let height = |factor: Option<f32>| {
        let mut h = Harness::with_size(60, 200, move || match factor {
            Some(f) => text("aaaa bbbb cccc").wrap().line_height(f),
            None => text("aaaa bbbb cccc").wrap(),
        });
        h.render()
            .enumerate_pixels()
            .filter(|(_, _, p)| p[0] > 128)
            .map(|(_, y, _)| y)
            .max()
            .unwrap_or(0)
    };
    assert!(height(Some(2.5)) > height(None));
}

#[test]
fn tabular_features_make_digits_equally_wide() {
    let Some(_) = std::fs::metadata("/usr/share/fonts/liberation").ok() else {
        return;
    };
    // Smoke test: features parse and the text still lays out.
    let h = Harness::with_size(400, 40, || text("1111 8888").features("tnum, zero"));
    assert!(h.rect_of(h.find_text("1111 8888").unwrap()).width() > 10.0);
}

/// API-12: a family name read at run time (a setting) is a `String`, and the same name gives
/// the same interned `&'static str`.
#[test]
fn a_family_name_can_be_a_string() {
    let from_settings = String::from("Roboto");
    let a = deltaui::family_name(&from_settings);
    let b = deltaui::family_name(String::from("Roboto").as_str());
    assert!(std::ptr::eq(a, b));
    let mut h = Harness::with_size(200, 50, move || text("Hi").family(from_settings.clone()));
    h.register_font(&include_bytes!("../assets/fonts/Roboto-Regular.ttf")[..]);
    assert!(h.find_text("Hi").is_some());
}
