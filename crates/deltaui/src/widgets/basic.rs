use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use deltaui_reactive::{Signal, untrack};
use masonry::core::PointerButton;
use masonry::core::{
    AccessCtx, ChildrenIds, CollectionWidget, LayoutCtx, MeasureCtx, NewWidget, NoAction, PaintCtx,
    PropertiesRef, RegisterCtx, StyleProperty, Widget, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Size};
use masonry::layout::{LayoutSize, LenReq, Length, SizeDef};
use masonry::parley::style::FontWeight;
use masonry::properties::types::{CrossAxisAlignment, MainAxisAlignment};
use masonry::widgets::{
    Button, ButtonPress, Checkbox, CheckboxToggled, Flex, FlexParams, Label, SizedBox, TextAction,
    TextArea, TextInput,
};

use crate::bridge::{self, LazyId};
use crate::control::{Host, Slot};
use crate::view::{Child, Element, IntoText, TextSource, View, ViewExt, ViewSeq};

// --- MARK: Text

/// A text label; see [`text`].
pub struct TextView {
    text: crate::view::TextSource,
    size: Option<f32>,
    /// A size derived from the theme, which follows theme changes.
    themed_size: Option<fn(&crate::Theme) -> f32>,
    weight: Option<FontWeight>,
    wrap: bool,
    clip: bool,
    ellipsis: bool,
    selectable: bool,
}

/// A text label. Pass a closure for reactive text: `text(move || format!("{}", count.get()))`.
///
/// ```ignore
/// ui! {
///     text("{count} clicks").bold()
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// text(move || format!("{} clicks", count.get())).bold()
/// ```
pub fn text(text: impl IntoText) -> TextView {
    TextView {
        text: text.into_text(),
        size: None,
        themed_size: None,
        weight: None,
        wrap: false,
        clip: false,
        ellipsis: false,
        selectable: false,
    }
}

impl TextView {
    /// Wraps long text onto several lines at the width the label is given (e.g. with
    /// `.style(|s| s.width(300.0))` or inside a fixed-width container).
    pub fn wrap(mut self) -> Self {
        self.wrap = true;
        self
    }

    /// Cuts long text off at the width the label is given, instead of letting it run over what
    /// is next to it (table cells, narrow columns). Ignored by [`wrap`](Self::wrap).
    pub fn clip(mut self) -> Self {
        self.clip = true;
        self
    }

    /// Like [`clip`](Self::clip), but shows an ellipsis (…) where long text is cut off, so
    /// a narrow table column reads "Backe…" and not "Backenc". Ignored by [`wrap`](Self::wrap).
    pub fn ellipsis(mut self) -> Self {
        self.clip = true;
        self.ellipsis = true;
        self
    }

    /// Font size in logical pixels.
    pub fn font_size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }

    /// Secondary text size of the theme ([`Theme::font_small`](crate::Theme::font_small)).
    pub fn font_small(mut self) -> Self {
        self.themed_size = Some(crate::Theme::font_small);
        self
    }

    /// Caption text size of the theme ([`Theme::font_xsmall`](crate::Theme::font_xsmall)).
    pub fn font_xsmall(mut self) -> Self {
        self.themed_size = Some(crate::Theme::font_xsmall);
        self
    }

    /// Title text size of the theme ([`Theme::font_large`](crate::Theme::font_large)).
    pub fn font_large(mut self) -> Self {
        self.themed_size = Some(crate::Theme::font_large);
        self
    }

    /// Lets the text be selected and copied: with the mouse, and on touch screens by long
    /// press (handles and a Copy / Select all toolbar). The label then takes keyboard focus.
    pub fn selectable(mut self) -> Self {
        self.selectable = true;
        self
    }

    /// Bold text.
    pub fn bold(mut self) -> Self {
        self.weight = Some(FontWeight::BOLD);
        self
    }

    /// Font weight (100–900, 400 is regular, 700 bold).
    pub fn weight(mut self, weight: f32) -> Self {
        self.weight = Some(FontWeight::new(weight));
        self
    }
}

