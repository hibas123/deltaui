//! The look of each widget, from the theme's tokens. A widget applies its style reactively, so
//! a theme change restyles it.

use peniko::Color;

use crate::style::Style;
use crate::theme::{Theme, theme_with};

fn sp(t: &Theme, px: f64) -> f64 {
    t.space(px)
}

/// The theme's tokens for a control's frame (button, dropdown field, step input).
fn frame(t: &Theme, s: Style) -> Style {
    s.rounded().border(t.border_width(), t.border)
}

/// Pushes `comp` (a [`Components`](crate::Components) slot) over a themed style.
pub(crate) fn with_component(themed: Style, comp: &Style) -> Style {
    themed.merged(comp)
}

pub(crate) fn button(s: Style) -> Style {
    theme_with(|t| {
        let themed = frame(t, Style::default())
            .padding_xy(sp(t, 14.0), sp(t, 6.0))
            .min_height(t.control_min_height())
            .background(t.control)
            .when_hovered(|s| s.background(t.control_hover).border_color(t.border_hover))
            .when_focused(|s| s.border_color(t.focus))
            .when_pressed(|s| s.background(t.control_active))
            .when_disabled(|s| s.background(t.control_disabled).border_color(t.border));
        // A hover background of the component keeps the label as it is.
        let mut themed = with_component(themed, &t.components.button);
        if t.components.button.sets_hover_background()
            && t.components
                .button
                .variant_text_color(crate::Variant::Hovered)
                .is_none()
            && let Some(c) = t.components.button.text_color()
        {
            themed = themed.when_hovered(|s| s.color(c));
        }
        themed.merged(&s)
    })
}

/// The look variants of a [`button`](crate::button).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ButtonKind {
    Normal,
    Primary,
    Danger,
    Ghost,
}

/// A button of `kind`: the theme's button with the variant's colors under `s`.
pub(crate) fn button_kind(kind: ButtonKind, s: Style) -> Style {
    let over = theme_with(|t| match kind {
        ButtonKind::Normal => Style::default(),
        ButtonKind::Primary => Style::default()
            .background(t.accent)
            .border_color(t.accent)
            .color(t.on_accent)
            .when_hovered(|s| s.background(t.accent_hover).border_color(t.accent_hover))
            .when_pressed(|s| s.background(t.accent_active)),
        ButtonKind::Danger => Style::default()
            .color(t.danger)
            .border_color(t.danger.with_alpha(0.6))
            .when_hovered(|s| s.background(t.danger.with_alpha(0.12)))
            .when_pressed(|s| s.background(t.danger.with_alpha(0.2))),
        // Icon buttons in bars and rows keep their own size.
        ButtonKind::Ghost => Style::default()
            .min_height(0.0)
            .background(Color::TRANSPARENT)
            .border(0.0, Color::TRANSPARENT)
            .color(t.text_muted)
            .when_hovered(|s| s.background(t.control_hover).color(t.text))
            .when_pressed(|s| s.background(t.control_active)),
    });
    button(over.merged(&s))
}

pub(crate) fn text_input(s: Style) -> Style {
    theme_with(|t| {
        let themed = frame(t, Style::default())
            .border_color(t.border_input)
            .padding_xy(sp(t, 10.0), sp(t, 6.0))
            .min_height(t.control_min_height())
            .background(t.input_background)
            .when_hovered(|s| s.border_color(t.border_hover))
            .when_focused(|s| s.border_color(t.focus))
            .when_disabled(|s| s.background(t.control_disabled));
        with_component(themed, &t.components.text_input).merged(&s)
    })
}

pub(crate) fn card(s: Style) -> Style {
    theme_with(|t| {
        let st = Style::default()
            .padding(sp(t, 16.0))
            .rounded_large()
            .background(t.surface)
            .border(t.border_width(), t.border);
        with_component(st, &t.components.card).merged(&s)
    })
}
