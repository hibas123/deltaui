//! Theme tokens beyond colors: unset values are derived, components override widgets.

use next_core::testing::Harness;
use next_core::*;
use masonry::properties::{BorderWidth, BoxShadow, CornerRadius};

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
        BorderWidth::all(masonry::layout::Length::px(2.0))
    );
    // Only the top right and bottom left corners are rounded.
    let px = masonry::layout::Length::px;
    assert_eq!(
        h.property::<CornerRadius>(id),
        CornerRadius::new(px(0.0), px(8.0), px(0.0), px(8.0))
    );
    set_theme(Theme::light());
    h.pump();
    assert_eq!(
        h.property::<BorderWidth>(id),
        BorderWidth::all(masonry::layout::Length::px(1.0))
    );
    assert_eq!(h.property::<BoxShadow>(id), BoxShadow::default());
    set_theme(Theme::dark());
}
