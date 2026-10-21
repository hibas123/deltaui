// Copyright 2018 the Xilem Authors and the Druid Authors
// SPDX-License-Identifier: Apache-2.0

use std::any::TypeId;

use accesskit::{Node, Role};
use tracing::{Span, trace_span};

use crate::TextAlign;
use crate::core::{
    AccessCtx, ArcStr, ChildrenIds, EventCtx, LayoutCtx, MeasureCtx, NewWidget, NoAction, PaintCtx,
    PointerButton, PointerButtonEvent, PointerEvent, PointerScrollEvent, PrePaintProps, PropertiesMut, PropertiesRef,
    RegisterCtx, TextEvent, Update, UpdateCtx, UsesProperty, Widget, WidgetId, WidgetMut,
    WidgetPod, paint_accent_bar, paint_background, paint_border, paint_box_shadow,
};
use crate::dpi::PhysicalPosition;
use crate::imaging::Painter;
use crate::kurbo::{Axis, Point, Size};
use crate::layout::{AsUnit, LayoutSize, LenDef, LenReq, Length, SizeDef};
use crate::properties::{CaretColor, ContentColor, LineBreaking, PlaceholderColor, SelectionColor};
use crate::widgets::{Label, ScrollBar, TextArea};

/// The text input widget displays text which can be edited by the user,
/// inside a surrounding box.
///
/// This currently does not support newlines entered by the user,
/// although pre-existing newlines are handled correctly.
///
/// This widget itself does not emit any actions.
/// However, the child widget will do so, as it is user editable.
/// The ID of the child can be accessed using [`area_pod`](Self::area_pod).
///
/// At runtime, most properties of the text will be set using [`text_mut`](Self::text_mut).
/// This is because `TextInput` largely serves as a wrapper around a [`TextArea`].
///
/// # Classes
///
/// When the window is not focused, this widget will have the `#unfocused` [class].
///
/// [class]: masonry_core::doc::masonry_concepts#classes
pub struct TextInput {
    text: WidgetPod<TextArea<true>>,

    // TODO: We want placeholder to match wordwrap property of main text.
    // TODO: We want placeholder to clip even when wordwrap is enabled.
    placeholder: WidgetPod<Label>,
    placeholder_text: ArcStr,

    /// The text alignment for both the text area and placeholder.
    text_alignment: TextAlign,

    /// Whether to clip the contained text.
    clip: bool,

    /// PATCH (deltaui): the part of the text shown, when it is larger than the input.
    viewport: Point,
    /// PATCH (deltaui): the text area's size at the last layout.
    content_size: Size,
    /// PATCH (deltaui): a vertical scroll bar, shown while the text is taller than the input.
    scrollbar: WidgetPod<ScrollBar>,
}

// --- MARK: BUILDERS
impl TextInput {
    /// Creates a new `TextInput` with the given text.
    ///
    /// To use non-default text properties, use [`from_text_area`](Self::from_text_area) instead.
    pub fn new(text: &str) -> Self {
        Self::from_text_area(TextArea::new_editable(text).prepare())
    }

    /// Creates a new `TextInput` from a styled text area.
    pub fn from_text_area(text: NewWidget<TextArea<true>>) -> Self {
        Self {
            text: text.to_pod(),
            placeholder: Label::new("")
                .accessibility_hidden(true)
                .prepare()
                .with_props(LineBreaking::Clip)
                .to_pod(),
            placeholder_text: "".into(),
            text_alignment: TextAlign::default(),
            clip: false,
            viewport: Point::ORIGIN,
            content_size: Size::ZERO,
            scrollbar: NewWidget::new(ScrollBar::new(Axis::Vertical, 0.0, 0.0)).to_pod(),
        }
    }

    /// Sets the text alignment for both the input text and placeholder.
    pub fn with_text_alignment(mut self, text_alignment: TextAlign) -> Self {
        self.text_alignment = text_alignment;
        self
    }

    /// The text that will be displayed when this input is empty.
    ///
    /// To modify this on active text input, use [`set_placeholder`](Self::set_placeholder).
    pub fn with_placeholder(mut self, placeholder_text: impl Into<ArcStr>) -> Self {
        let placeholder_text = placeholder_text.into();
        let label = Label::new(placeholder_text.clone()).with_text_alignment(self.text_alignment);
        self.placeholder = label
            .accessibility_hidden(true)
            .prepare()
            .with_props(LineBreaking::Clip)
            .to_pod();
        self.placeholder_text = placeholder_text;
        self
    }

