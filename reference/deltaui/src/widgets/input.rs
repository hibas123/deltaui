//! Input controls bound two-way to signals.

use std::sync::Arc;

use deltaui_reactive::Signal;
use masonry::core::{NewWidget, StyleProperty};
use masonry::widgets::{
    Flex, InsertNewline, RadioButton, RadioButtonSelected, RadioGroup, Slider, SliderMoved, Step,
    StepInput, Steppable, Switch, SwitchToggled, TextAction, TextArea, TextInput,
};

use crate::bridge::{self, LazyId, bind_widget};
use crate::view::{Element, IntoText, TextSource, View};

// --- MARK: Slider

/// A slider; see [`slider`].
pub struct SliderView {
    value: Signal<f64>,
    min: f64,
    max: f64,
    step: Option<f64>,
}

/// A slider bound two-way to `value`, e.g. `slider(volume, 0.0..=1.0)`.
///
/// ```ignore
/// ui! {
///     slider(volume, 0.0..=1.0, step: 0.1)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// slider(volume, 0.0..=1.0).step(0.1)
/// ```
pub fn slider(value: Signal<f64>, range: std::ops::RangeInclusive<f64>) -> SliderView {
    SliderView {
        value,
        min: *range.start(),
        max: *range.end(),
        step: None,
    }
}

impl SliderView {
    /// Snaps the value to multiples of `step`.
    pub fn step(mut self, step: f64) -> Self {
        self.step = Some(step);
        self
    }
}

impl View for SliderView {
    fn build(self) -> Element {
        let value = self.value;
        let id = LazyId::new();
        let initial = bind_widget::<Slider, _>(&id, move || value.get(), Slider::set_value);
        let mut slider = Slider::new(self.min, self.max, initial);
        if let Some(step) = self.step {
            slider = slider.with_step(step);
        }
        let widget = NewWidget::new(slider);
        id.set(widget.id());
        bridge::on_typed_action::<SliderMoved>(widget.id(), move |moved| {
            value.set_if_changed(moved.value)
        });
        Element::new(widget)
    }
}

// --- MARK: Switch

/// An on/off switch bound two-way to `on`.
///
/// ```ignore
/// ui! {
///     row { text("Wi-Fi"), spacer(), switch(wifi) }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// row((text("Wi-Fi"), spacer(), switch(wifi)))
/// ```
pub fn switch(on: Signal<bool>) -> SwitchView {
    SwitchView { on }
}

/// An on/off switch; see [`switch`].
pub struct SwitchView {
    on: Signal<bool>,
}

impl View for SwitchView {
    fn build(self) -> Element {
        let on = self.on;
        let id = LazyId::new();
        let initial = bind_widget::<Switch, _>(&id, move || on.get(), Switch::set_on);
        let widget = NewWidget::new(Switch::new(initial));
        id.set(widget.id());
        bridge::on_typed_action::<SwitchToggled>(widget.id(), move |t| {
            crate::haptics::haptic(crate::haptics::Haptic::Toggle);
            on.set_if_changed(t.0)
        });
        Element::new(widget)
    }
}

// --- MARK: Radio group

/// A group of radio buttons; `selected` holds the value of the chosen option.
///
/// ```ignore
/// ui! {
///     radio_group(size, [(Size::Small, "Small"), (Size::Large, "Large")]).horizontal()
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// radio_group(size, [(Size::Small, "Small"), (Size::Large, "Large")]).horizontal()
/// ```
pub fn radio_group<T: PartialEq + Clone + 'static>(
    selected: Signal<T>,
    options: impl IntoIterator<Item = (T, &'static str)>,
) -> RadioGroupView<T> {
    RadioGroupView {
        selected,
        options: options.into_iter().collect(),
        horizontal: false,
    }
}

/// A group of radio buttons; see [`radio_group`].
pub struct RadioGroupView<T> {
    selected: Signal<T>,
    options: Vec<(T, &'static str)>,
    horizontal: bool,
}

impl<T> RadioGroupView<T> {
    /// Lays the options out in a row instead of a column.
    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }
}

impl<T: PartialEq + Clone + 'static> View for RadioGroupView<T> {
    fn build(self) -> Element {
        let selected = self.selected;
        let mut flex = if self.horizontal {
            Flex::row()
        } else {
            Flex::column()
        };
        for (value, label) in self.options {
            let id = LazyId::new();
            let option = value.clone();
            let checked = bind_widget::<RadioButton, _>(
                &id,
                move || selected.with(|s| *s == option),
                RadioButton::set_checked,
            );
            let widget = NewWidget::new(RadioButton::new(checked, label));
            id.set(widget.id());
            bridge::on_typed_action::<RadioButtonSelected>(widget.id(), move |_| {
                crate::haptics::haptic(crate::haptics::Haptic::Toggle);
                selected.set(value.clone());
            });
            flex = flex.with_fixed(widget);
        }
        Element::new(NewWidget::new(RadioGroup::new(NewWidget::new(flex))))
    }
}

// --- MARK: Select (dropdown)