impl TextView {
    /// The selectable variant: a read-only Masonry text area instead of a label.
    fn build_selectable(self) -> Element {
        let id_cell = Rc::new(std::cell::Cell::new(None));
        let id_for_update = id_cell.clone();
        let initial = self.text.bind(move |text: Arc<str>| {
            if let Some(id) = id_for_update.get() {
                bridge::queue_edit::<TextArea<false>>(id, move |mut area| {
                    if area.widget.text().into_iter().collect::<String>() != *text {
                        TextArea::reset_text(&mut area, &text);
                    }
                });
            }
        });
        let mut area = TextArea::new_immutable(&initial)
            .with_word_wrap(self.wrap)
            .with_selectable(true);
        if let Some(size) = self.size {
            area = area.with_style(StyleProperty::FontSize(size));
        }
        if let Some(weight) = self.weight {
            area = area.with_style(StyleProperty::FontWeight(weight));
        }
        let themed = self.themed_size;
        if let Some(rule) = themed {
            area = area.with_style(StyleProperty::FontSize(crate::theme_with(rule)));
        }
        let widget = NewWidget::new(area);
        let id = widget.id();
        id_cell.set(Some(id));
        if let Some(rule) = themed {
            let mut first = true;
            deltaui_reactive::Effect::new(move || {
                let size = crate::theme_with(rule);
                if std::mem::take(&mut first) {
                    return;
                }
                bridge::queue_edit::<TextArea<false>>(id, move |mut area| {
                    TextArea::insert_style(&mut area, StyleProperty::FontSize(size));
                });
            });
        }
        crate::widgets::touch_selection::attach_read_only(id);
        Element::new(widget)
    }
}

impl View for TextView {
    fn build(self) -> Element {
        if self.selectable {
            return self.build_selectable();
        }
        // The widget id is only known once the label exists, but the label needs the
        // initial text. Later updates read the id from this cell.
        let id_cell = Rc::new(std::cell::Cell::new(None));
        let id_for_update = id_cell.clone();
        let initial = self.text.bind(move |text| {
            if let Some(id) = id_for_update.get() {
                bridge::queue_edit::<Label>(id, move |mut label| Label::set_text(&mut label, text));
            }
        });
        let mut label = Label::new(initial);
        let mut dots = Label::new("…");
        if let Some(size) = self.size {
            label = label.with_style(StyleProperty::FontSize(size));
            dots = dots.with_style(StyleProperty::FontSize(size));
        }
        if let Some(weight) = self.weight {
            label = label.with_style(StyleProperty::FontWeight(weight));
            dots = dots.with_style(StyleProperty::FontWeight(weight));
        }
        let themed = self.themed_size;
        if let Some(rule) = themed {
            label = label.with_style(StyleProperty::FontSize(crate::theme_with(rule)));
            dots = dots.with_style(StyleProperty::FontSize(crate::theme_with(rule)));
        }
        let mut widget = NewWidget::new(label);
        if self.wrap {
            widget = widget.with_props(masonry::core::PropertySet::one(
                masonry::properties::LineBreaking::WordWrap,
            ));
        } else if self.clip {
            widget = widget.with_props(masonry::core::PropertySet::one(
                masonry::properties::LineBreaking::Clip,
            ));
        }
        id_cell.set(Some(widget.id()));
        if let Some(rule) = themed {
            let id = widget.id();
            let mut first = true;
            deltaui_reactive::Effect::new(move || {
                let size = crate::theme_with(rule);
                if std::mem::take(&mut first) {
                    return;
                }
                bridge::queue_edit::<Label>(id, move |mut label| {
                    Label::insert_style(&mut label, StyleProperty::FontSize(size));
                });
            });
        }
        if self.ellipsis && !self.wrap {
            return Element::new(NewWidget::new(EllipsisLabel {
                label: widget.erased().to_pod(),
                dots: NewWidget::new(dots).erased().to_pod(),
            }));
        }
        Element::new(widget)
    }
}

// --- MARK: Ellipsis

/// A clipped label plus an ellipsis that shows when the label does not fit.
struct EllipsisLabel {
    label: WidgetPod<dyn Widget>,
    dots: WidgetPod<dyn Widget>,
}

