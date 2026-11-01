//! Range sliders, wrapping layouts, chips and tag inputs, breadcrumbs, pagination,
//! banners, accordions and step indicators.

use std::any::TypeId;
use std::rc::Rc;

use deltaui_reactive::{Signal, StoredValue};
use masonry::accesskit::{Action, Node, Role};
use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{
    AccessCtx, AccessEvent, ChildrenIds, EventCtx, LayoutCtx, MeasureCtx, NewWidget, PaintCtx,
    PointerButtonEvent, PointerEvent, PointerUpdate, PropertiesMut, PropertiesRef, RegisterCtx,
    TextEvent, Update, UpdateCtx, Widget, WidgetMut, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Rect, Size};
use masonry::layout::{LenReq, Length, SizeDef};

use crate::bridge::{self, LazyId, bind_widget};
use crate::theme::theme;
use crate::view::{AnyView, Element, IntoText, View, ViewExt, ViewSeq};
use crate::widgets::menu::{MenuAnchor, menu, menu_layer};
use crate::widgets::{
    Icon, InteractAction, InteractFlags, InteractState, InteractWidget, button, column, container,
    icon, icon_sized, row, text, text_input,
};

// --- MARK: Range slider

/// Emitted by [`RangeSliderWidget`]: the new (low, high).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RangeChanged(pub f64, pub f64);

/// The widget behind [`range_slider`].
pub struct RangeSliderWidget {
    low: f64,
    high: f64,
    min: f64,
    max: f64,
    step: f64,
    /// The thumb arrow keys move (0: low, 1: high).
    active: usize,
    dragging: bool,
}

const THUMB: f64 = 8.0;

impl RangeSliderWidget {
    /// Moves the thumbs (from outside).
    pub fn set_values(this: &mut WidgetMut<'_, Self>, (low, high): (f64, f64)) {
        if (this.widget.low, this.widget.high) != (low, high) {
            this.widget.low = low;
            this.widget.high = high;
            this.ctx.request_render();
        }
    }

    fn snap(&self, v: f64) -> f64 {
        let v = v.clamp(self.min, self.max);
        if self.step > 0.0 {
            (((v - self.min) / self.step).round() * self.step + self.min).clamp(self.min, self.max)
        } else {
            v
        }
    }

    fn x_of(&self, v: f64, width: f64) -> f64 {
        let span = (self.max - self.min).max(f64::EPSILON);
        THUMB + (v - self.min) / span * (width - 2.0 * THUMB)
    }

    fn value_at(&self, x: f64, width: f64) -> f64 {
        let t = ((x - THUMB) / (width - 2.0 * THUMB).max(1.0)).clamp(0.0, 1.0);
        self.snap(self.min + t * (self.max - self.min))
    }

    fn set_active(&mut self, ctx: &mut EventCtx<'_>, v: f64) {
        let v = self.snap(v);
        if self.active == 0 {
            self.low = v.min(self.high);
        } else {
            self.high = v.max(self.low);
        }
        ctx.submit_action::<RangeChanged>(RangeChanged(self.low, self.high));
        ctx.request_render();
    }
}

