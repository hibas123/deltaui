use std::any::Any;
use std::cell::RefCell;
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::runtime::{Kind, NodeId, with_runtime};

/// A reactive value. Reading it inside a memo or effect subscribes to it.
///
/// `Signal` is `Copy`, so it can be moved into any number of closures. It is tied to the
/// thread that created it (`!Send`); use [`Signal::remote_setter`] to write from another thread.
pub struct Signal<T> {
    pub(crate) id: NodeId,
    /// Where the signal was created, for the message when it is used after being disposed
    /// (debug builds only).
    #[cfg(debug_assertions)]
    origin: Option<&'static std::panic::Location<'static>>,
    _marker: PhantomData<*const T>,
}

/// Creates a new [`Signal`] owned by the current owner.
#[track_caller]
pub fn signal<T: 'static>(value: T) -> Signal<T> {
    Signal::new(value)
}

impl<T: 'static> Signal<T> {
    /// Creates a signal owned by the current owner.
    #[track_caller]
    pub fn new(value: T) -> Self {
        let value: Rc<dyn Any> = Rc::new(RefCell::new(value));
        let origin = std::panic::Location::caller();
        let id = with_runtime(|rt| rt.create_node(Kind::Signal, Some(value), Some(origin)));
        Self {
            id,
            #[cfg(debug_assertions)]
            origin: Some(std::panic::Location::caller()),
            _marker: PhantomData,
        }
    }

    /// Gives the signal a name for the devtools, which then show its value. Costs nothing
    /// without deltaui's `devtools` feature.
    ///
    /// ```
    /// # use deltaui_reactive::*;
    /// let count = signal(0).named("count");
    /// # let _ = count;
    /// ```
    #[must_use]
    pub fn named(self, name: &'static str) -> Self
    where
        T: fmt::Debug,
    {
        #[cfg(feature = "devtools")]
        self.name_with(name, Some(|v: &T| format!("{v:?}")));
        #[cfg(not(feature = "devtools"))]
        let _ = name;
        self
    }

    #[cfg(feature = "devtools")]
    pub(crate) fn name_with(&self, name: &str, show: Option<fn(&T) -> String>) {
        let show = show.map(|show| -> crate::inspect::Show {
            Rc::new(move |value: &dyn Any| {
                let cell = value.downcast_ref::<RefCell<T>>()?;
                let value = cell.try_borrow().ok()?;
                Some(show(&value))
            })
        });
        with_runtime(|rt| rt.devtools_name(self.id, name, show));
    }

    pub(crate) fn from_id(id: NodeId) -> Self {
        Self {
            id,
            #[cfg(debug_assertions)]
            origin: None,
            _marker: PhantomData,
        }
    }

    /// Distinguish stale handles from conflicting borrows on the cold path.
    #[cold]
    #[track_caller]
    fn unavailable(&self) -> ! {
        if !self.is_disposed() {
            panic!(
                "conflicting signal borrow: finish the previous read or update before borrowing again"
            );
        }
        #[cfg(debug_assertions)]
        if let Some(origin) = self.origin {
            panic!(
                "the signal created at {origin} was used after it was disposed (the component or \
                 effect that owned it was cleaned up); use `try_with`/`try_update` if that can happen"
            );
        }
        panic!(
            "a signal was used after it was disposed (the component or effect that owned it was \
             cleaned up); use `try_with`/`try_update` if that can happen"
        )
    }

    fn cell(&self) -> Option<Rc<RefCell<T>>> {
        let value = with_runtime(|rt| rt.value(self.id))?;
        Some(
            value
                .downcast::<RefCell<T>>()
                .unwrap_or_else(|_| unreachable!("signal value has unexpected type")),
        )
    }

    /// Subscribes the current observer to this signal without reading it.
    pub fn track(&self) {
        with_runtime(|rt| rt.track(self.id));
    }

    /// Notifies subscribers without changing the value.
    pub fn notify(&self) {
        with_runtime(|rt| rt.mark_changed(self.id));
    }

    /// Borrows the value and subscribes to it. Returns `None` if disposed or mutably borrowed.
    pub fn try_with<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        with_runtime(|rt| rt.track(self.id));
        self.try_with_untracked(f)
    }

    /// Borrows the value without subscribing; `None` if disposed or mutably borrowed.
    pub fn try_with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        let cell = self.cell()?;
        let value = cell.try_borrow().ok()?;
        Some(f(&value))
    }

    /// Borrows the value and subscribes to it.
    ///
    /// # Panics
    ///
    /// Panics if the signal was disposed.
    #[track_caller]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        match self.try_with(f) {
            Some(r) => r,
            None => self.unavailable(),
        }
    }

    #[track_caller]
    /// Borrows the value without subscribing.
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        match self.try_with_untracked(f) {
            Some(r) => r,
            None => self.unavailable(),
        }
    }

    /// Mutates the value in place and notifies subscribers.
    /// Returns `None` if the signal was disposed or is already borrowed.
    pub fn try_update<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let cell = self.cell()?;
        let result = {
            let mut value = cell.try_borrow_mut().ok()?;
            f(&mut value)
        };
        with_runtime(|rt| rt.mark_changed(self.id));
        Some(result)
    }

    #[track_caller]
    /// Mutates the value in place and notifies subscribers.
    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        match self.try_update(f) {
            Some(r) => r,
            None => self.unavailable(),
        }
    }

    #[track_caller]
    /// Replaces the value and notifies subscribers.
    pub fn set(&self, value: T) {
        self.update(|v| *v = value);
    }

    /// Sets the value and notifies subscribers only if it differs from the current one.
    #[track_caller]
    pub fn set_if_changed(&self, value: T)
    where
        T: PartialEq,
    {
        if self.with_untracked(|v| *v != value) {
            self.set(value);
        }
    }

    /// Like [`set_if_changed`](Self::set_if_changed), returning whether the value
    /// changed, or `None` if the signal was disposed or is already borrowed.
    pub fn try_set_if_changed(&self, value: T) -> Option<bool>
    where
        T: PartialEq,
    {
        if self.try_with_untracked(|v| *v == value)? {
            return Some(false);
        }
        self.try_update(|v| *v = value)?;
        Some(true)
    }

    /// Whether the signal was disposed.
    pub fn is_disposed(&self) -> bool {
        !with_runtime(|rt| rt.exists(self.id))
    }

    /// Disposes the signal; reading it afterwards panics.
    pub fn dispose(self) {
        with_runtime(|rt| rt.dispose(self.id));
    }
}