impl Widget for EllipsisLabel {
    type Action = NoAction;

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.label);
        ctx.register_child(&mut self.dots);
    }

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        let context_size = LayoutSize::maybe(axis.cross(), cross_length);
        ctx.compute_length(
            &mut self.label,
            len_req.into(),
            context_size,
            axis,
            cross_length,
        )
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        let natural = ctx.compute_size(&mut self.label, SizeDef::MAX, size.into());
        let cut = natural.width > size.width + 0.5;
        let dots_size = ctx.compute_size(&mut self.dots, SizeDef::MAX, size.into());
        let label_width = if cut {
            (size.width - dots_size.width).max(0.0)
        } else {
            size.width
        };
        let label_size = Size::new(label_width, natural.height.min(size.height));
        ctx.run_layout(&mut self.label, label_size);
        ctx.place_child(&mut self.label, masonry::kurbo::Point::ZERO);
        ctx.set_stashed(&mut self.dots, !cut);
        if cut {
            ctx.run_layout(&mut self.dots, dots_size);
            ctx.place_child(&mut self.dots, masonry::kurbo::Point::new(label_width, 0.0));
        }
        ctx.derive_baselines(&self.label);
        ctx.set_clip_path(size.to_rect());
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accepts_pointer_interaction(&self) -> bool {
        false
    }

    fn accessibility_role(&self) -> masonry::accesskit::Role {
        masonry::accesskit::Role::GenericContainer
    }

    fn accessibility(
        &mut self,
        _: &mut AccessCtx<'_>,
        _: &PropertiesRef<'_>,
        _: &mut masonry::accesskit::Node,
    ) {
        // The label inside carries the text; the ellipsis is decoration.
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.label.id(), self.dots.id()])
    }
}

// --- MARK: Button

/// A push button; see [`button`].
pub struct ButtonView {
    child: Element,
    on_click: Option<Box<dyn FnMut()>>,
    label: Option<crate::view::TextSource>,
}

/// A button. `button("Save")` or `button(text(move || …))`.
///
/// ```ignore
/// ui! {
///     button("Save", on_click: save, disabled: move || !dirty.get())
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// button("Save").on_click(save).disabled(move || !dirty.get())
/// ```
pub fn button(child: impl crate::view::IntoChild) -> ButtonView {
    ButtonView {
        child: child.into_child().build(),
        on_click: None,
        label: None,
    }
}

impl ButtonView {
    /// The name screen readers announce, for a button that shows only an icon.
    pub fn label(mut self, label: impl IntoText) -> Self {
        self.label = Some(label.into_text());
        self
    }

