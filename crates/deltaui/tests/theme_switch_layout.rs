//! Switching themes re-lays out widgets whose size depends on the theme.

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn switching_from_a_square_theme_to_cybercore_relayouts_buttons() {
    set_theme(Theme {
        radius: 0.0,
        ..Theme::dark()
    });
    let mut h = Harness::new(|| {
        column((
            button("Button"),
            button(row((text("Save"), text("more")))),
            dropdown(signal(0usize), [(0usize, "Germany"), (1, "France")]),
            tabs(signal(0usize))
                .tab("One", || text("1"))
                .tab("Two", || text("2")),
        ))
    });
    for theme in [
        Theme::cybercore(),
        Theme::light(),
        Theme::cybercore(),
        Theme::dark(),
    ] {
        set_theme(theme);
        h.pump();
        h.pump();
    }
    set_theme(Theme::dark());
}