impl Widget for RangeSliderWidget {
    type Action = RangeChanged;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        let width = ctx.content_box().width();
        match event {
            PointerEvent::Down(PointerButtonEvent { state, .. }) => {
                let x = ctx.local_position(state.position).x;
                // The nearer thumb (the high one if they overlap and we're right of it).
                let (dl, dh) = (
                    (x - self.x_of(self.low, width)).abs(),
                    (x - self.x_of(self.high, width)).abs(),
                );
                self.active = if dh < dl || (dh == dl && x > self.x_of(self.high, width)) {
                    1
                } else {
                    0
                };
                self.dragging = true;
                ctx.capture_pointer();
                ctx.request_focus();
                let v = self.value_at(x, width);
                self.set_active(ctx, v);
                // The drag belongs to the slider, not to a scrolling container around it.
                ctx.set_handled();
            }
            PointerEvent::Move(PointerUpdate { current, .. }) if self.dragging => {
                let x = ctx.local_position(current.position).x;
                let v = self.value_at(x, width);
                self.set_active(ctx, v);
                ctx.set_handled();
            }
            PointerEvent::Up(_) | PointerEvent::Cancel(_) => self.dragging = false,
            _ => {}
        }
    }

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        let TextEvent::Keyboard(key) = event else {
            return;
        };
        if key.state != KeyState::Down {
            return;
        }
        let step = if self.step > 0.0 {
            self.step
        } else {
            (self.max - self.min) / 100.0
        };
        let current = if self.active == 0 {
            self.low
        } else {
            self.high
        };
        let v = match &key.key {
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => current - step,
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => current + step,
            Key::Named(NamedKey::PageDown) => current - step * 10.0,
            Key::Named(NamedKey::PageUp) => current + step * 10.0,
            Key::Named(NamedKey::Home) => self.min,
            Key::Named(NamedKey::End) => self.max,
            // Space switches between the thumbs.
            Key::Character(c) if c == " " => {
                self.active = 1 - self.active;
                ctx.request_render();
                ctx.set_handled();
                return;
            }
            _ => return,
        };
        self.set_active(ctx, v);
        ctx.set_handled();
    }

    fn on_access_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &AccessEvent,
    ) {
        let step = if self.step > 0.0 {
            self.step
        } else {
            (self.max - self.min) / 100.0
        };
        let current = if self.active == 0 {
            self.low
        } else {
            self.high
        };
        match event.action {
            Action::Increment => self.set_active(ctx, current + step),
            Action::Decrement => self.set_active(ctx, current - step),
            _ => {}
        }
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, event: &Update) {
        if matches!(event, Update::FocusChanged(_) | Update::HoveredChanged(_)) {
            ctx.request_render();
        }
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn property_changed(&mut self, _: &mut UpdateCtx<'_>, _: TypeId) {}

    fn measure(
        &mut self,
        _: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        _: Option<Length>,
    ) -> Length {
        match axis {
            Axis::Horizontal => match len_req {
                LenReq::FitContent(space) => space.min(Length::px(240.0)),
                _ => Length::px(240.0),
            },
            Axis::Vertical => Length::px(THUMB * 2.0 + 8.0),
        }
    }

    fn layout(&mut self, _: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, _: Size) {}

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        let t = theme();
        let bounds = ctx.content_box();
        let (w, y) = (bounds.width(), bounds.center().y);
        let (xl, xh) = (self.x_of(self.low, w), self.x_of(self.high, w));
        let track = |x0: f64, x1: f64| Rect::new(x0, y - 2.0, x1, y + 2.0).to_rounded_rect(2.0);
        painter
            .fill(track(THUMB, w - THUMB), t.control_active)
            .draw();
        painter.fill(track(xl, xh), t.accent).draw();
        let focused = ctx.is_focus_target();
        // The knobs take the pill radius of the theme (a circle unless it squares its pills),
        // and are filled like the knob of the plain slider.
        let corner = t.radius_pill().min(THUMB);
        let knob = |x: f64, grow: f64| {
            let r = THUMB + grow;
            Rect::new(x - r, y - r, x + r, y + r).to_rounded_rect((corner + grow).max(0.0))
        };
        for (i, x) in [xl, xh].into_iter().enumerate() {
            painter.fill(knob(x, 0.0), t.accent).draw();
            painter.fill(knob(x, -3.0), t.on_accent).draw();
            if focused && i == self.active {
                let ring = masonry::kurbo::Stroke::new(2.0);
                painter.stroke(knob(x, 2.5), &ring, t.focus).draw();
            }
        }
    }

    fn accessibility_role(&self) -> Role {
        Role::Slider
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        node.set_min_numeric_value(self.min);
        node.set_max_numeric_value(self.max);
        node.set_numeric_value(if self.active == 0 {
            self.low
        } else {
            self.high
        });
        node.set_value(format!("{} – {}", self.low, self.high));
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[])
    }
}

/// A slider with two thumbs choosing a range (`low` ≤ `high`) within `range`. Drag the
/// nearer thumb; arrow keys move the active thumb, Space switches thumbs.
///
/// ```ignore
/// ui! {
///     range_slider(low, high, 0.0..=100.0, step: 5.0)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// range_slider(low, high, 0.0..=100.0).step(5.0)
/// ```
pub fn range_slider(
    low: Signal<f64>,
    high: Signal<f64>,
    range: std::ops::RangeInclusive<f64>,
) -> RangeSliderView {
    RangeSliderView {
        low,
        high,
        range,
        step: 0.0,
    }
}

/// A range slider; see [`range_slider`].
pub struct RangeSliderView {
    low: Signal<f64>,
    high: Signal<f64>,
    range: std::ops::RangeInclusive<f64>,
    step: f64,
}

impl RangeSliderView {
    /// Values snap to multiples of `step` (from the range's start).
    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }
}

impl View for RangeSliderView {
    fn build(self) -> Element {
        let (low, high) = (self.low, self.high);
        let id = LazyId::new();
        let (initial_low, initial_high) = bind_widget::<RangeSliderWidget, _>(
            &id,
            move || (low.get(), high.get()),
            RangeSliderWidget::set_values,
        );
        let widget = NewWidget::new(RangeSliderWidget {
            low: initial_low,
            high: initial_high,
            min: *self.range.start(),
            max: *self.range.end(),
            step: self.step,
            active: 0,
            dragging: false,
        });
        id.set(widget.id());
        bridge::on_typed_action::<RangeChanged>(widget.id(), move |RangeChanged(l, h)| {
            deltaui_reactive::batch(|| {
                low.set_if_changed(*l);
                high.set_if_changed(*h);
            })
        });
        Element::new(widget)
    }
}

