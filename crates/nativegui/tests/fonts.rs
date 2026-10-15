//! Registered fonts are used as glyph fallback (skipped if the system font is missing).

use nativegui::prelude::*;
use nativegui::testing::Harness;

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
    assert!(after > before + 50);
}
