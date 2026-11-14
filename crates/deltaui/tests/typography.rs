//! Text modifiers that chain (`text(..).muted()`), and the bundled symbol fonts.

use deltaui::prelude::*;
use deltaui::properties::ContentColor;
use deltaui::testing::Harness;
use deltaui::{Color, theme};

fn color_of(h: &Harness, label: &str) -> Color {
    let id = h.find_text(label).expect(label);
    h.inherited_property::<ContentColor>(id).color
}

#[test]
fn tone_methods_use_the_theme() {
    let mut h = Harness::with_size(300, 200, || {
        column((
            text("plain"),
            text("muted").muted(),
            text("caption").caption(),
            text("bad").danger(),
            text("good").success(),
            text("careful").warning(),
            text("head").heading(),
            text("big").title().muted(),
        ))
    });
    h.pump();
    let t = theme();
    assert_eq!(color_of(&h, "muted"), t.text_muted);
    assert_eq!(color_of(&h, "caption"), t.text_muted);
    assert_eq!(color_of(&h, "bad"), t.danger);
    assert_eq!(color_of(&h, "good"), t.success);
    assert_eq!(color_of(&h, "careful"), t.warning);
    assert_eq!(color_of(&h, "big"), t.text_muted, "tone and size combine");
    assert_ne!(color_of(&h, "plain"), t.text_muted);
    // Sizes: caption < plain < heading < title.
    let height = |label: &str| h.rect_of(h.find_text(label).unwrap()).height();
    assert!(height("caption") < height("plain"));
    assert!(height("plain") < height("head"));
    assert!(height("head") < height("big"));
}

#[test]
fn symbol_fonts_register() {
    deltaui::register_symbol_fonts();
    let mut h = Harness::with_size(300, 100, || text("← → ↑ ↓ ▲ ▼ ◀ ▶ ▸ ▾ ✓ ✗ ● ★ ⌘"));
    h.pump();
    assert!(
        h.rect_of(h.find_texts("← → ↑ ↓ ▲ ▼ ◀ ▶ ▸ ▾ ✓ ✗ ● ★ ⌘")[0])
            .width()
            > 50.0
    );
}