// --- MARK: Wrap

/// Children laid out in rows that wrap onto new lines when space runs out.
///
/// ```ignore
/// ui! {
///     wrap(gap: 6.0) { chip("Rust"), chip("Wasm"), chip("GPU") }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// wrap((chip("Rust"), chip("Wasm"), chip("GPU"))).gap(6.0)
/// ```
pub fn wrap<C: ViewSeq>(children: C) -> WrapView<C> {
    WrapView { children, gap: 6.0 }
}

/// A wrapping layout; see [`wrap`].
pub struct WrapView<C> {
    children: C,
    gap: f64,
}

impl<C> WrapView<C> {
    /// Space between items and lines (default 6).
    pub fn gap(mut self, gap: f64) -> Self {
        self.gap = gap;
        self
    }
}

impl<C: ViewSeq> View for WrapView<C> {
    fn build(self) -> Element {
        let mut built = Vec::new();
        self.children.build_seq(&mut built);
        Element::new(NewWidget::new(WrapWidget {
            children: built
                .into_iter()
                .filter(|e| !e.absent)
                .map(|e| e.widget.to_pod())
                .collect(),
            gap: self.gap,
        }))
    }
}

struct WrapWidget {
    children: Vec<WidgetPod<dyn Widget>>,
    gap: f64,
}

impl WrapWidget {
    /// Child sizes and positions for `width`, and the total height.
    fn arrange(&mut self, sizes: &[Size], width: f64) -> (Vec<Point>, f64, f64) {
        let mut points = Vec::with_capacity(sizes.len());
        let (mut x, mut y, mut line_height, mut widest) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for size in sizes {
            if x > 0.0 && x + size.width > width {
                y += line_height + self.gap;
                x = 0.0;
                line_height = 0.0;
            }
            points.push(Point::new(x, y));
            x += size.width + self.gap;
            widest = widest.max(x - self.gap);
            line_height = line_height.max(size.height);
        }
        (points, y + line_height, widest)
    }
}

impl Widget for WrapWidget {
    type Action = ();

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        for child in &mut self.children {
            ctx.register_child(child);
        }
    }

    fn property_changed(&mut self, _: &mut UpdateCtx<'_>, _: TypeId) {}

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let none = masonry::layout::LayoutSize::NONE;
        // A child wider than the line is shrunk to it (its text wraps).
        let available = match axis {
            Axis::Horizontal => match len_req {
                LenReq::FitContent(space) => space.get(),
                _ => f64::INFINITY,
            },
            Axis::Vertical => cross_length.map_or(f64::INFINITY, |l| l.get()),
        };
        let sizes: Vec<Size> = self
            .children
            .iter_mut()
            .map(|c| {
                let w = ctx
                    .compute_length(c, LenReq::MaxContent.into(), none, Axis::Horizontal, None)
                    .get()
                    .min(available);
                let h = ctx
                    .compute_length(
                        c,
                        LenReq::MaxContent.into(),
                        none,
                        Axis::Vertical,
                        Some(Length::px(w)),
                    )
                    .get();
                Size::new(w, h)
            })
            .collect();
        match axis {
            Axis::Horizontal => match len_req {
                LenReq::FitContent(space) => {
                    Length::px(self.arrange(&sizes, space.get()).2.min(space.get()))
                }
                // The widest child, as narrow as it can go.
                LenReq::MinContent => Length::px(
                    self.children
                        .iter_mut()
                        .map(|c| {
                            ctx.compute_length(
                                c,
                                LenReq::MinContent.into(),
                                none,
                                Axis::Horizontal,
                                None,
                            )
                            .get()
                        })
                        .fold(0.0, f64::max),
                ),
                LenReq::MaxContent => Length::px(self.arrange(&sizes, f64::INFINITY).2),
            },
            Axis::Vertical => Length::px(self.arrange(&sizes, available).1),
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        let sizes: Vec<Size> = self
            .children
            .iter_mut()
            .map(|c| {
                let preferred = ctx.compute_size(c, SizeDef::MAX, size.into());
                if preferred.width > size.width {
                    // Wider than the line: as wide as the line, as tall as its content then is
                    // (the same as `measure` worked out).
                    let none = masonry::layout::LayoutSize::NONE;
                    let height = ctx
                        .compute_length(
                            c,
                            LenReq::MaxContent.into(),
                            none,
                            Axis::Vertical,
                            Some(Length::px(size.width)),
                        )
                        .get();
                    Size::new(size.width, height)
                } else {
                    preferred
                }
            })
            .collect();
        let (points, _, _) = self.arrange(&sizes, size.width);
        for ((child, child_size), point) in self.children.iter_mut().zip(sizes).zip(points) {
            ctx.run_layout(child, child_size);
            ctx.place_child(child, point);
        }
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        self.children.iter().map(|c| c.id()).collect()
    }
}

