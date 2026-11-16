//! Modifiers (`style`, `flex`, `disabled`, `tooltip`, …) keep the type of a builder view, so the
//! widget's own methods work after them, in any order (API-03).

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{SliderView, TextView};

// Compiles only if the modifiers return the builder itself.
fn styled_slider(value: Signal<f64>) -> SliderView {
    slider(value, 0.0..=1.0)
        .style(|s| s.width(200.0))
        .flex(1.0)
        .tooltip("Volume")
        .step(0.1)
}

fn muted(label: &'static str) -> TextView {
    text(label).style(|s| s.padding(4.0))
}

#[test]
fn widget_methods_work_after_modifiers() {
    let value = signal(0.5);
    let clicks = signal(0);
    let mut h = Harness::with_size(400, 200, move || {
        column((
            styled_slider(value),
            muted("Muted").bold(),
            button("Go")
                .style(|s| s.width(120.0))
                .disabled(|| false)
                .primary()
                .on_click(move || clicks.update(|c| *c += 1)),
            card(text("In a card")).style(|s| s.padding(20.0)).flex(1.0),
        ))
    });
    h.pump_settled();

    // `.style(..)` took effect on the slider, the text and the card.
    let slider = h.find_role(deltaui::accesskit::Role::Slider)[0];
    assert_eq!(h.rect_of(slider).width(), 200.0);
    let card_text = h.find_text("In a card").unwrap();
    let card = deltaui::low_level::with_tree(|t| t.parent(card_text)).unwrap();
    // The padding, inside the card's 1 px border.
    assert_eq!(h.rect_of(card_text).x0 - h.rect_of(card).x0, 21.0);

    // The button kept its click handler although it came after `style` and `disabled`.
    let go = h.find_text("Go").unwrap();
    h.click(go);
    assert_eq!(clicks.get_untracked(), 1);
}

#[test]
fn opaque_views_take_modifiers_too() {
    fn component(label: &'static str) -> impl View {
        text(label)
    }
    let mut h = Harness::with_size(300, 100, move || {
        row((
            component("fixed")
                .style(|s| s.width(100.0))
                .disabled(|| true),
            component("grows").flex(1.0).style(|s| s.padding(0.0)),
        ))
        .style(|s| s.gap(0.0))
    });
    h.pump_settled();
    let fixed = h.find_text("fixed").unwrap();
    let grows = h.find_text("grows").unwrap();
    assert_eq!(h.rect_of(fixed).width(), 100.0);
    assert_eq!(h.rect_of(grows).width(), 200.0);
    assert!(deltaui::low_level::with_tree(|t| t.is_disabled(fixed)));
}