    /// Called when the button is clicked (or activated by keyboard or screen reader).
    pub fn on_click(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl View for ButtonView {
    fn build(self) -> Element {
        let mut button = Button::new(self.child.widget);
        let mut dynamic_label = None;
        match self.label {
            Some(crate::view::TextSource::Static(label)) => {
                button = button.with_label(label.to_string());
            }
            Some(crate::view::TextSource::Dynamic(f)) => dynamic_label = Some(f),
            None => {}
        }
        let id = bridge::LazyId::new();
        if let Some(f) = dynamic_label {
            // Follows the language (and any signal the text reads).
            let initial = bridge::bind_widget::<Button, _>(&id, f, Button::set_label);
            button = button.with_label(initial);
        }
        let widget = NewWidget::new(button);
        id.set(widget.id());
        if let Some(mut on_click) = self.on_click {
            bridge::on_typed_action::<ButtonPress>(widget.id(), move |press: &ButtonPress| {
                // Right clicks are for context menus.
                if matches!(press.button, None | Some(PointerButton::Primary)) {
                    on_click();
                }
            });
        }
        Element::new(widget)
    }
}

// --- MARK: Checkbox

/// A checkbox; see [`checkbox`].
pub struct CheckboxView {
    checked: Signal<bool>,
    label: crate::view::TextSource,
    indeterminate: Option<Box<dyn Fn() -> bool>>,
    on_toggle: Option<Box<dyn Fn(bool)>>,
}

/// A checkbox bound two-way to `checked`.
///
/// ```ignore
/// ui! {
///     checkbox(subscribed, "Send me the newsletter")
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// checkbox(subscribed, "Send me the newsletter")
/// ```
pub fn checkbox(checked: Signal<bool>, label: impl IntoText) -> CheckboxView {
    CheckboxView {
        checked,
        label: label.into_text(),
        indeterminate: None,
        on_toggle: None,
    }
}

/// A checkbox for a group of checkboxes (select all): checked when all of `items` are checked,
/// unchecked when none is, and showing the box state when some are. Clicking it checks them
/// all, or unchecks them all if they were all checked.
///
/// ```ignore
/// let toppings = [signal(true), signal(false), signal(false)];
/// ui! {
///     column {
///         checkbox_group(toppings, "All toppings"),
///         checkbox(toppings[0], "Cheese"),
///         checkbox(toppings[1], "Ham"),
///         checkbox(toppings[2], "Olives"),
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// let toppings = [signal(true), signal(false), signal(false)];
/// column((
///     checkbox_group(toppings, "All toppings"),
///     checkbox(toppings[0], "Cheese"),
///     checkbox(toppings[1], "Ham"),
///     checkbox(toppings[2], "Olives"),
/// ))
/// ```
///
/// For groups that change (a list of to-dos) use [`CheckboxView::indeterminate`] and
/// [`CheckboxView::on_toggle`] with a signal of your own.
pub fn checkbox_group(
    items: impl IntoIterator<Item = Signal<bool>>,
    label: impl IntoText,
) -> CheckboxView {
    let items: Vec<Signal<bool>> = items.into_iter().collect();
    let all = {
        let items = items.clone();
        move || !items.is_empty() && items.iter().all(|i| i.get())
    };
    let some = {
        let items = items.clone();
        move || items.iter().any(|i| i.get())
    };
    let checked = Signal::new(untrack(&all));
    // The group's box follows its items...
    deltaui_reactive::effect(move || checked.set_if_changed(all()));
    // ...and its clicks set them all.
    checkbox(checked, label)
        .indeterminate(move || some() && !checked.get())
        .on_toggle(move |value| {
            deltaui_reactive::batch(|| items.iter().for_each(|i| i.set(value)));
        })
}

/// A list of checkboxes over a dynamic list of options, with the chosen ones in a set: "these
/// models are granted". `options` is re-read when the signals it reads change; options that
/// disappear stay in `selected` until you remove them.
///
/// ```ignore
/// let granted = signal(BTreeSet::new());
/// ui! {
///     multi_select(granted, move || models.get().into_iter().map(|m| (m.id, m.name)).collect())
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// let granted = signal(BTreeSet::new());
/// multi_select(granted, move || models.get().into_iter().map(|m| (m.id, m.name)).collect())
/// ```
pub fn multi_select<T: Ord + Clone + 'static>(
    selected: Signal<std::collections::BTreeSet<T>>,
    options: impl Fn() -> Vec<(T, String)> + 'static,
) -> Element {
    crate::control::dynamic(options, move |options: Vec<(T, String)>| {
        let boxes: Vec<_> = options
            .into_iter()
            .map(|(value, label)| {
                let checked = Signal::new(selected.with_untracked(|s| s.contains(&value)));
                // The box follows the set (changed from outside)...
                let v = value.clone();
                deltaui_reactive::effect(move || {
                    checked.set_if_changed(selected.with(|s| s.contains(&v)))
                });
                // ...and clicks edit it.
                checkbox(checked, label).on_toggle(move |on| {
                    selected.update(|s| {
                        if on {
                            s.insert(value.clone());
                        } else {
                            s.remove(&value);
                        }
                    })
                })
            })
            .collect();
        column(boxes).style(|s| s.gap(6.0))
    })
    .build()
}

impl CheckboxView {
    /// Shows the box state while `f` is true: some, but not all, of a group are checked. Where
    /// `checked` stands is up to you (usually: all are checked); clicking the box still asks to
    /// toggle it, so pair this with [`on_toggle`](Self::on_toggle).
    pub fn indeterminate(mut self, f: impl Fn() -> bool + 'static) -> Self {
        self.indeterminate = Some(Box::new(f));
        self
    }

    /// Called when the person toggles the box, with the new state. `checked` is set first.
    pub fn on_toggle(mut self, f: impl Fn(bool) + 'static) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }
}

impl View for CheckboxView {
    fn build(self) -> Element {
        let checked = self.checked;
        let id_cell = Rc::new(std::cell::Cell::new(None));
        let id_for_text = id_cell.clone();
        let label = self.label.bind(move |text| {
            if let Some(id) = id_for_text.get() {
                bridge::queue_edit::<Checkbox>(id, move |mut cb| Checkbox::set_text(&mut cb, text));
            }
        });
        let id_for_mixed = id_cell.clone();
        let mixed = self.indeterminate.map(|f| {
            bridge::bind(f, move |value| {
                if let Some(id) = id_for_mixed.get() {
                    bridge::queue_edit::<Checkbox>(id, move |mut cb| {
                        Checkbox::set_indeterminate(&mut cb, value)
                    });
                }
            })
        });
        let widget = NewWidget::new(
            Checkbox::new(checked.get_untracked(), label)
                .with_indeterminate(mixed.unwrap_or(false)),
        );
        let id = widget.id();
        id_cell.set(Some(id));
        bridge::bind(
            move || checked.get(),
            move |value| {
                bridge::queue_edit::<Checkbox>(id, move |mut cb| {
                    Checkbox::set_checked(&mut cb, value)
                })
            },
        );
        let on_toggle = self.on_toggle;
        bridge::on_typed_action::<CheckboxToggled>(id, move |toggled| {
            crate::haptics::haptic(crate::haptics::Haptic::Toggle);
            checked.set(toggled.0);
            if let Some(f) = &on_toggle {
                f(toggled.0);
            }
        });
        Element::new(widget)
    }
}

// --- MARK: TextInput

/// A single-line text field; see [`text_input`].
pub struct TextInputView {
    value: Signal<String>,
    placeholder: Option<TextSource>,
    on_submit: Option<Box<dyn FnMut(String)>>,
    on_cancel: Option<Box<dyn FnMut()>>,
}

/// A single-line text field bound two-way to `value`.
///
/// ```ignore
/// ui! {
///     text_input(name, placeholder: "Your name", on_submit: move |n| greet(n))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// text_input(name).placeholder("Your name").on_submit(move |n| greet(n))
/// ```
pub fn text_input(value: Signal<String>) -> TextInputView {
    TextInputView {
        value,
        placeholder: None,
        on_submit: None,
        on_cancel: None,
    }
}

impl TextInputView {
    /// Hint text shown while the field is empty.
    pub fn placeholder(mut self, text: impl IntoText) -> Self {
        self.placeholder = Some(text.into_text());
        self
    }

