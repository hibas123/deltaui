//! Theme tokens beyond colors: unset values are derived, components override widgets.

use deltaui::properties::{BorderWidth, BoxShadow, CornerRadius};
use deltaui::testing::Harness;
use deltaui::*;

#[test]
fn unset_tokens_derive_from_the_rest() {
    let t = Theme {
        radius: 9.0,
        ..Theme::dark()
    };
    assert_eq!(t.border_width(), 1.0);
    assert_eq!(t.radius_small(), 6.0);
    assert_eq!(t.radius_large(), 14.0);
    assert_eq!(t.radius_pill(), 999.0);
    let t = Theme {
        shape: Shape {
            radius_large: Some(2.0),
            ..Shape::default()
        },
        ..t
    };
    assert_eq!(t.radius_large(), 2.0);
    assert_eq!(t.radius_small(), 6.0);
}

#[test]
fn cybercore_restyles_widgets_and_light_resets_them() {
    let mut id = None;
    let mut h = Harness::new(|| {
        let b = button("x").build();
        id = Some(b.id());
        column((b,)).style(|s| s.padding(16.0))
    });
    let id = id.unwrap();
    set_theme(Theme::cybercore());
    h.pump();
    assert_eq!(
        h.property::<BorderWidth>(id),
        BorderWidth::all(deltaui::layout::Length::px(2.0))
    );
    // Only the top right and bottom left corners are rounded.
    let px = deltaui::layout::Length::px;
    assert_eq!(
        h.property::<CornerRadius>(id),
        CornerRadius::new(px(0.0), px(8.0), px(0.0), px(8.0))
    );
    set_theme(Theme::light());
    h.pump();
    assert_eq!(
        h.property::<BorderWidth>(id),
        BorderWidth::all(deltaui::layout::Length::px(1.0))
    );
    assert_eq!(h.property::<BoxShadow>(id), BoxShadow::default());
    set_theme(Theme::dark());
}

#[test]
fn cybercore_with_recolors_every_component() {
    let amber = hex(0xffb000);
    let mut h = Harness::new(|| {
        column((
            button("Run"),
            text_input(reactive::signal(String::from("abc"))),
            checkbox(reactive::signal(true), "on"),
            scroll(column((text("a"), text("b")))).style(|s| s.height(40.0)),
        ))
        .style(|s| s.padding(16.0).gap(8.0))
    });
    set_theme(Theme::cybercore_with(amber));
    h.pump();
    let img = h.render();
    // Cyan has a high green and blue and a low red; amber has the opposite.
    let cyan_pixels = img
        .pixels()
        .filter(|p| p[3] > 0 && p[0] < 80 && p[1] > 100 && p[2] > 100 && p[2] > p[0] + 60)
        .count();
    assert_eq!(cyan_pixels, 0, "cyan pixels left with an amber accent");
    let amber_pixels = img
        .pixels()
        .filter(|p| p[0] > 150 && p[1] > 80 && p[2] < 60)
        .count();
    assert!(amber_pixels > 0);
    set_theme(Theme::dark());
}