// --- MARK: Chips and tags

/// A small pill: a label with an optional remove button, optionally clickable or selected.
///
/// ```ignore
/// ui! {
///     chip("Rust", on_remove: move || tags.update(|t| t.retain(|x| x != "Rust")))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// chip("Rust").on_remove(move || tags.update(|t| t.retain(|x| x != "Rust")))
/// ```
pub fn chip(label: impl IntoText) -> ChipView {
    ChipView {
        label: label.into_text(),
        on_click: None,
        on_remove: None,
        selected: None,
    }
}

/// A chip; see [`chip`].
pub struct ChipView {
    label: crate::view::TextSource,
    on_click: Option<Rc<dyn Fn()>>,
    on_remove: Option<Rc<dyn Fn()>>,
    selected: Option<Rc<dyn Fn() -> bool>>,
}

impl ChipView {
    /// Clickable (e.g. filter chips).
    pub fn on_click(mut self, f: impl Fn() + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }

    /// Shows a remove button.
    pub fn on_remove(mut self, f: impl Fn() + 'static) -> Self {
        self.on_remove = Some(Rc::new(f));
        self
    }

    /// Highlighted while `f` returns true (filter chips).
    pub fn selected(mut self, f: impl Fn() -> bool + 'static) -> Self {
        self.selected = Some(Rc::new(f));
        self
    }
}

impl View for ChipView {
    fn build(self) -> Element {
        let remove = self.on_remove.map(|f| {
            button(icon_sized(Icon::Close, 12.0))
                .on_click(move || f())
                .style(|s| {
                    s.padding(1.0)
                        .radius(999.0)
                        .background(masonry::peniko::Color::TRANSPARENT)
                        .border_color(masonry::peniko::Color::TRANSPARENT)
                        .hovered(|s| s.background(theme().control_active))
                })
                .label(crate::i18n::ui("remove"))
                .tooltip(crate::i18n::ui("remove"))
        });
        let selected = self.selected.clone();
        let content = row((
            selected.clone().map(|s| {
                crate::widgets::icon_dynamic(move || if s() { Icon::Check } else { Icon::None })
                    .style(|st| st.width(14.0))
            }),
            text(self.label),
            remove,
        ))
        .style(|s| s.gap(4.0))
        .build();
        let clickable = self.on_click.is_some();
        let widget = NewWidget::new(InteractWidget::new(
            content.widget,
            if clickable {
                Role::Button
            } else {
                Role::GenericContainer
            },
            InteractFlags {
                focusable: clickable,
                activate: clickable,
                ..InteractFlags::default()
            },
            InteractState::default(),
        ));
        if let Some(f) = self.on_click {
            bridge::on_typed_action::<InteractAction>(widget.id(), move |action| {
                if let InteractAction::Activate(_) = action {
                    f();
                }
            });
        }
        Element::new(widget)
            .style(move |s| {
                let t = theme();
                let on = selected.as_ref().is_some_and(|f| f());
                let s = s
                    .padding_xy(10.0, 3.0)
                    .radius(crate::theme::radius_pill())
                    .border(crate::theme::border_width(), t.border);
                let s = if on {
                    s.background(t.accent.with_alpha(0.25))
                } else {
                    s.background(t.control)
                };
                s.when(clickable, |s| s.hovered(|s| s.background(t.control_hover)))
                    .focused(|s| s.border_color(t.focus))
            })
            .build()
    }
}

/// A field for a list of tags: chips with remove buttons and an input; Enter or a comma
/// adds a tag, Backspace in the empty input removes the last one.
///
/// ```ignore
/// ui! {
///     tag_input(tags)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// tag_input(tags)
/// ```
pub fn tag_input(tags: Signal<Vec<String>>) -> Element {
    build_tag_input(tags, None)
}

/// Like [`tag_input`], with suggestions under the field while typing: `suggestions` gets the
/// text typed so far and returns what to offer (tags that are added already are left out).
/// Arrow keys and Enter or a click take one; Enter on typed text adds it as a new tag, so the
/// user isn't limited to the suggestions.
///
/// ```ignore
/// tag_input_with(tags, move |q| {
///     known.iter().filter(|k| k.contains(q)).cloned().collect()
/// })
/// ```
pub fn tag_input_with(
    tags: Signal<Vec<String>>,
    suggestions: impl Fn(&str) -> Vec<String> + 'static,
) -> Element {
    build_tag_input(tags, Some(Rc::new(suggestions)))
}

type TagSuggestions = Rc<dyn Fn(&str) -> Vec<String>>;