impl<T: Clone + 'static> Signal<T> {
    /// Returns a clone of the value and subscribes to it.
    #[track_caller]
    pub fn get(&self) -> T {
        self.with(T::clone)
    }

    #[track_caller]
    /// Returns a clone of the value without subscribing.
    pub fn get_untracked(&self) -> T {
        self.with_untracked(T::clone)
    }
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Signal<T> {}

impl<T> PartialEq for Signal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T> Eq for Signal<T> {}

impl<T> std::hash::Hash for Signal<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

/// Shows the current value (and subscribes when used inside an effect or a text closure),
/// so `format!("{count}")` and `ui!`'s `"Count: {count}"` are reactive.
impl<T: fmt::Display + 'static> fmt::Display for Signal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.with(|value| fmt::Display::fmt(value, f))
    }
}

impl<T> fmt::Debug for Signal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Signal").field(&self.id).finish()
    }
}

/// A value stored in the reactive arena without change tracking.
///
/// Useful for giving `Copy` closures access to non-`Copy` data (callbacks, caches, …)
/// whose lifetime should follow the current owner.
pub struct StoredValue<T>(Signal<T>);

impl<T: 'static> StoredValue<T> {
    /// Stores `value`, owned by the current owner.
    pub fn new(value: T) -> Self {
        Self(Signal::new(value))
    }

    #[track_caller]
    /// Borrows the stored value.
    pub fn with_value<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.0.with_untracked(f)
    }

    /// Borrows the stored value; `None` if disposed or mutably borrowed.
    pub fn try_with_value<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.0.try_with_untracked(f)
    }

    #[track_caller]
    /// Mutates the stored value (nobody is notified).
    pub fn update_value<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        self.try_update_value(f)
            .expect("stored value was disposed or already borrowed")
    }

    /// Mutates the stored value if it is still alive and available for writing.
    pub fn try_update_value<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let cell = self.0.cell()?;
        let mut value = cell.try_borrow_mut().ok()?;
        Some(f(&mut value))
    }
}

impl<T: Clone + 'static> StoredValue<T> {
    #[track_caller]
    /// Returns a clone of the stored value.
    pub fn get_value(&self) -> T {
        self.with_value(T::clone)
    }
}

impl<T> Clone for StoredValue<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for StoredValue<T> {}
