//! Dark mode and font size follow the system's settings.

use next_core::prelude::*;
use next_core::testing::Harness;
use next_core::{Theme, set_theme, theme};

#[test]
fn theme_follows_the_system() {
    set_theme(Theme::light());
    let mut h = Harness::new(|| {
        next_core::follow_system_theme();
        next_core::follow_system_font_scale();
        text("Hello")
    });
    // Nothing reported yet: the app keeps its theme.
    assert_eq!(theme().background, Theme::light().background);

    h.set_system_dark(true);
    assert_eq!(theme().background, Theme::dark().background);
    h.set_system_dark(false);
    assert_eq!(theme().background, Theme::light().background);

    // Font size: scaled from the base, and back.
    let base = theme().font_size;
    h.set_system_font_scale(1.3);
    assert!(
        (theme().font_size - base * 1.3).abs() < 0.01,
        "{}",
        theme().font_size
    );
    // A mode switch keeps the size.
    h.set_system_dark(true);
    assert!((theme().font_size - base * 1.3).abs() < 0.01);
    h.set_system_font_scale(1.0);
    assert!((theme().font_size - base).abs() < 0.01);
}