fn build_tag_input(
    tags: Signal<Vec<String>>,
    suggestions: Option<TagSuggestions>,
) -> Element {
    let draft = Signal::new(String::new());
    let add = move |text: &str| {
        let tag = text.trim().trim_end_matches(',').trim().to_string();
        if !tag.is_empty() && !tags.with_untracked(|t| t.contains(&tag)) {
            tags.update(|t| t.push(tag));
        }
        draft.set(String::new());
    };
    // A typed comma adds the tag right away.
    deltaui_reactive::Effect::new(move || {
        let text = draft.get();
        if text.contains(',') {
            deltaui_reactive::untrack(|| {
                for part in text.split(',') {
                    add(part);
                }
            });
        }
    });
    let chips = crate::control::dynamic(
        move || tags.get(),
        move |list: Vec<String>| {
            wrap(
                list.into_iter()
                    .map(|tag| {
                        let remove = tag.clone();
                        chip(tag)
                            .on_remove(move || tags.update(|t| t.retain(|x| *x != remove)))
                            .into_any()
                    })
                    .collect::<Vec<_>>(),
            )
            .into_any()
        },
    );
    let input: crate::view::AnyView = match suggestions {
        Some(suggest) => crate::widgets::combobox(draft, move |query| {
            let taken = tags.get_untracked();
            suggest(query)
                .into_iter()
                .filter(|s| !taken.contains(s))
                .collect()
        })
        .placeholder(crate::i18n::ui("add_tag"))
        .on_select(move |text| add(&text))
        .on_submit(move |text| add(&text))
        .bare()
        .into_any(),
        None => text_input(draft)
            .placeholder(crate::i18n::ui("add_tag"))
            .on_submit(move |text| add(&text))
            .style(|s| {
                s.fill_width()
                    .border(0.0, masonry::peniko::Color::TRANSPARENT)
                    .background(masonry::peniko::Color::TRANSPARENT)
            })
            .into_any(),
    };
    // Backspace in the empty input removes the last tag (the text field would swallow it).
    let focused = StoredValue::new(false);
    crate::shortcuts::capture_keys(move |key, modifiers| {
        if key == NamedKey::Backspace
            && modifiers.is_empty()
            && focused.get_value()
            && draft.with_untracked(String::is_empty)
            && tags.with_untracked(|t| !t.is_empty())
        {
            tags.update(|t| {
                t.pop();
            });
            return true;
        }
        false
    });
    let input = {
        let element = input.build();
        let wrapper = NewWidget::new(InteractWidget::new(
            element.widget,
            Role::GenericContainer,
            InteractFlags {
                watch: true,
                ..InteractFlags::default()
            },
            InteractState::default(),
        ));
        bridge::on_typed_action::<InteractAction>(wrapper.id(), move |action| {
            if let InteractAction::FocusWithin(f) = action {
                focused.update_value(|v| *v = *f);
            }
        });
        Element::new(wrapper).style(|s| s.fill_width())
    };
    column((chips, input))
        .style(|s| {
            let t = theme();
            s.gap(4.0)
                .padding(6.0)
                .rounded()
                .border(crate::theme::border_width(), t.border_input)
                .background(t.input_background)
                .fill_width()
        })
        .build()
}

// --- MARK: Breadcrumbs

/// A path of links (`Home › Projects › deltaui`); the last item is the current one. Long
/// paths collapse their middle into a "…" menu.
///
/// ```ignore
/// ui! {
///     breadcrumbs(move || path.get(), move |key| go_to(key))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// breadcrumbs(move || path.get(), move |key| go_to(key))
/// ```
pub fn breadcrumbs<K: Clone + 'static>(
    items: impl Fn() -> Vec<(K, String)> + 'static,
    on_select: impl Fn(K) + 'static,
) -> Element {
    let on_select: Rc<dyn Fn(K)> = Rc::new(on_select);
    let items = Rc::new(items);
    let labels = items.clone();
    crate::control::dynamic(
        move || labels().into_iter().map(|(_, l)| l).collect::<Vec<_>>(),
        {
            move |_labels| {
                let list = items();
                let count = list.len();
                // Keep the first and the last two; the rest goes into "…".
                let collapsed = count > 4;
                let mut parts: Vec<AnyView> = Vec::new();
                let separator = || {
                    icon(Icon::ChevronRight)
                        .style(|s| s.color(theme().text_muted))
                        .into_any()
                };
                for (index, (key, label)) in list.iter().cloned().enumerate() {
                    if collapsed && index > 0 && index < count - 2 {
                        if index == 1 {
                            let hidden: Vec<(K, String)> = list[1..count - 2].to_vec();
                            let on_select = on_select.clone();
                            parts.push(separator());
                            parts.push(ellipsis_menu(hidden, on_select));
                        }
                        continue;
                    }
                    if index > 0 {
                        parts.push(separator());
                    }
                    if index + 1 == count {
                        parts.push(text(label).bold().into_any());
                    } else {
                        let on_select = on_select.clone();
                        parts.push(
                            crate::widgets::link(label, move || on_select(key.clone())).into_any(),
                        );
                    }
                }
                let crumbs = row(parts).style(|s| s.gap(4.0)).build();
                Element::new(NewWidget::new(InteractWidget::new(
                    crumbs.widget,
                    Role::Navigation,
                    InteractFlags::default(),
                    InteractState {
                        label: Some(crate::i18n::ui("breadcrumbs").get()),
                        ..InteractState::default()
                    },
                )))
                .into_any()
            }
        },
    )
    .build()
}