    /// Whether to clip the text to the drawn boundaries.
    ///
    /// If this is set to true, it is recommended, but not required, that this
    /// wraps a text area with [word wrapping](TextArea::with_word_wrap) enabled.
    ///
    /// To modify this on active text input, use [`set_clip`](Self::set_clip).
    pub fn with_clip(mut self, clip: bool) -> Self {
        self.clip = clip;
        self
    }
}

// --- MARK: METHODS
impl TextInput {
    /// PATCH (deltaui): takes over the position the user dragged the scroll bar to.
    fn sync_from_scrollbar(&mut self, ctx: &mut EventCtx<'_>) {
        let range = (self.content_size.height - ctx.content_box().height()).max(0.0);
        let (bar, _) = ctx.get_raw_mut(&mut self.scrollbar);
        if std::mem::take(&mut bar.moved) {
            self.viewport.y = (bar.cursor_progress * range).clamp(0.0, range);
            ctx.request_layout();
        }
    }

    /// Reads the underlying text area.
    ///
    /// Useful for getting its ID, as most actions from the text input will be sent by the child.
    pub fn area_pod(&self) -> &WidgetPod<TextArea<true>> {
        &self.text
    }
}

// --- MARK: WIDGETMUT
impl TextInput {
    /// Edits the underlying text area.
    ///
    /// Used to modify most properties of the text.
    pub fn text_mut<'t>(this: &'t mut WidgetMut<'_, Self>) -> WidgetMut<'t, TextArea<true>> {
        this.ctx.get_mut(&mut this.widget.text)
    }

    /// Edits the child label representing the placeholder text.
    pub fn placeholder_mut<'t>(this: &'t mut WidgetMut<'_, Self>) -> WidgetMut<'t, Label> {
        this.ctx.get_mut(&mut this.widget.placeholder)
    }

    /// The text that will be displayed when this input is empty.
    ///
    /// The runtime equivalent of [`with_placeholder`](Self::with_placeholder).
    pub fn set_placeholder(this: &mut WidgetMut<'_, Self>, placeholder_text: impl Into<ArcStr>) {
        let placeholder_text = placeholder_text.into();
        this.widget.placeholder_text = placeholder_text.clone();
        Label::set_text(&mut Self::placeholder_mut(this), placeholder_text.clone());
        TextArea::set_placeholder(&mut Self::text_mut(this), placeholder_text);
    }

    /// Whether to clip the text to the drawn boundaries.
    ///
    /// If this is set to true, it is recommended, but not required, that this
    /// wraps a text area with [word wrapping](TextArea::set_word_wrap) enabled.
    ///
    /// The runtime equivalent of [`with_clip`](Self::with_clip).
    pub fn set_clip(this: &mut WidgetMut<'_, Self>, clip: bool) {
        this.widget.clip = clip;
        this.ctx.request_layout();
    }

    /// Sets the text alignment for both the input text and placeholder.
    pub fn set_text_alignment(this: &mut WidgetMut<'_, Self>, text_alignment: TextAlign) {
        this.widget.text_alignment = text_alignment;
        TextArea::set_text_alignment(&mut Self::text_mut(this), text_alignment);
        Label::set_text_alignment(&mut Self::placeholder_mut(this), text_alignment);
    }
}

impl UsesProperty<CaretColor> for TextInput {}
impl UsesProperty<PlaceholderColor> for TextInput {}
impl UsesProperty<SelectionColor> for TextInput {}

