//! Switching themes re-lays out widgets whose size depends on the theme.

use next_core::prelude::*;
use next_core::testing::Harness;

#[test]
fn switching_from_a_square_theme_to_cybercore_relayouts_buttons() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Tabs {
        One,
        Two,
    }
    set_theme(Theme {
        radius: 0.0,
        ..Theme::dark()
    });
    let mut h = Harness::new(|| {
        column((
            button("Button"),
            button(row((text("Save"), text("more")))),
            dropdown(signal(0usize), [(0usize, "Germany"), (1, "France")]),
            tabs(signal(Tabs::One))
                .tab(Tabs::One, "One", || text("1"))
                .tab(Tabs::Two, "Two", || text("2")),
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
