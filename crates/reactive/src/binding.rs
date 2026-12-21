//! Two-way bindings: what an input reads its value from and writes the user's edits to.

use std::rc::Rc;

use crate::owner::untrack;
use crate::signal::{Signal, StoredValue};

/// A value an input shows and changes: a [`Signal`], or a getter and a setter.
///
/// Every input of deltaui takes `impl Into<Binding<T>>`, so a `Signal<T>` can be passed as
/// before. A getter and a setter let an input show a derived value or edit a part of a larger
/// one without a second signal and an effect that copies back:
///
/// ```
/// # use deltaui_reactive::*;
/// struct Settings { volume: f64, name: String }
/// let settings = signal(Settings { volume: 0.5, name: "a".into() });
///
/// // A field of a struct.
/// let volume = settings.lens(|s| s.volume, |s, v| s.volume = v);
/// volume.set(0.8);
/// assert_eq!(settings.with(|s| s.volume), 0.8);
///
/// // A number edited as text; edits that don't parse are ignored.
/// let count = signal(3_i32);
/// let as_text = Binding::new(
///     move || count.get().to_string(),
///     move |t: String| if let Ok(n) = t.trim().parse() { count.set(n) },
/// );
/// as_text.set("12".into());
/// assert_eq!(count.get(), 12);
/// ```
///
/// It is `Copy`, like a signal.
pub struct Binding<T>(Inner<T>);

enum Inner<T> {
    Signal(Signal<T>),
    Fns(StoredValue<Rc<Fns<T>>>),
}

struct Fns<T> {
    get: Box<dyn Fn() -> T>,
    set: Box<dyn Fn(T)>,
}

impl<T: 'static> Clone for Binding<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> Copy for Binding<T> {}

impl<T: 'static> Clone for Inner<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> Copy for Inner<T> {}

impl<T: 'static> From<Signal<T>> for Binding<T> {
    fn from(signal: Signal<T>) -> Self {
        Self(Inner::Signal(signal))
    }
}

impl<T: 'static> Binding<T> {
    /// A binding that reads with `get` (tracked: the input updates when the signals it reads
    /// change) and writes with `set`. Owned by the current owner.
    pub fn new(get: impl Fn() -> T + 'static, set: impl Fn(T) + 'static) -> Self {
        Self(Inner::Fns(StoredValue::new(Rc::new(Fns {
            get: Box::new(get),
            set: Box::new(set),
        }))))
    }

    /// The signal, if the binding is one.
    pub fn as_signal(&self) -> Option<Signal<T>> {
        match self.0 {
            Inner::Signal(signal) => Some(signal),
            Inner::Fns(_) => None,
        }
    }

    /// Writes `value` (the user's edit).
    pub fn set(&self, value: T) {
        match self.0 {
            Inner::Signal(signal) => signal.set(value),
            Inner::Fns(slot) => (slot.get_value().set)(value),
        }
    }

    /// Writes an edit if the binding is still available. Checks the binding
    /// itself, not any other handles captured by a custom setter.
    pub fn try_set(&self, value: T) -> Option<()> {
        match self.0 {
            Inner::Signal(signal) => signal.try_update(|v| *v = value),
            Inner::Fns(slot) => {
                let fns = slot.try_with_value(Rc::clone)?;
                (fns.set)(value);
                Some(())
            }
        }
    }

    /// Reads the value by reference, tracked.
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        match self.0 {
            Inner::Signal(signal) => signal.with(f),
            Inner::Fns(slot) => f(&(slot.get_value().get)()),
        }
    }

    /// Reads the value if the binding itself is still available, tracked.
    pub fn try_with<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        match self.0 {
            Inner::Signal(signal) => signal.try_with(f),
            Inner::Fns(slot) => Some(f(&(slot.try_with_value(Rc::clone)?.get)())),
        }
    }

    /// Reads the value by reference without tracking it.
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        match self.0 {
            Inner::Signal(signal) => signal.with_untracked(f),
            Inner::Fns(slot) => {
                let fns = slot.get_value();
                f(&untrack(|| (fns.get)()))
            }
        }
    }

    /// Changes the value in place and writes it back. If `f` removes the
    /// binding, no further setter is run.
    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        match self.0 {
            Inner::Signal(signal) => signal.update(f),
            Inner::Fns(slot) => {
                let fns = slot.get_value();
                let mut value = untrack(|| (fns.get)());
                let result = f(&mut value);
                if slot.try_with_value(|_| ()).is_some() {
                    (fns.set)(value);
                }
                result
            }
        }
    }

    /// Writes `value` unless it equals the current one.
    pub fn set_if_changed(&self, value: T)
    where
        T: PartialEq,
    {
        if !self.with_untracked(|current| *current == value) {
            self.set(value);
        }
    }

    /// Subscribes the running effect to the value without reading it.
    pub fn track(&self) {
        self.with(|_| ());
    }
}

impl<T: Clone + 'static> Binding<T> {
    /// The value, tracked.
    pub fn get(&self) -> T {
        self.with(T::clone)
    }

    /// The value, without tracking it.
    pub fn get_untracked(&self) -> T {
        self.with_untracked(T::clone)
    }

    /// This binding, also calling `f` with every value written through it: what the inputs'
    /// `on_change` is made of. Changes made to the signal directly don't call it.
    pub fn on_set(self, f: impl FnMut(T) + 'static) -> Self {
        let f = std::cell::RefCell::new(f);
        let owner = crate::Owner::current();
        Binding::new(
            move || self.get(),
            move |value: T| {
                // Updating the source may synchronously remove this input.
                if self.try_set(value.clone()).is_none() || owner.is_some_and(|o| o.is_disposed()) {
                    return;
                }
                // A callback that sets the value again doesn't call itself.
                if let Ok(mut f) = f.try_borrow_mut() {
                    f(value);
                }
            },
        )
    }
}

impl<T: 'static> Signal<T> {
    /// A [`Binding`] to a part of this signal's value: `get` reads it, `set` writes it into the
    /// value (which then notifies). `settings.lens(|s| s.volume, |s, v| s.volume = v)`.
    pub fn lens<U: 'static>(
        self,
        get: impl Fn(&T) -> U + 'static,
        set: impl Fn(&mut T, U) + 'static,
    ) -> Binding<U> {
        Binding::new(move || self.with(&get), move |u| self.update(|t| set(t, u)))
    }
}

impl<T: 'static> PartialEq for Binding<T> {
    fn eq(&self, other: &Self) -> bool {
        match (self.0, other.0) {
            (Inner::Signal(a), Inner::Signal(b)) => a == b,
            (Inner::Fns(a), Inner::Fns(b)) => Rc::ptr_eq(&a.get_value(), &b.get_value()),
            _ => false,
        }
    }
}

impl<T: 'static> std::fmt::Debug for Binding<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Inner::Signal(signal) => f.debug_tuple("Binding").field(&signal).finish(),
            Inner::Fns(_) => f.write_str("Binding(fn)"),
        }
    }
}