// --- MARK: IMPL WIDGET
impl Widget for TextInput {
    type Action = NoAction;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _props: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        match event {
            PointerEvent::Down(PointerButtonEvent {
                button: None | Some(PointerButton::Primary),
                ..
            }) => {
                // If the user clicks the padding area around the text,
                // we still want to focus the text area.
                ctx.set_focus(self.text.id());
                self.sync_from_scrollbar(ctx);
            }
            // PATCH (deltaui): dragging the scroll bar scrolls the text.
            PointerEvent::Move(_) | PointerEvent::Up(..) => {
                self.sync_from_scrollbar(ctx);
            }
            // PATCH (deltaui): the mouse wheel scrolls text taller than the input.
            PointerEvent::Scroll(PointerScrollEvent { delta, .. }) => {
                let size = ctx.content_box().size();
                let max_y = (self.content_size.height - size.height).max(0.0);
                if max_y <= 0.0 {
                    return;
                }
                let scale = ctx.scale_factor();
                let line = PhysicalPosition {
                    x: 40.0 * scale,
                    y: 40.0 * scale,
                };
                let page = PhysicalPosition {
                    x: size.width * scale,
                    y: size.height * scale,
                };
                let pixels = delta.to_pixel_delta(line, page).to_logical::<f64>(scale);
                let y = (self.viewport.y - pixels.y).clamp(0.0, max_y);
                if (y - self.viewport.y).abs() > f64::EPSILON {
                    self.viewport.y = y;
                    ctx.request_layout();
                    ctx.set_handled();
                }
            }
            _ => {}
        }
    }

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _props: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        match event {
            TextEvent::WindowFocusChange(focused) => {
                if *focused {
                    ctx.remove_class("#unfocused");
                } else {
                    ctx.add_class("#unfocused");
                }
            }
            _ => {}
        }
    }

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.text);
        ctx.register_child(&mut self.placeholder);
        ctx.register_child(&mut self.scrollbar);
    }

    fn property_changed(&mut self, ctx: &mut UpdateCtx<'_>, property_type: TypeId) {
        // FIXME - Find more elegant way to propagate property to child.
        if property_type == TypeId::of::<CaretColor>() {
            ctx.mutate_self_later(|mut input| {
                let mut input = input.downcast::<Self>();
                let color = *input.get_prop::<CaretColor>();
                let mut text_area = Self::text_mut(&mut input);
                text_area.insert_prop(color);
            });
        } else if property_type == TypeId::of::<SelectionColor>() {
            ctx.mutate_self_later(|mut input| {
                let mut input = input.downcast::<Self>();
                let color = *input.get_prop::<SelectionColor>();
                let mut text_area = Self::text_mut(&mut input);
                text_area.insert_prop(color);
            });
        } else if property_type == TypeId::of::<PlaceholderColor>() {
            ctx.mutate_self_later(|mut input| {
                let mut input = input.downcast::<Self>();
                let color = input.get_prop::<PlaceholderColor>().color;
                let mut label = Self::placeholder_mut(&mut input);
                label.insert_prop(ContentColor::new(color));
            });
        }
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _props: &mut PropertiesMut<'_>, event: &Update) {
        match event {
            Update::WidgetAdded => {
                // FIXME - Find more elegant way to propagate property to child.
                ctx.mutate_self_later(|mut input| {
                    let mut input = input.downcast::<Self>();
                    let color = *input.get_prop::<CaretColor>();
                    let mut text_area = Self::text_mut(&mut input);
                    text_area.insert_prop(color);
                });
                ctx.mutate_self_later(|mut input| {
                    let mut input = input.downcast::<Self>();
                    let color = *input.get_prop::<SelectionColor>();
                    let mut text_area = Self::text_mut(&mut input);
                    text_area.insert_prop(color);
                });
                ctx.mutate_self_later(|mut input| {
                    let mut input = input.downcast::<Self>();
                    let color = input.get_prop::<PlaceholderColor>().color;
                    let mut label = Self::placeholder_mut(&mut input);
                    label.insert_prop(ContentColor::new(color));
                });
                ctx.mutate_self_later(|mut input| {
                    let mut input = input.downcast::<Self>();
                    let placeholder_text = input.widget.placeholder_text.clone();
                    TextArea::set_placeholder(&mut Self::text_mut(&mut input), placeholder_text);
                });
            }
            // We check for `ChildFocusChanged` instead of `FocusChanged`
            // because the actual widget that receives focus is the child `TextArea`
            Update::ChildFocusChanged(_) => {
                ctx.request_pre_paint();
            }
            _ => {}
        }
    }

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _props: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        match len_req {
            LenReq::MaxContent | LenReq::MinContent => {
                let auto_length = len_req.into();
                let context_size = LayoutSize::maybe(axis.cross(), cross_length);

                ctx.compute_length(
                    &mut self.text,
                    auto_length,
                    context_size,
                    axis,
                    cross_length,
                )
            }
            // We always want to use all the offered space,
            // even on the block axis as we have multi-line display.
            LenReq::FitContent(space) => space,
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _props: &PropertiesRef<'_>, size: Size) {
        // PATCH (deltaui): the text may be larger than the input. Wrapped text takes the
        // input's width and as much height as it needs; text without wrapping takes its
        // natural width. The input then shows a window onto it that follows the caret.
        let wraps = ctx.get_raw(&mut self.text).0.wraps_words();
        let content_size = if wraps {
            let natural = ctx.compute_size(
                &mut self.text,
                SizeDef::new(LenDef::Fixed(size.width.px()), LenDef::MaxContent),
                size.into(),
            );
            Size::new(size.width, natural.height.max(size.height))
        } else {
            ctx.compute_size(&mut self.text, SizeDef::MAX, size.into())
                .max(size)
        };
        ctx.run_layout(&mut self.text, content_size);
        self.content_size = content_size;

        let max = (content_size - size).max(Size::ZERO);
        let mut viewport = self.viewport;
        {
            let (area, _) = ctx.get_raw_mut(&mut self.text);
            if std::mem::take(&mut area.caret_dirty) {
                let caret = area.caret_rect();
                if caret.x1 > viewport.x + size.width {
                    viewport.x = caret.x1 - size.width;
                } else if caret.x0 < viewport.x {
                    viewport.x = caret.x0;
                }
                if caret.y1 > viewport.y + size.height {
                    viewport.y = caret.y1 - size.height;
                } else if caret.y0 < viewport.y {
                    viewport.y = caret.y0;
                }
            }
        }
        self.viewport = Point::new(viewport.x.clamp(0.0, max.width), viewport.y.clamp(0.0, max.height));

        let child_origin = Point::new(-self.viewport.x, -self.viewport.y);
        ctx.place_child(&mut self.text, child_origin);

        ctx.derive_baselines(&self.text);

        let text_is_empty = ctx.get_raw(&mut self.text).0.is_empty();
        ctx.set_stashed(&mut self.placeholder, !text_is_empty);
        if text_is_empty {
            ctx.run_layout(&mut self.placeholder, size);
            ctx.place_child(&mut self.placeholder, Point::ORIGIN);
        }

        // PATCH (deltaui): the scroll bar, on top of the text at the right edge.
        let overflow = max.height > 0.5;
        ctx.set_stashed(&mut self.scrollbar, !overflow);
        if overflow {
            {
                let (bar, mut bar_ctx) = ctx.get_raw_mut(&mut self.scrollbar);
                bar.portal_size = size.height;
                bar.content_size = content_size.height;
                bar.cursor_progress = self.viewport.y / max.height;
                bar_ctx.request_render();
            }
            let bar_size = ctx.compute_size(&mut self.scrollbar, SizeDef::fit(size), size.into());
            ctx.run_layout(&mut self.scrollbar, bar_size);
            ctx.place_child(
                &mut self.scrollbar,
                Point::new(size.width - bar_size.width, 0.0),
            );
        }

        // PATCH (deltaui): always clip, text can be larger than the input.
        let _ = self.clip;
        ctx.set_clip_path(size.to_rect());
    }

    fn pre_paint(
        &mut self,
        ctx: &mut PaintCtx<'_>,
        props: &PropertiesRef<'_>,
        painter: &mut Painter<'_>,
    ) {
        let bbox = ctx.border_box();
        let cache = ctx.property_cache();
        let p = PrePaintProps::fetch(props, cache);

        paint_box_shadow(painter, bbox, p.box_shadow, p.corner_radius);
        paint_background(painter, bbox, p.background, p.border_width, p.corner_radius);
        paint_border(
            painter,
            bbox,
            p.border_color,
            p.border_width,
            p.corner_radius,
        );
        paint_accent_bar(painter, bbox, p.accent_bar, p.corner_radius);
    }

    fn paint(
        &mut self,
        _ctx: &mut PaintCtx<'_>,
        _props: &PropertiesRef<'_>,
        _painter: &mut Painter<'_>,
    ) {
    }

    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(
        &mut self,
        _ctx: &mut AccessCtx<'_>,
        _props: &PropertiesRef<'_>,
        _node: &mut Node,
    ) {
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.text.id(), self.placeholder.id(), self.scrollbar.id()])
    }

    fn make_trace_span(&self, id: WidgetId) -> Span {
        trace_span!("TextInput", id = id.trace())
    }

    fn get_debug_text(&self) -> Option<String> {
        self.clip.then(|| "(clip)".into())
    }
}

