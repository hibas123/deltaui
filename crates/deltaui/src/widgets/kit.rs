//! Small building blocks every app ends up writing: typography, pills, titled sections, empty
//! and loading states, icon buttons, a dialog box and an `Option`-aware `show`.
//!
//! They only use the theme (accent, muted text, danger), so they follow theme changes.

use crate::control::dynamic;
use crate::theme::theme;
use crate::view::{IntoText, View, ViewExt};
use crate::widgets::{
    Align, ButtonView, Icon, button, card, column, empty, row, scroll, spacer, spinner, text,
};
use peniko::Color;

/// Window width (logical px) below which [`is_compact`] is true: phones and narrow windows.
pub const COMPACT_WIDTH: f64 = 760.0;

/// Whether the window is narrow (a phone, a half-screen window): the width is below
/// [`COMPACT_WIDTH`]. Reactive, so call it where a signal read is tracked (a `style` closure, a
/// `dynamic` source, an `effect`).
///
/// Panics outside of a window, like [`use_window`](crate::use_window).
pub fn is_compact() -> bool {
    crate::use_window().width() < COMPACT_WIDTH
}

// --- MARK: Typography

/// Secondary text: smaller, in the theme's muted color, wrapping at the container's width.
pub fn muted(content: impl IntoText) -> impl View {
    text(content)
        .wrap()
        .font_size(13.0)
        .style(|s| s.fill_width().color(theme().text_muted))
}

/// A short muted note, one line: extra small and muted.
pub fn caption(content: impl IntoText) -> impl View {
    text(content)
        .font_xsmall()
        .style(|s| s.color(theme().text_muted))
}

/// A heading inside a screen or card.
pub fn heading(content: impl IntoText) -> impl View {
    text(content).font_size(16.0).bold()
}

/// The title of a screen.
pub fn title(content: impl IntoText) -> impl View {
    text(content)
        .font_size(24.0)
        .bold()
        .wrap()
        .style(|s| s.fill_width())
}

// --- MARK: Buttons

/// A button with only an icon (`label` is the name screen readers announce): no frame until
/// hovered, muted color.
pub fn icon_button(icon: Icon, label: impl IntoText) -> ButtonView {
    button(crate::widgets::icon(icon).size(18.0))
        .label(label)
        .ghost()
}

// --- MARK: Containers

/// A titled card; `actions` sits at the right end of the title row.
pub fn section(title: impl IntoText, actions: impl View, body: impl View) -> impl View {
    card(
        column((
            row((heading(title), spacer(), actions))
                .align(Align::Center)
                .style(|s| s.gap(8.0)),
            body,
        ))
        .style(|s| s.fill_width().gap(14.0)),
    )
}

/// A small rounded label in `color` on a faint fill of the same color (a status).
pub fn status_pill(label: impl IntoText, color: Color) -> impl View {
    text(label).font_xsmall().bold().style(move |s| {
        s.color(color)
            .background(color.with_alpha(0.14))
            .padding_xy(8.0, 2.0)
            .radius(20.0)
    })
}

/// A spinner with a muted label, for a part of a screen that is loading.
pub fn loading_row(label: impl IntoText) -> impl View {
    row((spinner(), muted(label)))
        .align(Align::Center)
        .style(|s| s.gap(10.0).padding(8.0))
}

/// What a list or screen shows when there is nothing yet: an icon, a title, a hint and an
/// optional call to action (pass `empty()` for none).
pub fn empty_state(
    icon: Icon,
    title: impl IntoText,
    hint: impl IntoText,
    action: impl View,
) -> impl View {
    column((
        crate::widgets::icon(icon)
            .size(34.0)
            .style(|s| s.color(theme().text_muted)),
        text(title).font_size(17.0).bold(),
        muted(hint).style(|s| s.max_width(420.0)),
        action,
    ))
    .align(Align::Center)
    .style(|s| s.gap(10.0).padding_xy(16.0, 32.0))
}

/// The box of a modal dialog (for [`modal`](crate::modal)): a title, a body and a footer row of
/// buttons. The box is as wide as the window allows (up to 520 px); the body scrolls when it is
/// taller than half the window. In a [compact](is_compact) window the footer sits next to the
/// title, where the on-screen keyboard cannot cover it.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let (open, name) = (signal(false), signal(String::new()));
/// # let (close, save) = (|| {}, || {});
/// modal(open, move || dialog_card(
///     "Rename",
///     text_input(name),
///     row((button("Cancel").on_click(close), button("Save").primary().on_click(save))),
/// ))
/// # }; }
/// ```
pub fn dialog_card(title: impl IntoText, body: impl View, footer: impl View) -> impl View {
    let window = crate::use_window().size();
    let width = (window.width - 32.0).clamp(280.0, 520.0);
    let body = scroll(body).max_height((window.height * 0.5).max(160.0));
    let title = text(title).font_size(19.0).bold();
    let content = if window.width < COMPACT_WIDTH {
        column((
            row((title.ellipsis().flex_equal(1.0), footer))
                .align(Align::Center)
                .style(|s| s.gap(8.0)),
            body,
        ))
        .style(|s| s.fill_width().gap(16.0))
        .into_any()
    } else {
        column((title, body, row((spacer(), footer)).style(|s| s.gap(8.0))))
            .style(|s| s.fill_width().gap(16.0))
            .into_any()
    };
    card(content).style(move |s| s.width(width).padding(20.0))
}

// --- MARK: Control flow

/// Shows `build(value)` while `source` yields `Some(value)`, nothing while it yields `None`
/// (`show` for an `Option`).
pub fn show_some<T, V>(
    source: impl Fn() -> Option<T> + 'static,
    build: impl Fn(T) -> V + 'static,
) -> impl View
where
    T: PartialEq + Clone + 'static,
    V: View,
{
    dynamic(source, move |value| match value {
        Some(value) => build(value).into_any(),
        None => empty().into_any(),
    })
}
