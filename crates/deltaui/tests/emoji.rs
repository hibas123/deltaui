//! Color bitmap emoji (Noto Color Emoji's CBDT strikes are PNGs) draw instead of failing.

#![cfg(all(feature = "testing", target_os = "linux"))]

use deltaui::prelude::*;
use deltaui::testing::Harness;

const SYSTEM_EMOJI: &str = "/usr/share/fonts/noto/NotoColorEmoji.ttf";

#[test]
fn a_bitmap_emoji_is_drawn_in_color() {
    if !std::path::Path::new(SYSTEM_EMOJI).exists() {
        return;
    }
    let mut h = Harness::with_size(200, 120, || text("👋 🎉 👏 🙏").font_size(48.0));
    let image = h.render();
    let colored = image
        .pixels()
        .filter(|p| {
            let [r, g, b, _] = p.0;
            r.max(g).max(b) - r.min(g).min(b) > 60
        })
        .count();
    assert!(
        colored > 500,
        "only {colored} colored pixels: the emoji were not drawn"
    );
}

#[test]
fn a_bitmap_emoji_is_drawn_on_the_gpu() {
    if !std::path::Path::new(SYSTEM_EMOJI).exists() {
        return;
    }
    let mut h = Harness::with_size(200, 120, || text("👋 🎉 👏 🙏").font_size(48.0));
    let Some(image) = h.render_gpu() else {
        return;
    };
    let colored = image
        .pixels()
        .filter(|p| {
            let [r, g, b, _] = p.0;
            r.max(g).max(b) - r.min(g).min(b) > 60
        })
        .count();
    assert!(colored > 500, "only {colored} colored pixels on the GPU");
}

#[test]
fn a_huge_bitmap_emoji_is_skipped_on_the_gpu() {
    if !std::path::Path::new(SYSTEM_EMOJI).exists() {
        return;
    }
    let mut h = Harness::with_size(600, 400, || text("👋 🙏").font_size(300.0));
    let _ = h.render_gpu();
}
