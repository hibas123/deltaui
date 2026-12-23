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

#[test]
fn hover_binding_works_on_plain_views_and_keeps_widget_handlers() {
    fn label() -> impl View {
        text("Label")
    }
    let over = signal(true);
    let button_over = signal(false);
    let clicked = signal(false);
    let mut h = Harness::with_size(400, 200, move || {
        column((
            label().bind_hovered(over),
            button("Go")
                .bind_hovered(button_over)
                .on_click(move || clicked.set(true)),
            text(move || if over.get() { "inside" } else { "outside" }),
        ))
    });
    assert!(!over.get());
    h.hover(h.find_text("Label").unwrap());
    assert!(over.get());
    assert!(h.find_text("inside").is_some());
    h.click_text("Go");
    assert!(!over.get());
    assert!(button_over.get() && clicked.get());
}

#[test]
fn focus_binding_distinguishes_a_field_from_its_container() {
    let own = signal(false);
    let within = signal(false);
    let first = signal(false);
    let value = signal(String::new());
    let mut h = Harness::with_size(400, 250, move || {
        column((
            column((
                text_input(value).bind_focused(first).placeholder("Name"),
                text_input(signal(String::new())),
            ))
            .bind_focused(own)
            .bind_focus_within(within),
            button("Done").on_click(|| {}),
        ))
    });
    let inputs = h.inputs();
    h.focus(inputs[0]);
    assert!(first.get() && within.get() && !own.get());
    h.type_text("Ada");
    assert_eq!(value.get(), "Ada");
    h.focus(inputs[1]);
    assert!(!first.get() && within.get() && !own.get());
    h.click_text("Done");
    assert!(!within.get());
}

#[test]
fn removing_a_hovered_and_focused_view_clears_external_signals() {
    let shown = signal(true);
    let over = signal(false);
    let focused = signal(false);
    let within = signal(false);
    let mut h = Harness::with_size(400, 200, move || {
        column((show(
            move || shown.get(),
            move || {
                ui! { button("Go", bind_hovered: over, bind_focused: focused, on_click: || {}) }
            },
        ),))
        .bind_focus_within(within)
    });
    h.click_text("Go");
    assert!(over.get() && focused.get() && within.get());
    shown.set(false);
    h.pump();
    assert!(!over.get() && !focused.get() && !within.get());
}

#[test]
fn closing_the_window_resets_its_interaction_signals() {
    let over = signal(false);
    let focused = signal(false);
    let mut h = Harness::new(move || {
        window(signal(true), WindowOptions::new("Child"), move || {
            button("Go")
                .bind_hovered(over)
                .bind_focused(focused)
                .on_click(|| {})
        })
    });
    h.switch_to_window("Child");
    h.click_text("Go");
    assert!(over.get() && focused.get());
    h.close_active_window();
    assert!(!over.get() && !focused.get());
}