/// A dropdown; `selected` holds the index of the chosen option. For other value types,
/// icons or disabled options, see [`dropdown`](crate::dropdown).
///
/// ```ignore
/// ui! {
///     select(choice, ["Red", "Green", "Blue"])
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// select(choice, ["Red", "Green", "Blue"])
/// ```
pub fn select(
    selected: Signal<usize>,
    options: impl IntoIterator<Item = impl Into<String>>,
) -> SelectView {
    crate::widgets::dropdown(
        selected,
        options
            .into_iter()
            .enumerate()
            .map(|(i, label)| crate::widgets::DropdownOption::new(i, label)),
    )
}

/// A dropdown over indices; see [`select`].
pub type SelectView = crate::widgets::DropdownView<usize>;

// --- MARK: Text area

/// A multi-line text field bound two-way to `value`.
///
/// ```ignore
/// ui! {
///     text_area(notes, placeholder: "Notes…", style: { height: 120.0 })
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// text_area(notes).placeholder("Notes…").style(|s| s.height(120.0))
/// ```
pub fn text_area(value: Signal<String>) -> TextAreaView {
    TextAreaView {
        value,
        placeholder: None,
        size: None,
    }
}

/// A multi-line text field; see [`text_area`].
pub struct TextAreaView {
    value: Signal<String>,
    placeholder: Option<TextSource>,
    size: Option<f32>,
}

impl TextAreaView {
    /// Hint text shown while the field is empty.
    pub fn placeholder(mut self, text: impl IntoText) -> Self {
        self.placeholder = Some(text.into_text());
        self
    }

    /// Font size in logical pixels.
    pub fn font_size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }
}

impl View for TextAreaView {
    fn build(self) -> Element {
        let value = self.value;
        let mut area = TextArea::new_editable(&value.get_untracked())
            .with_insert_newline(InsertNewline::OnEnter)
            .with_word_wrap(true);
        if let Some(size) = self.size {
            area = area.with_style(StyleProperty::FontSize(size));
        }
        let area = NewWidget::new(area);
        let area_id = area.id();
        let mut input = TextInput::from_text_area(area);
        let id = LazyId::new();
        if let Some(placeholder) = self.placeholder {
            let placeholder = placeholder.bind({
                let id = id.clone();
                move |text: Arc<str>| {
                    if let Some(id) = id.get() {
                        bridge::queue_edit::<TextInput>(id, move |mut w| {
                            TextInput::set_placeholder(&mut w, text)
                        });
                    }
                }
            });
            input = input.with_placeholder(placeholder);
        }
        let widget = NewWidget::new(input);
        id.set(widget.id());
        bind_widget::<TextInput, _>(
            &id,
            move || value.get(),
            |w, text: String| {
                let mut area = TextInput::text_mut(w);
                if area.widget.text() != text.as_str() {
                    TextArea::reset_text(&mut area, &text);
                }
            },
        );
        bridge::on_typed_action::<TextAction>(area_id, move |action| {
            match action {
                TextAction::Changed(text) => value.set_if_changed(text.clone()),
                // Enter inserts a newline: tell the on-screen keyboard.
                TextAction::FocusChanged(focused) => crate::ime::set_multiline(*focused),
                TextAction::ImeContext(context) => crate::ime::set_context(context),
                _ => {}
            }
        });
        crate::widgets::touch_selection::attach(area_id);
        Element::new(widget)
    }
}

// --- MARK: Step input

/// A numeric input with −/+ steppers, bound two-way to `value`.
///
/// `number_input(seats, 1..=50)`. The step defaults to 1 for integers; set
/// [`step`](NumberInputView::step) for floats.
///
/// ```ignore
/// ui! {
///     number_input(price, 0.0..=1000.0, step: 0.5)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// number_input(price, 0.0..=1000.0).step(0.5)
/// ```
pub fn number_input<T: Steppable>(
    value: Signal<T>,
    range: std::ops::RangeInclusive<T>,
) -> NumberInputView<T> {
    NumberInputView {
        value,
        step: T::min_step(),
        min: *range.start(),
        max: *range.end(),
    }
}

/// A numeric input; see [`number_input`].
pub struct NumberInputView<T> {
    value: Signal<T>,
    step: T,
    min: T,
    max: T,
}

impl<T> NumberInputView<T> {
    /// How much the −/+ buttons change the value.
    pub fn step(mut self, step: T) -> Self {
        self.step = step;
        self
    }
}

impl<T: Steppable> View for NumberInputView<T> {
    fn build(self) -> Element {
        let value = self.value;
        let id = LazyId::new();
        let initial = bind_widget::<StepInput<T>, _>(
            &id,
            move || value.get(),
            |w, v| StepInput::set_base(w, v),
        );
        let widget = NewWidget::new(StepInput::new(initial, self.step, self.min, self.max));
        id.set(widget.id());
        bridge::on_typed_action::<Step<T>>(widget.id(), move |s| value.set_if_changed(s.value));
        Element::new(widget)
    }
}
