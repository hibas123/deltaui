//! Hovering an option of an open dropdown colors its label.

use next_core::prelude::*;
use next_core::testing::Harness;
use masonry::properties::ContentColor;

#[test]
fn hovered_dropdown_option_gets_the_hover_color() {
    set_theme(Theme::cybercore());
    let value = signal(0usize);
    let mut h =
        Harness::new(move || dropdown(value, [(0usize, "Germany"), (1, "France"), (2, "Japan")]));
    h.click_text("Germany");
    let japan = h.find_text("Japan").unwrap();
    let idle = h.inherited_property::<ContentColor>(japan);
    h.hover(japan);
    let hovered = h.inherited_property::<ContentColor>(japan);
    eprintln!("idle {idle:?}\nhovered {hovered:?}");
    assert_eq!(hovered, ContentColor::new(Theme::cybercore().accent));
    set_theme(Theme::dark());
}

#[test]
fn cybercore_button_fills_and_its_label_turns_dark_on_hover() {
    use masonry::properties::Background;
    set_theme(Theme::cybercore());
    let mut ids = None;
    let mut h = Harness::new(|| {
        let b = button("Save").build();
        ids = Some(b.id());
        column((b, button("away")))
    });
    let button_id = ids.unwrap();
    let label = h.find_text("Save").unwrap();
    let away = h.find_text("away").unwrap();
    let t = Theme::cybercore();
    assert_eq!(
        h.inherited_property::<ContentColor>(label),
        ContentColor::new(t.accent)
    );
    h.hover(label);
    assert_eq!(
        h.property::<Background>(button_id),
        Background::Color(t.accent)
    );
    assert_eq!(
        h.inherited_property::<ContentColor>(label),
        ContentColor::new(t.on_accent)
    );
    h.hover(away);
    assert_eq!(
        h.inherited_property::<ContentColor>(label),
        ContentColor::new(t.accent)
    );
    set_theme(Theme::dark());
}

#[test]
fn a_button_keeps_its_theme_label_color_inside_a_colored_container() {
    use masonry::properties::ContentColor;
    set_theme(Theme::cybercore());
    let h =
        Harness::new(|| column((text("plain"), button("Inside"))).style(|s| s.color(theme().text)));
    let t = Theme::cybercore();
    let plain = h.find_text("plain").unwrap();
    let inside = h.find_text("Inside").unwrap();
    assert_eq!(
        h.inherited_property::<ContentColor>(plain),
        ContentColor::new(t.text)
    );
    assert_eq!(
        h.inherited_property::<ContentColor>(inside),
        ContentColor::new(t.accent)
    );
    set_theme(Theme::dark());
}

#[test]
fn a_button_in_a_modal_keeps_its_theme_label_color() {
    use masonry::properties::ContentColor;
    set_theme(Theme::cybercore());
    let open = signal(true);
    let mut h = Harness::new(move || {
        column((
            text("page"),
            modal(open, || {
                container(column((
                    text("Title"),
                    row((button("Cancel"), button("OK"))),
                )))
                .style(|s| dialog_style(s.padding(20.0)))
            }),
        ))
    });
    h.pump();
    let t = Theme::cybercore();
    let cancel = h.find_text("Cancel").unwrap();
    assert_eq!(
        h.inherited_property::<ContentColor>(cancel),
        ContentColor::new(t.accent)
    );
    set_theme(Theme::dark());
}