fn ellipsis_menu<K: Clone + 'static>(
    hidden: Vec<(K, String)>,
    on_select: Rc<dyn Fn(K)>,
) -> AnyView {
    let open = Signal::new(false);
    let more = button("…")
        .on_click(move || open.update(|o| *o = !*o))
        .style(|s| {
            s.padding_xy(6.0, 0.0)
                .background(masonry::peniko::Color::TRANSPARENT)
                .border_color(masonry::peniko::Color::TRANSPARENT)
        })
        .build();
    let anchor = more.id();
    let hidden = Rc::new(hidden);
    menu_layer(
        open,
        Rc::new(std::cell::Cell::new(MenuAnchor::Below(anchor))),
        Rc::new(move || {
            hidden.iter().cloned().fold(menu(), |m, (key, label)| {
                let on_select = on_select.clone();
                m.item(label, move || on_select(key.clone()))
            })
        }),
        None,
        Rc::new(std::cell::Cell::new(false)),
    );
    more.into_any()
}

// --- MARK: Pagination

/// Page buttons for `page` (1-based) out of `page_count()`: previous/next and the pages
/// around the current one, with "…" gaps.
///
/// ```ignore
/// ui! {
///     pagination(page, move || total_pages.get())
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// pagination(page, move || total_pages.get())
/// ```
pub fn pagination(page: Signal<usize>, page_count: impl Fn() -> usize + 'static) -> Element {
    crate::control::dynamic(
        move || (page.get(), page_count()),
        move |(current, count)| {
            let count = count.max(1);
            let mut shown: Vec<usize> =
                vec![1, count, current.saturating_sub(1), current, current + 1]
                    .into_iter()
                    .filter(|p| *p >= 1 && *p <= count)
                    .collect();
            shown.sort_unstable();
            shown.dedup();
            let mut items: Vec<AnyView> = Vec::new();
            let nav = |label: Icon, target: Option<usize>, tip: crate::i18n::Tr| {
                let enabled = target.is_some();
                button(icon(label))
                    .label(tip.clone())
                    .on_click(move || {
                        if let Some(t) = target {
                            page.set(t);
                        }
                    })
                    .disabled(move || !enabled)
                    .style(|s| s.padding_xy(6.0, 4.0))
                    .tooltip(tip)
                    .into_any()
            };
            items.push(nav(
                Icon::ChevronLeft,
                (current > 1).then(|| current - 1),
                crate::i18n::ui("previous_page"),
            ));
            let mut last = 0;
            for p in shown {
                if p > last + 1 {
                    items.push(
                        text("…")
                            .style(|s| s.color(theme().text_muted).padding_xy(4.0, 0.0))
                            .into_any(),
                    );
                }
                last = p;
                let is_current = p == current;
                items.push(
                    button(p.to_string())
                        .on_click(move || page.set(p))
                        .style(move |s| {
                            let t = theme();
                            s.padding_xy(9.0, 4.0).when(is_current, |s| {
                                s.background(t.accent)
                                    .border_color(t.accent)
                                    .color(t.on_accent)
                            })
                        })
                        .into_any(),
                );
            }
            items.push(nav(
                Icon::ChevronRight,
                (current < count).then(|| current + 1),
                crate::i18n::ui("next_page"),
            ));
            wrap(items).gap(4.0).into_any()
        },
    )
    .build()
}

/// A "Load more" button that shows a spinner while `loading()` and hides once
/// `has_more()` is false.
///
/// ```ignore
/// ui! {
///     load_more(move || loading.get(), move || has_more.get(), load_next_page)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// load_more(move || loading.get(), move || has_more.get(), load_next_page)
/// ```
pub fn load_more(
    loading: impl Fn() -> bool + 'static,
    has_more: impl Fn() -> bool + 'static,
    on_load: impl Fn() + 'static,
) -> Element {
    let loading = Rc::new(loading);
    let on_load = Rc::new(on_load);
    crate::control::show(has_more, move || {
        let (loading, on_load) = (loading.clone(), on_load.clone());
        let busy = loading.clone();
        crate::control::dynamic(
            move || busy(),
            move |is_loading| {
                if is_loading {
                    row((crate::widgets::spinner(), text(crate::i18n::ui("loading"))))
                        .style(|s| s.gap(8.0))
                        .into_any()
                } else {
                    let on_load = on_load.clone();
                    button(crate::i18n::ui("load_more"))
                        .on_click(move || on_load())
                        .into_any()
                }
            },
        )
        .into_any()
    })
    .build()
}

