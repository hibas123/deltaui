//! A numeric input with steppers, and the index-based `select` dropdown.

use std::fmt::Display;
use std::rc::Rc;
use std::str::FromStr;

use accesskit::Role;
use deltaui_reactive::{Effect, Signal, untrack};

use crate::theme::theme;
use crate::tree::with_tree;
use crate::view::{Element, View};
use crate::widgets::{
    DropdownOption, DropdownView, InteractAction, InteractFlags, InteractState, button, interact,
    row, text_input,
};

/// A number type [`number_input`] can step through.
pub trait Steppable: Copy + PartialOrd + Display + FromStr + 'static {
    /// The default step (1 for integers, 1.0 for floats).
    fn min_step() -> Self;
    /// `self + step`, saturating for integers.
    fn plus(self, step: Self) -> Self;
    /// `self - step`, saturating for integers.
    fn minus(self, step: Self) -> Self;
    /// The on-screen keyboard for typing one: digits, with a decimal separator unless it is a
    /// whole number.
    fn input_kind() -> crate::InputKind {
        crate::InputKind::Decimal
    }
}

macro_rules! int_steppable {
    ($($t:ty),*) => {$(
        impl Steppable for $t {
            fn min_step() -> Self { 1 }
            fn plus(self, step: Self) -> Self { self.saturating_add(step) }
            fn minus(self, step: Self) -> Self { self.saturating_sub(step) }
            fn input_kind() -> crate::InputKind { crate::InputKind::Number }
        }
    )*};
}
int_steppable!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

macro_rules! float_steppable {
    ($($t:ty),*) => {$(
        impl Steppable for $t {
            fn min_step() -> Self { 1.0 }
            fn plus(self, step: Self) -> Self { self + step }
            fn minus(self, step: Self) -> Self { self - step }
        }
    )*};
}
float_steppable!(f32, f64);

/// A numeric input with −/+ steppers, bound two-way to `value`.
///
/// `number_input(seats, 1..=50)`. The step defaults to 1 for integers; set
/// [`step`](NumberInputView::step) for floats.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let price = signal(9.5);
/// ui! {
///     number_input(price, 0.0..=1000.0, step: 0.5)
/// }
/// # }; }
/// ```
pub fn number_input<T: Steppable>(
    value: impl Into<deltaui_reactive::Binding<T>>,
    range: std::ops::RangeInclusive<T>,
) -> NumberInputView<T> {
    let value: deltaui_reactive::Binding<T> = value.into();
    NumberInputView {
        mods: Default::default(),
        value,
        step: T::min_step(),
        min: *range.start(),
        max: *range.end(),
    }
}

/// A numeric input; see [`number_input`].
pub struct NumberInputView<T> {
    value: deltaui_reactive::Binding<T>,
    step: T,
    min: T,
    max: T,
    mods: crate::view::Mods,
}

impl<T: Steppable> NumberInputView<T> {
    /// Called when the user changes the value, with the new value. The bound value is set first;
    /// changes made to it from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut(T) + 'static) -> Self {
        self.value = self.value.on_set(f);
        self
    }
}

impl<T> NumberInputView<T> {
    /// How much the −/+ buttons change the value.
    pub fn step(mut self, step: T) -> Self {
        self.step = step;
        self
    }
}

impl<T: Steppable> crate::view::Widget for NumberInputView<T> {
    fn build_node(self) -> Element {
        let Self {
            mods: _,
            value,
            step,
            min,
            max,
        } = self;
        let clamp = move |v: T| {
            if v < min {
                min
            } else if v > max {
                max
            } else {
                v
            }
        };
        let shown = Signal::new(value.get_untracked().to_string());
        // The field follows the value, unless it already holds an equal number.
        Effect::new(move || {
            let v = value.get();
            untrack(|| {
                if shown.with(|s| s.trim().parse::<T>().ok()) != Some(v) {
                    shown.set(v.to_string());
                }
            });
        });
        // The value follows what is typed, as long as it is a number in range.
        Effect::new(move || {
            if let Some(v) = shown.with(|s| s.trim().parse::<T>().ok())
                && v >= min
                && v <= max
            {
                untrack(|| value.set_if_changed(v));
            }
        });
        let field = text_input(shown)
            .kind(T::input_kind())
            .on_submit(move |_| shown.set(clamp(value.get_untracked()).to_string()))
            .style(|s| s.width(90.0));
        // Leaving the field settles an out-of-range or unparsable text.
        let field = interact(
            field.build(),
            Role::SpinButton,
            InteractFlags {
                watch: true,
                ..Default::default()
            },
            InteractState::default(),
            move |action| {
                if let InteractAction::FocusWithin(false) = action {
                    let v = shown
                        .with(|s| s.trim().parse::<T>().ok())
                        .map(clamp)
                        .unwrap_or_else(|| value.get_untracked());
                    value.set_if_changed(v);
                    shown.set(v.to_string());
                }
            },
        );
        // Screen readers read the number and step it like a slider.
        let num = |v: T| v.to_string().parse::<f64>().ok();
        crate::widgets::controls::expose_number(
            field.id,
            move || num(value.get()),
            num(min),
            num(max),
            num(step),
        );
        with_tree(|t| {
            t.handlers_mut(field.id).set_number = Some(Rc::new(move |v: f64| {
                let parsed = v
                    .to_string()
                    .parse::<T>()
                    .or_else(|_| v.round().to_string().parse::<T>());
                if let Ok(v) = parsed {
                    value.set_if_changed(clamp(v));
                }
            }));
        });
        let stepper = |glyph: &'static str, label: &'static str, plus: bool| {
            button(glyph)
                .on_click(move || {
                    let v = value.get_untracked();
                    value.set_if_changed(clamp(if plus { v.plus(step) } else { v.minus(step) }));
                })
                .label(crate::i18n::ui(label))
                .style(|s| s.padding(6.0).min_height(0.0).color(theme().text))
        };
        let row = row((
            stepper("−", "decrease", false),
            field,
            stepper("+", "increase", true),
        ))
        .style(|s| s.gap(4.0))
        .build();
        // The name given to the widget (`labelled`, `accessible_name`) lands on the group; the
        // field inside takes it from there.
        with_tree(|t| t.set_role(row.id, Role::Group));
        row
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[T: Steppable] NumberInputView<T>);

/// A dropdown; `selected` holds the index of the chosen option. For other value types,
/// icons or disabled options, see [`dropdown`](crate::dropdown).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let choice = signal(0_usize);
/// ui! {
///     select(choice, ["Red", "Green", "Blue"])
/// }
/// # }; }
/// ```
#[deprecated(
    since = "0.1.0",
    note = "use `dropdown(selected, DropdownOption::indexed(labels))`"
)]
pub fn select(
    selected: impl Into<deltaui_reactive::Binding<usize>>,
    options: impl IntoIterator<Item = impl Into<String>>,
) -> SelectView {
    crate::widgets::dropdown(selected, DropdownOption::indexed(options))
}

/// A dropdown over indices; see [`select`].
pub type SelectView = DropdownView<usize>;