// --- MARK: TESTS
// TODO - Add more tests
#[cfg(test)]
mod tests {
    use masonry_testing::TestHarnessParams;

    use super::*;
    use crate::core::{StyleProperty, TextEvent};
    use crate::dpi::PhysicalSize;
    use crate::testing::{TestHarness, assert_render_snapshot};
    use crate::theme::test_property_set;
    use crate::widgets::TextArea;

    const HARNESS_PARAMS: TestHarnessParams = {
        let mut params = TestHarnessParams::DEFAULT;
        params.window_size = PhysicalSize::new(150, 40);
        params.root_padding = 15;
        params
    };

    #[test]
    fn text_input_outline() {
        let text_input = NewWidget::new(TextInput::from_text_area(
            TextArea::new_editable("TextInput contents")
                .with_style(StyleProperty::FontSize(14.0))
                .prepare(),
        ));
        let mut harness = TestHarness::create_with(test_property_set(), text_input, HARNESS_PARAMS);

        assert_render_snapshot!(harness, "text_input_outline");

        let mut text_area_id = None;
        harness.edit_root_widget(|mut text_input| {
            let mut text_input = TextInput::text_mut(&mut text_input);
            text_area_id = Some(text_input.ctx.widget_id());

            TextArea::select_text(&mut text_input, "contents");
        });
        harness.focus_on(text_area_id);

        assert_render_snapshot!(harness, "text_input_selection");

        harness.process_text_event(TextEvent::WindowFocusChange(false));

        assert_render_snapshot!(harness, "text_input_selection_unfocused");

        harness.process_text_event(TextEvent::WindowFocusChange(true));
        harness.animate_ms(500 + 1);

        assert_render_snapshot!(harness, "text_input_cursor_blink");
    }