// --- MARK: Banner

pub use crate::widgets::ToastKind as BannerKind;

/// A message inside the page (unlike a toast, it stays): info, success, warning or error,
/// with an optional action and close button.
///
/// ```ignore
/// ui! {
///     banner(BannerKind::Warning, "Your trial ends in 3 days.", on_dismiss: dismiss)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// banner(BannerKind::Warning, "Your trial ends in 3 days.").on_dismiss(dismiss)
/// ```
pub fn banner(kind: BannerKind, message: impl IntoText) -> BannerView {
    BannerView {
        kind,
        message: message.into_text(),
        action: None,
        on_dismiss: None,
    }
}

/// A banner; see [`banner`].
pub struct BannerView {
    kind: BannerKind,
    message: crate::view::TextSource,
    action: Option<(String, Rc<dyn Fn()>)>,
    on_dismiss: Option<Rc<dyn Fn()>>,
}

impl BannerView {
    /// A button in the banner.
    pub fn action(mut self, label: impl Into<String>, f: impl Fn() + 'static) -> Self {
        self.action = Some((label.into(), Rc::new(f)));
        self
    }

    /// Shows a close button; `f` should hide the banner.
    pub fn on_dismiss(mut self, f: impl Fn() + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
}

impl View for BannerView {
    fn base_style(&self) -> Option<crate::view::BaseStyle> {
        let kind = self.kind;
        Some(Rc::new(move |s| {
            let a = banner_accent(kind);
            s.fill_width()
                .padding_xy(12.0, 8.0)
                .rounded_large()
                .background(a.with_alpha(0.12))
                .border(crate::theme::border_width(), a.with_alpha(0.45))
        }))
    }

    fn build(self) -> Element {
        crate::view::ViewExt::style(self, |s| s).build()
    }

