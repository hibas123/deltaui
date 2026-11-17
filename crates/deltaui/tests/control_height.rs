//! VIS-04: one height for single-line controls, and form rows with one rhythm.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{NodeRef, Theme, control_height, date_picker, form_grid, time_input};

#[test]
fn single_line_controls_share_the_theme_height() {
    let refs: Vec<NodeRef> = (0..7).map(|_| NodeRef::new()).collect();
    let r = refs.clone();
    let mut h = Harness::with_size(600, 600, move || {
        let s = signal(String::new());
        let c = signal(1u32);
        column((
            button("Save").node_ref(&r[0]),
            text_input(s).node_ref(&r[1]),
            dropdown(c, [DropdownOption::new(1u32, "One")]).node_ref(&r[2]),
            number_input(signal(3.0), 0.0..=9.0).node_ref(&r[3]),
            deltaui::combobox(s, |_: &str| vec!["a".to_string()]).node_ref(&r[4]),
            date_picker(signal(deltaui::Date::new(2026, 1, 1))).node_ref(&r[5]),
            time_input(signal(deltaui::Time::new(9, 30))).node_ref(&r[6]),
        ))
    });
    h.pump_settled();
    let heights: Vec<f64> = refs.iter().map(|r| r.rect().unwrap().height()).collect();
    assert!(heights.iter().all(|&x| x == 36.0), "{heights:?}");

    // The token, scaled with the density.
    set_theme(Theme {
        control_height: 40.0,
        spacing: 5.0,
        ..Theme::dark()
    });
    h.pump_settled();
    assert_eq!(control_height(), 50.0);
    let heights: Vec<f64> = refs.iter().map(|r| r.rect().unwrap().height()).collect();
    assert!(heights.iter().all(|&x| x == 50.0), "{heights:?}");
}

#[test]
fn form_rows_have_one_rhythm_and_centred_labels() {
    let mut h = Harness::with_size(900, 600, || {
        let (s, b, v) = (signal(String::new()), signal(true), signal(0.5));
        form_grid()
            .row("Name", text_input(s))
            .row("Notifications", switch(b))
            .row("Volume", slider(v, 0.0..=1.0))
            .row("Bio", text_area(s))
    });
    h.pump_settled();
    let label = |t: &str| h.rect_of(h.find_text(t).unwrap());
    let tops: Vec<f64> = ["Name", "Notifications", "Volume", "Bio"]
        .iter()
        .map(|t| label(t).y0)
        .collect();
    let steps: Vec<f64> = tops.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(steps.iter().all(|s| *s == steps[0]), "even rows: {steps:?}");
    // The name label sits in the middle of its field.
    let field = h.rect_of(h.inputs()[0]);
    assert!((label("Name").center().y - field.center().y).abs() <= 1.0);
    // The bio label is on the text area's first line, not in its middle.
    let area = h.rect_of(h.inputs()[1]);
    assert!(label("Bio").center().y < area.y0 + control_height());
    // The label names the control.
    let name = deltaui::low_level::accessibility_node(h.inputs()[0]);
    assert_eq!(
        name.and_then(|n| n.label().map(str::to_string)).as_deref(),
        Some("Name")
    );
}

#[test]
fn a_compact_form_puts_labels_above() {
    let mut h = Harness::with_size(380, 600, || {
        form_grid().row("Name", text_input(signal(String::new())))
    });
    h.pump_settled();
    let label = h.rect_of(h.find_text("Name").unwrap());
    let field = h.rect_of(h.inputs()[0]);
    assert!(label.y1 <= field.y0, "{label:?} above {field:?}");
    assert_eq!(field.x0, label.x0);
}