    /// Called when the user presses Enter.
    pub fn on_submit(mut self, f: impl FnMut(String) + 'static) -> Self {
        self.on_submit = Some(Box::new(f));
        self
    }

    /// Called when the user presses Escape.
    pub fn on_cancel(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_cancel = Some(Box::new(f));
        self
    }
}

impl View for TextInputView {
    fn build(self) -> Element {
        let value = self.value;
        // One line: no wrapping, the field scrolls sideways to follow the caret.
        let area =
            NewWidget::new(TextArea::new_editable(&value.get_untracked()).with_word_wrap(false));
        let mut input = TextInput::from_text_area(area);
        // A translated or otherwise reactive placeholder follows its source.
        let placeholder_id = LazyId::new();
        if let Some(placeholder) = self.placeholder {
            let initial = placeholder.bind({
                let id = placeholder_id.clone();
                move |text: std::sync::Arc<str>| {
                    if let Some(id) = id.get() {
                        bridge::queue_edit::<TextInput>(id, move |mut w| {
                            TextInput::set_placeholder(&mut w, text)
                        });
                    }
                }
            });
            input = input.with_placeholder(initial);
        }
        // Actions are emitted by the inner text area, not by the TextInput itself.
        let area_id = input.area_pod().id();
        let widget = NewWidget::new(input);
        let id = widget.id();
        placeholder_id.set(id);

        // What the field reported last: writing that back (e.g. after two quick key presses
        // in one frame) would undo the newer edit.
        let reported = std::rc::Rc::new(std::cell::RefCell::new(value.get_untracked()));
        let reported_bind = reported.clone();
        bridge::bind(
            move || value.get(),
            move |text: String| {
                if *reported_bind.borrow() == text {
                    return;
                }
                *reported_bind.borrow_mut() = text.clone();
                bridge::queue_edit::<TextInput>(id, move |mut input| {
                    let mut area = TextInput::text_mut(&mut input);
                    if area.widget.text() != text.as_str() {
                        TextArea::reset_text(&mut area, &text);
                    }
                });
            },
        );
        let mut on_submit = self.on_submit;
        let mut on_cancel = self.on_cancel;
        bridge::on_typed_action::<TextAction>(area_id, move |action| match action {
            TextAction::Changed(text) => {
                *reported.borrow_mut() = text.clone();
                value.set_if_changed(text.clone());
            }
            TextAction::Entered(text) => {
                if let Some(f) = on_submit.as_mut() {
                    f(text.clone());
                }
            }
            TextAction::TouchSelection(_) => {}
            TextAction::FocusChanged(_) => {}
            TextAction::ImeContext(context) => crate::ime::set_context(context),
            TextAction::Cancelled => {
                if let Some(f) = on_cancel.as_mut() {
                    f();
                }
            }
        });
        crate::widgets::touch_selection::attach(area_id);
        Element::new(widget)
    }
}

// --- MARK: Flex

/// A row or column; see [`row`] and [`column()`].
pub struct StackView<C> {
    flex: Flex,
    children: C,
}

/// Children laid out vertically.
///
/// Children are aligned to the start (left) by default; see [`StackView::align`].
///
/// ```ignore
/// ui! {
///     column(align: Align::Center) {
///         style { gap: 8.0, padding: 16.0 },
///         text("Title").bold(),
///         text("Some details"),
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// column((text("Title").bold(), text("Some details")))
///     .align(Align::Center)
///     .style(|s| s.gap(8.0).padding(16.0))
/// ```
pub fn column<C: ViewSeq>(children: C) -> StackView<C> {
    StackView {
        flex: Flex::column().cross_axis_alignment(CrossAxisAlignment::Start),
        children,
    }
}

/// Children laid out horizontally.
///
/// Children are centered vertically by default; see [`StackView::align`].
///
/// ```ignore
/// ui! {
///     row {
///         style { gap: 8.0 },
///         button("Cancel"),
///         button("OK"),
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// row((button("Cancel"), button("OK"))).style(|s| s.gap(8.0))
/// ```
///
/// A child is only as wide as its content. One that should take the remaining width, such as
/// the page area next to a sidebar, needs `.flex(1.0)`; without it a `scroll` or `column` there
/// gets the width of its widest child.
pub fn row<C: ViewSeq>(children: C) -> StackView<C> {
    StackView {
        flex: Flex::row().cross_axis_alignment(CrossAxisAlignment::Center),
        children,
    }
}

/// Alignment along the cross axis.
pub use masonry::properties::types::CrossAxisAlignment as Align;
/// Distribution along the main axis.
pub use masonry::properties::types::MainAxisAlignment as Justify;

impl<C> StackView<C> {
    /// How children are aligned across the stack (vertically in a row, horizontally in a column).
    pub fn align(mut self, align: CrossAxisAlignment) -> Self {
        self.flex = self.flex.cross_axis_alignment(align);
        self
    }

