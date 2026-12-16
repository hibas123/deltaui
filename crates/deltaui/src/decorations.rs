//! Window decorations drawn by deltaui: a title bar with the app's icon and title and the
//! minimize, maximize and close buttons, and borders to resize the window from, all in the
//! app's [`Theme`](crate::Theme). See [`App::custom_decorations`](crate::App::custom_decorations).

use std::rc::Rc;

use peniko::Color;

use crate::control::show;
use crate::theme::theme;
use crate::tree::{Cursor, with_tree};
use crate::view::{Element, View, ViewExt};
use crate::widgets::{container, cursor_area, row, svg_icon, text, zstack};
use crate::window::{ResizeEdge, WindowIcon, close_window, use_window, window_drag_area};
use crate::{Gestures, ImageSource, UnitPoint};

/// What the frame around a window's content shows.
pub(crate) struct Frame {
    pub(crate) title: Rc<dyn Fn() -> String>,
    pub(crate) icon: Option<WindowIcon>,
    pub(crate) resizable: bool,
}

/// Height of the title bar (logical px), as in Windows 11.
const BAR_HEIGHT: f64 = 32.0;
/// Width of a caption button.
const BUTTON_WIDTH: f64 = 46.0;
/// Width of the borders the window can be resized from, and the side of the corners.
const GRIP: f64 = 6.0;
const CORNER: f64 = 10.0;

const MINIMIZE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M0 5.5h10" stroke="black" stroke-width="1" fill="none"/></svg>"#;
const MAXIMIZE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M.5.5h9v9h-9z" stroke="black" stroke-width="1" fill="none"/></svg>"#;
const RESTORE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M2.5 2.5v-2h7v7h-2M.5 2.5h7v7h-7z" stroke="black" stroke-width="1" fill="none"/></svg>"#;
const CLOSE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M0 0l10 10M10 0L0 10" stroke="black" stroke-width="1" fill="none"/></svg>"#;

/// Puts `content` below a title bar and inside borders the window can be resized from.
pub(crate) fn frame(frame: Frame, content: Element) -> Element {
    let win = use_window();
    let Frame {
        title,
        icon,
        resizable,
    } = frame;

    let bar = row((
        window_drag_area(row((
            icon.map(app_icon),
            text(move || title()).style(move |s| {
                let t = theme();
                s.color(if win.is_focused() {
                    t.text
                } else {
                    t.text_disabled
                })
                .fill_width()
            }),
        )))
        .style(|s| s.padding_each(0.0, 0.0, 0.0, 12.0))
        .flex(1.0),
        caption_button(MINIMIZE, "Minimize", false, move || win.minimize()),
        show(
            move || resizable,
            move || {
                show(
                    move || !win.is_maximized(),
                    move || {
                        caption_button(MAXIMIZE, "Maximize", false, move || win.set_maximized(true))
                    },
                )
                .into_any()
            },
        ),
        show(
            move || resizable && win.is_maximized(),
            move || caption_button(RESTORE, "Restore", false, move || win.set_maximized(false)),
        ),
        caption_button(CLOSE, "Close", true, close_window),
    ))
    .style(|s| {
        s.fill_width()
            .height(BAR_HEIGHT)
            .background(theme().surface)
    });

    // The frame stays usable under a modal layer's scrim.
    let bar = bar.build();
    with_tree(|t| t.set_chrome(bar.id));
    let body =
        crate::widgets::column((bar, content.flex(1.0))).style(|s| s.fill_width().fill_height());

    // Borders and corners to resize from: not while maximized or fullscreen.
    let grips = show(
        move || resizable && !win.is_maximized() && !win.is_fullscreen(),
        || {
            zstack((
                grip(ResizeEdge::Top, Cursor::ResizeV),
                grip(ResizeEdge::Bottom, Cursor::ResizeV),
                grip(ResizeEdge::Left, Cursor::ResizeH),
                grip(ResizeEdge::Right, Cursor::ResizeH),
                grip(ResizeEdge::TopLeft, Cursor::ResizeNwse),
                grip(ResizeEdge::TopRight, Cursor::ResizeNesw),
                grip(ResizeEdge::BottomLeft, Cursor::ResizeNesw),
                grip(ResizeEdge::BottomRight, Cursor::ResizeNwse),
            ))
            .style(|s| s.fill_width().fill_height())
        },
    );

    let grips = grips.build();
    with_tree(|t| t.set_chrome(grips.id));
    zstack((body, grips))
        .style(move |s| {
            let t = theme();
            let edge = !win.is_maximized() && !win.is_fullscreen();
            s.fill_width()
                .fill_height()
                .border(if edge { 1.0 } else { 0.0 }, t.border)
        })
        .build()
}

fn app_icon(icon: WindowIcon) -> impl View {
    let source = ImageSource::from_rgba8(icon.width, icon.height, icon.rgba.to_vec());
    crate::widgets::image(move || source.clone())
        .style(|s| s.size(16.0, 16.0).margin_each(0.0, 8.0, 0.0, 0.0))
}

/// One of the minimize, maximize and close buttons.
fn caption_button(
    glyph: &'static str,
    name: &'static str,
    close: bool,
    on_tap: impl FnMut() + 'static,
) -> Gestures<impl View> {
    let mut on_tap = on_tap;
    container(svg_icon(glyph).style(|s| s.size(10.0, 10.0)))
        .style(move |s| {
            let t = theme();
            let (hover, on_hover) = if close {
                (t.danger, t.on_accent)
            } else {
                (t.control_hover, t.text)
            };
            s.width(BUTTON_WIDTH)
                .height(BAR_HEIGHT)
                .padding_xy((BUTTON_WIDTH - 10.0) / 2.0, (BAR_HEIGHT - 10.0) / 2.0)
                .background(Color::TRANSPARENT)
                .color(t.text)
                .when_hovered(move |s| s.background(hover).color(on_hover))
                .when_pressed(move |s| {
                    s.background(if close { t.danger } else { t.control_active })
                        .color(on_hover)
                })
        })
        .accessible_name(name)
        .on_tap(move |_| on_tap())
}

/// An invisible strip along a border or a corner that resizes the window when pressed.
fn grip(edge: ResizeEdge, cursor: Cursor) -> impl View {
    let win = use_window();
    let (align, width, height) = match edge {
        ResizeEdge::Top => (UnitPoint::TOP, None, Some(GRIP)),
        ResizeEdge::Bottom => (UnitPoint::BOTTOM, None, Some(GRIP)),
        ResizeEdge::Left => (UnitPoint::LEFT, Some(GRIP), None),
        ResizeEdge::Right => (UnitPoint::RIGHT, Some(GRIP), None),
        ResizeEdge::TopLeft => (UnitPoint::TOP_LEFT, Some(CORNER), Some(CORNER)),
        ResizeEdge::TopRight => (UnitPoint::TOP_RIGHT, Some(CORNER), Some(CORNER)),
        ResizeEdge::BottomLeft => (UnitPoint::BOTTOM_LEFT, Some(CORNER), Some(CORNER)),
        ResizeEdge::BottomRight => (UnitPoint::BOTTOM_RIGHT, Some(CORNER), Some(CORNER)),
    };
    let area = cursor_area(cursor).style(move |s| {
        let s = match width {
            Some(w) => s.width(w),
            None => s.fill_width(),
        };
        match height {
            Some(h) => s.height(h),
            None => s.fill_height(),
        }
    });
    Gestures::new(area)
        .on_press(move |_| win.start_resize(edge))
        .align_self(align)
}
