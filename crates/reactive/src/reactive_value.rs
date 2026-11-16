//! Values a widget only reads: a plain value, a signal or memo, or a closure.

use crate::computed::Memo;
use crate::signal::Signal;

/// What a widget accepts for a value it only reads (a progress fraction, a count, whether it
/// is disabled): a plain value (`0.5`, `true`), a [`Signal`] or [`Memo`], or a closure. Signals
/// and closures are tracked, so the widget follows them.
///
/// ```
/// # use deltaui_reactive::*;
/// fn show(value: impl IntoReactive<f64>) -> f64 {
///     value.into_reactive().get()
/// }
/// let level = signal(0.25);
/// assert_eq!(show(0.5), 0.5);
/// assert_eq!(show(level), 0.25);
/// assert_eq!(show(move || level.get() * 2.0), 0.5);
/// ```
pub trait IntoReactive<T> {
    /// Converts into a [`Reactive`].
    fn into_reactive(self) -> Reactive<T>;
}

/// A value that is fixed or recomputed; see [`IntoReactive`].
pub enum Reactive<T> {
    /// A fixed value.
    Static(T),
    /// Computed (and tracked) on every read.
    Dynamic(Box<dyn Fn() -> T>),
}

impl<T: Clone + 'static> Reactive<T> {
    /// The value; tracked when it is computed.
    pub fn get(&self) -> T {
        match self {
            Reactive::Static(value) => value.clone(),
            Reactive::Dynamic(f) => f(),
        }
    }

    /// As a closure, for code that takes one.
    pub fn into_fn(self) -> Box<dyn Fn() -> T> {
        match self {
            Reactive::Static(value) => Box::new(move || value.clone()),
            Reactive::Dynamic(f) => f,
        }
    }

    /// Whether it can change.
    pub fn is_static(&self) -> bool {
        matches!(self, Reactive::Static(_))
    }
}

impl<T> IntoReactive<T> for Reactive<T> {
    fn into_reactive(self) -> Reactive<T> {
        self
    }
}

impl<T, F: Fn() -> T + 'static> IntoReactive<T> for F {
    fn into_reactive(self) -> Reactive<T> {
        Reactive::Dynamic(Box::new(self))
    }
}

impl<T: Clone + 'static> IntoReactive<T> for Signal<T> {
    fn into_reactive(self) -> Reactive<T> {
        Reactive::Dynamic(Box::new(move || self.get()))
    }
}

impl<T: Clone + PartialEq + 'static> IntoReactive<T> for Memo<T> {
    fn into_reactive(self) -> Reactive<T> {
        Reactive::Dynamic(Box::new(move || self.get()))
    }
}

macro_rules! plain {
    ($($t:ty),*) => {
        $(
            impl IntoReactive<$t> for $t {
                fn into_reactive(self) -> Reactive<$t> {
                    Reactive::Static(self)
                }
            }
        )*
    };
}

plain!(
    bool,
    u8,
    u16,
    u32,
    u64,
    usize,
    i8,
    i16,
    i32,
    i64,
    isize,
    f32,
    f64,
    char,
    String,
    Option<bool>,
    Option<u32>,
    Option<usize>,
    Option<f32>,
    Option<f64>
);
