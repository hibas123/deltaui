//! A hovered tab changes its background.

use next_core::prelude::*;
use next_core::raw::InteractWidget;
use next_core::testing::Harness;

use masonry::properties::Background;

#[test]
fn hovered_tab_changes_background() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Tabs {
        One,
        Two,
    }
    set_theme(Theme::cybercore());
    let selected = signal(Tabs::One);
    let mut h = Harness::new(move || {
        tabs(selected)
            .tab(Tabs::One, "One", || text("1"))
            .tab(Tabs::Two, "Two", || text("2"))
    });
    let tab_ids: Vec<_> = h.find_all::<InteractWidget>();
    eprintln!("{} interact widgets", tab_ids.len());
    let two = h.find_text("Two").unwrap();
    let before: Vec<_> = tab_ids
        .iter()
        .map(|id| h.property::<Background>(*id))
        .collect();
    h.hover(two);
    let after: Vec<_> = tab_ids
        .iter()
        .map(|id| h.property::<Background>(*id))
        .collect();
    assert_ne!(before, after, "no tab changed its background on hover");
    set_theme(Theme::dark());
}

#[test]
fn hovering_a_tab_changes_its_label_color_and_back() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Tabs {
        One,
        Two,
    }
    use masonry::properties::ContentColor;
    set_theme(Theme::cybercore());
    let selected = signal(Tabs::One);
    let mut h = Harness::new(move || {
        column((
            tabs(selected)
                .tab(Tabs::One, "One", || text("1"))
                .tab(Tabs::Two, "Two", || text("2")),
            button("away"),
        ))
    });
    let label = h.find_text("Two").unwrap();
    let away = h.find_text("away").unwrap();
    let idle = h.inherited_property::<ContentColor>(label);
    h.hover(label);
    let hovered = h.inherited_property::<ContentColor>(label);
    assert_ne!(idle, hovered, "the label kept its color under the pointer");
    assert_eq!(hovered, ContentColor::new(Theme::cybercore().text));
    h.hover(away);
    assert_eq!(h.inherited_property::<ContentColor>(label), idle);
    set_theme(Theme::dark());
}