    /// How children are distributed along the stack.
    pub fn justify(mut self, justify: MainAxisAlignment) -> Self {
        self.flex = self.flex.main_axis_alignment(justify);
        self
    }
}

pub(crate) fn flex_params(element: &Element) -> FlexParams {
    FlexParams::from(element.flex.unwrap_or(0.0))
}

impl<C: ViewSeq> View for StackView<C> {
    fn build(self) -> Element {
        let mut children = Vec::new();
        self.children.build_children(&mut children);
        let mut flex = self.flex;
        // How many flex children each entry has: fragments (`show`, `for_each`) put their
        // widgets in here and find their place by adding up the entries before them.
        let mut counts = Vec::with_capacity(children.len());
        let mut hosts = Vec::new();
        let add = |flex: Flex, child: Element| match child.flex {
            Some(factor) => flex.with(child.widget, factor),
            None => flex.with_fixed(child.widget),
        };
        for (index, child) in children.into_iter().enumerate() {
            match child {
                Child::Single(child) if child.absent => counts.push(0),
                Child::Single(child) => {
                    flex = add(flex, child);
                    counts.push(1);
                }
                Child::Fragment(fragment) => {
                    let (elements, host) = fragment.into_parts();
                    let mut count = 0;
                    for element in elements.into_iter().filter(|e| !e.absent) {
                        flex = add(flex, element);
                        count += 1;
                    }
                    counts.push(count);
                    hosts.push((index, host));
                }
            }
        }
        let widget = NewWidget::new(flex);
        let counts = Rc::new(RefCell::new(counts));
        for (index, host) in hosts {
            *host.borrow_mut() = Host::Slot(Slot {
                flex: widget.id(),
                counts: counts.clone(),
                index,
            });
        }
        Element::new(widget)
    }
}

/// An empty, invisible widget.
///
/// ```ignore
/// ui! {
///     empty(style: { size: (8.0, 8.0) })
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// empty().style(|s| s.size(8.0, 8.0))
/// ```
pub fn empty() -> Element {
    Element::new(NewWidget::new(SizedBox::empty()))
}

/// Flexible empty space inside a row/column.
///
/// ```ignore
/// ui! {
///     row {
///         text("Left"),
///         spacer(),
///         button("Right"),
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// row((text("Left"), spacer(), button("Right")))
/// ```
pub fn spacer() -> Element {
    let mut element = empty();
    element.flex = Some(1.0);
    element
}

/// Appends `child` to the flex container `parent` (used by control-flow views).
pub(crate) fn flex_insert(
    flex: &mut masonry::core::WidgetMut<'_, Flex>,
    idx: usize,
    child: Element,
) {
    let params = flex_params(&child);
    Flex::insert(flex, idx, child.widget, params);
}

#[allow(dead_code)]
fn _assert_widget<W: Widget>() {}