    fn build_unstyled(self) -> Element {
        let kind = self.kind;
        let content = row((
            container(crate::widgets::empty()).style(move |s| {
                s.size(4.0, 22.0)
                    .radius(2.0)
                    .background(banner_accent(kind))
            }),
            text(self.message).wrap().flex(1.0),
            self.action
                .map(|(label, f)| button(label).on_click(move || f())),
            self.on_dismiss.map(|f| {
                button(icon(Icon::Close))
                    .on_click(move || f())
                    .style(|s| {
                        s.padding(3.0)
                            .background(masonry::peniko::Color::TRANSPARENT)
                            .border_color(masonry::peniko::Color::TRANSPARENT)
                    })
                    .label(crate::i18n::ui("dismiss"))
                    .tooltip(crate::i18n::ui("dismiss"))
            }),
        ))
        .style(|s| s.gap(10.0).fill_width())
        .build();
        let role = if matches!(kind, BannerKind::Error | BannerKind::Warning) {
            Role::Alert
        } else {
            Role::Status
        };
        Element::new(NewWidget::new(InteractWidget::new(
            content.widget,
            role,
            InteractFlags::default(),
            InteractState::default(),
        )))
    }
}

/// The color of a banner of `kind` in the current theme.
fn banner_accent(kind: BannerKind) -> masonry::peniko::Color {
    let t = theme();
    match kind {
        BannerKind::Info => t.accent,
        BannerKind::Success => t.success,
        BannerKind::Warning => t.warning,
        BannerKind::Error => t.danger,
    }
}

// --- MARK: Accordion

/// Sections where at most one is open; `open` holds its index.
///
/// ```ignore
/// ui! {
///     accordion(open)
///         .section("Shipping", shipping)
///         .section("Payment", payment)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// accordion(open).section("Shipping", shipping).section("Payment", payment)
/// ```
pub fn accordion(open: Signal<Option<usize>>) -> AccordionView {
    AccordionView {
        open,
        sections: Vec::new(),
    }
}

/// An accordion; see [`accordion`].
pub struct AccordionView {
    open: Signal<Option<usize>>,
    sections: Vec<(String, Rc<dyn Fn() -> AnyView>)>,
}

impl AccordionView {
    /// Adds a section; `content` is built while it's open.
    pub fn section<V: View>(
        mut self,
        title: impl Into<String>,
        content: impl Fn() -> V + 'static,
    ) -> Self {
        self.sections
            .push((title.into(), Rc::new(move || content().into_any())));
        self
    }
}

impl View for AccordionView {
    fn build(self) -> Element {
        let open = self.open;
        let mut parts: Vec<AnyView> = Vec::new();
        for (index, (title, content)) in self.sections.into_iter().enumerate() {
            let is_open = move || open.get() == Some(index);
            let header = row((
                crate::widgets::icon_dynamic(move || {
                    if is_open() {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    }
                }),
                text(title).bold().flex(1.0),
            ))
            .style(|s| s.gap(8.0))
            .build();
            let id = LazyId::new();
            let initial = bind_widget::<InteractWidget, _>(
                &id,
                move || InteractState {
                    expanded: Some(is_open()),
                    ..InteractState::default()
                },
                InteractWidget::set_state,
            );
            let widget = NewWidget::new(InteractWidget::new(
                header.widget,
                Role::Button,
                InteractFlags {
                    focusable: true,
                    activate: true,
                    ..InteractFlags::default()
                },
                initial,
            ));
            bridge::on_typed_action::<InteractAction>(widget.id(), move |action| {
                if let InteractAction::Activate(_) = action {
                    open.update(|o| *o = if *o == Some(index) { None } else { Some(index) });
                }
            });
            id.set(widget.id());
            if index > 0 {
                parts.push(crate::widgets::divider().into_any());
            }
            parts.push(
                Element::new(widget)
                    .style(|s| {
                        let t = theme();
                        s.fill_width()
                            .padding_xy(8.0, 10.0)
                            .rounded()
                            .hovered(|s| s.background(t.control_hover))
                            .border(
                                crate::theme::border_width(),
                                masonry::peniko::Color::TRANSPARENT,
                            )
                            .focused(|s| s.border_color(t.focus))
                    })
                    .into_any(),
            );
            parts.push(
                crate::control::show(is_open, move || {
                    container(content()).style(|s| s.padding_each(4.0, 8.0, 12.0, 32.0))
                })
                .into_any(),
            );
        }
        column(parts).style(|s| s.fill_width()).build()
    }
}

// --- MARK: Stepper

/// A step indicator: numbered circles with labels, done steps checked. Clicking a done
/// step goes back to it.
///
/// ```ignore
/// ui! {
///     stepper(step, ["Cart", "Address", "Payment", "Done"])
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// stepper(step, ["Cart", "Address", "Payment", "Done"])
/// ```
pub fn stepper(
    current: Signal<usize>,
    steps: impl IntoIterator<Item = impl Into<String>>,
) -> Element {
    let steps: Vec<String> = steps.into_iter().map(Into::into).collect();
    let count = steps.len();
    let mut parts: Vec<AnyView> = Vec::new();
    for (index, label) in steps.into_iter().enumerate() {
        if index > 0 {
            parts.push(
                container(crate::widgets::empty())
                    .style(move |s| {
                        let t = theme();
                        s.height(2.0)
                            .width(12.0)
                            .background(if current.get() >= index {
                                t.accent
                            } else {
                                t.border
                            })
                    })
                    .flex(1.0)
                    .into_any(),
            );
        }
        let marker = crate::control::dynamic(
            move || current.get().cmp(&index),
            move |state| {
                let content: AnyView = match state {
                    std::cmp::Ordering::Greater => icon(Icon::Check).into_any(),
                    std::cmp::Ordering::Equal => text((index + 1).to_string()).bold().into_any(),
                    std::cmp::Ordering::Less => text((index + 1).to_string()).into_any(),
                };
                // The colors are read in the style so they follow the theme.
                crate::widgets::center(content)
                    .style(move |s| {
                        let t = theme();
                        let (background, color) = match state {
                            std::cmp::Ordering::Less => (t.control, t.text_muted),
                            _ => (t.accent, t.on_accent),
                        };
                        s.size(26.0, 26.0)
                            .radius(999.0)
                            .background(background)
                            .color(color)
                    })
                    .into_any()
            },
        );
        let step = row((
            marker,
            text(label)
                .style(move |s| s.when(current.get() < index, |s| s.color(theme().text_muted))),
        ))
        .style(|s| s.gap(8.0))
        .build();
        let id = LazyId::new();
        let initial = bind_widget::<InteractWidget, _>(
            &id,
            move || InteractState {
                selected: Some(current.get() == index),
                ..InteractState::default()
            },
            InteractWidget::set_state,
        );
        let widget = NewWidget::new(InteractWidget::new(
            step.widget,
            Role::ListItem,
            InteractFlags {
                activate: true,
                ..InteractFlags::default()
            },
            initial,
        ));
        bridge::on_typed_action::<InteractAction>(widget.id(), move |action| {
            if let InteractAction::Activate(_) = action
                && index < current.get_untracked()
            {
                current.set(index);
            }
        });
        id.set(widget.id());
        parts.push(Element::new(widget).into_any());
    }
    let _ = count;
    let list = row(parts).style(|s| s.gap(8.0).fill_width()).build();
    Element::new(NewWidget::new(InteractWidget::new(
        list.widget,
        Role::List,
        InteractFlags::default(),
        InteractState::default(),
    )))
    .style(|s| s.fill_width())
    .build()
}