    #[test]
    fn placeholder() {
        let text_input = NewWidget::new(
            TextInput::from_text_area(
                TextArea::new_editable("")
                    .with_style(StyleProperty::FontSize(14.0))
                    .prepare(),
            )
            .with_placeholder("HELLO WORLD"),
        );

        let mut harness = TestHarness::create_with(test_property_set(), text_input, HARNESS_PARAMS);

        assert_render_snapshot!(harness, "text_input_placeholder");
    }

    #[test]
    fn placeholder_is_exposed_on_text_area_accessibility_node() {
        let text_input = NewWidget::new(TextInput::new("").with_placeholder("Search"));
        let text_area_id = text_input.widget.area_pod().id();
        let placeholder_id = text_input.widget.placeholder.id();
        let mut harness = TestHarness::create_with(test_property_set(), text_input, HARNESS_PARAMS);

        let text_input_node = harness.access_node(harness.root_id()).unwrap();
        assert_eq!(text_input_node.data().placeholder(), None);
        assert_eq!(text_input_node.child_ids().count(), 2);

        let placeholder_node = harness.access_node(placeholder_id).unwrap();
        assert!(placeholder_node.is_hidden());

        let text_area_node = harness.access_node(text_area_id).unwrap();
        assert_eq!(text_area_node.data().placeholder(), Some("Search"));

        harness.edit_root_widget(|mut text_input| {
            TextInput::set_placeholder(&mut text_input, "Filter");
        });
        let _ = harness.redraw();

        let text_area_node = harness.access_node(text_area_id).unwrap();
        assert_eq!(text_area_node.data().placeholder(), Some("Filter"));
    }

    #[test]
    fn text_input_clips() {
        let text_input = NewWidget::new(
            TextInput::from_text_area(
                TextArea::new_editable("TextInput contents which should be clipped")
                    .with_style(StyleProperty::FontSize(14.0))
                    .with_word_wrap(false)
                    .prepare(),
            )
            .with_clip(true),
        );
        let mut harness = TestHarness::create_with(test_property_set(), text_input, HARNESS_PARAMS);

        assert_render_snapshot!(harness, "text_input_clip");
    }
}
