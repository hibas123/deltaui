//! Registered fonts are used as glyph fallback (skipped if the system font is missing).

use next_core::prelude::*;
use next_core::testing::Harness;

#[test]
fn registered_font_is_fallback() {
    let Ok(bytes) = std::fs::read("/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf") else {
        return;
    };
    let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    let ink = |h: &mut Harness| h.render().pixels().filter(|p| p[0] > 128).count();
    let mut a = Harness::with_size(100, 50, || text("◀ ▶").font_size(30.0));
    let before = ink(&mut a);
    let mut b = Harness::with_size(100, 50, || text("◀ ▶").font_size(30.0));
    b.register_font(bytes);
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
