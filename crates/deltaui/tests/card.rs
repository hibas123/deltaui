//! The card widget takes its look from the theme, and its own style on top.

use deltaui::prelude::*;
use deltaui::properties::{Background, CornerMarks, Padding};
use deltaui::testing::Harness;

#[test]
fn card_follows_the_theme_and_its_own_style() {
    set_theme(Theme::dark());
    let mut ids = None;
    let mut h = Harness::new(|| {
        let plain = card(text("one")).build();
        let tight = card(text("two")).style(|s| s.padding(4.0)).build();
        ids = Some((plain.id(), tight.id()));
        column((plain, tight))
    });
    let (plain, tight) = ids.unwrap();
    assert_eq!(
        h.property::<Background>(plain),
        Background::Color(Theme::dark().surface)
    );
    assert_eq!(h.property::<CornerMarks>(plain), CornerMarks::default());
    let padding = |p: Padding| p.left.get();
    assert_eq!(padding(h.property::<Padding>(plain)), 16.0);
    assert_eq!(padding(h.property::<Padding>(tight)), 4.0);

    // Cybercore adds bracket marks; a card's own padding survives the theme change.
    set_theme(Theme::cybercore());
    h.pump();
    assert!(h.property::<CornerMarks>(plain).is_visible());
    assert_eq!(padding(h.property::<Padding>(tight)), 4.0);
    set_theme(Theme::dark());
}

#[test]
fn a_cards_own_style_merges_with_the_themes_states() {
    use deltaui::properties::BoxShadow;
    let red = rgb(255, 0, 0);
    let blue = rgb(0, 0, 255);
    set_theme(Theme::dark().component(|c| {
        c.card = Style::default().when_hovered(move |s| s.background(red));
    }));
    let ids = std::rc::Rc::new(std::cell::Cell::new(None));
    let ids_in = ids.clone();
    let mut h = Harness::new(move || {
        let c = card(text("inside"))
            .style(move |s| {
                s.padding(4.0)
                    .when_hovered(|s| s.shadow(0.0, 0.0, 5.0, blue))
            })
            // A second style over the first is merged into the same manager.
            .style(move |s| s.border(3.0, blue))
            .build();
        ids_in.set(Some(c.id()));
        column((c, button("away")))
    });
    let id = ids.get().unwrap();
    let inside = h.find_text("inside").unwrap();
    let away = h.find_text("away").unwrap();
    h.hover(inside);
    assert_eq!(h.property::<Background>(id), Background::Color(red));
    assert_ne!(h.property::<BoxShadow>(id), BoxShadow::default());
    assert_eq!(h.property::<Padding>(id).left.get(), 4.0);
    h.hover(away);
    assert_eq!(
        h.property::<Background>(id),
        Background::Color(Theme::dark().surface)
    );
    assert_eq!(h.property::<BoxShadow>(id), BoxShadow::default());
    set_theme(Theme::dark());
}
