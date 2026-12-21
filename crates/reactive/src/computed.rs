use std::any::Any;
use std::cell::RefCell;
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::runtime::{Computation, Kind, NodeId, with_runtime};

// --- MARK: Memo

/// A derived value that is recomputed only when its sources change, and only notifies
/// its own subscribers if the new value differs (`PartialEq`).
pub struct Memo<T> {
    id: NodeId,
    _marker: PhantomData<*const T>,
}

/// Creates a [`Memo`]. The computation runs immediately and then whenever a source changes.
///
/// Use a memo, not an `effect` that calls `set`, to mirror one signal into another: it is
/// computed lazily, never runs twice for the same change, and only notifies when the value differs.
///
/// ```
/// # use deltaui_reactive::*;
/// #[derive(Clone, Copy, PartialEq)]
/// enum Dialog { None, Open }
/// let dialog = Signal::new(Dialog::None);
/// // instead of: effect(move || open.set(dialog.get() != Dialog::None))
/// let open = memo(move || dialog.get() != Dialog::None);
/// assert!(!open.get());
/// dialog.set(Dialog::Open);
/// assert!(open.get());
/// ```
#[track_caller]
pub fn memo<T: PartialEq + 'static>(f: impl FnMut() -> T + 'static) -> Memo<T> {
    Memo::new(f)
}

struct MemoComputation<T, F> {
    f: F,
    value: Rc<RefCell<Option<T>>>,
}

impl<T: PartialEq, F: FnMut() -> T> Computation for MemoComputation<T, F> {
    fn run(&mut self) -> bool {
        let new = (self.f)();
        let mut value = self.value.borrow_mut();
        if value.as_ref() == Some(&new) {
            false
        } else {
            *value = Some(new);
            true
        }
    }
}

impl<T: PartialEq + 'static> Memo<T> {
    /// Creates a memo; the computation runs immediately.
    #[track_caller]
    pub fn new(f: impl FnMut() -> T + 'static) -> Self {
        let value = Rc::new(RefCell::new(None));
        let computation = Rc::new(RefCell::new(MemoComputation {
            f,
            value: value.clone(),
        }));
        let erased: Rc<dyn Any> = value;
        let origin = std::panic::Location::caller();
        let id = with_runtime(|rt| {
            rt.create_computed(Kind::Memo, Some(erased), computation, Some(origin))
        });
        Self {
            id,
            _marker: PhantomData,
        }
    }
}

impl<T: 'static> Memo<T> {
    /// Borrows the current value and subscribes to it; `None` if disposed.
    pub fn try_with<R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        let value = with_runtime(|rt| {
            rt.update_if_necessary(self.id);
            rt.track(self.id);
            rt.value(self.id)
        })?;
        let value = value
            .downcast::<RefCell<Option<T>>>()
            .unwrap_or_else(|_| unreachable!("memo value has unexpected type"));
        let value = value.try_borrow().ok()?;
        Some(f(value.as_ref()?))
    }

    #[track_caller]
    /// Borrows the current value and subscribes to it.
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.try_with(f)
            .expect("memo was disposed or read while being computed")
    }

    /// Borrows the (up-to-date) value without subscribing to it.
    #[track_caller]
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        crate::owner::untrack(|| self.with(f))
    }

    /// Gives the memo a name for the devtools, which then show its value. Costs nothing
    /// without deltaui's `devtools` feature.
    #[must_use]
    pub fn named(self, name: &'static str) -> Self
    where
        T: fmt::Debug,
    {
        #[cfg(feature = "devtools")]
        {
            let show: crate::inspect::Show = Rc::new(|value: &dyn Any| {
                let cell = value.downcast_ref::<RefCell<Option<T>>>()?;
                let value = cell.try_borrow().ok()?;
                value.as_ref().map(|v| format!("{v:?}"))
            });
            with_runtime(|rt| rt.devtools_name(self.id, name, Some(show)));
        }
        #[cfg(not(feature = "devtools"))]
        let _ = name;
        self
    }

    /// Disposes the memo; reading it afterwards panics.
    pub fn dispose(self) {
        with_runtime(|rt| rt.batch(|| rt.dispose(self.id)));
    }
}

impl<T: Clone + 'static> Memo<T> {
    #[track_caller]
    /// Returns a clone of the current value and subscribes to it.
    pub fn get(&self) -> T {
        self.with(T::clone)
    }

    #[track_caller]
    /// Returns a clone of the current value without subscribing.
    pub fn get_untracked(&self) -> T {
        self.with_untracked(T::clone)
    }
}

impl<T> Clone for Memo<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Memo<T> {}

impl<T> fmt::Debug for Memo<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Memo").field(&self.id).finish()
    }
}

// --- MARK: Effect

/// A side effect that re-runs whenever a signal or memo it read changes.
///
/// Effects own everything created while they run: nested effects, signals, cleanups
/// and spawned tasks are disposed before each re-run and when the effect is disposed.
#[derive(Clone, Copy, Debug)]
pub struct Effect {
    id: NodeId,
}

/// Creates an [`Effect`] and runs it immediately.
#[track_caller]
pub fn effect(f: impl FnMut() + 'static) -> Effect {
    Effect::new(f)
}

struct EffectComputation<F>(F);

impl<F: FnMut()> Computation for EffectComputation<F> {
    fn run(&mut self) -> bool {
        (self.0)();
        true
    }
}

impl Effect {
    /// Creates an effect and runs it immediately.
    #[track_caller]
    pub fn new(f: impl FnMut() + 'static) -> Self {
        let origin = std::panic::Location::caller();
        let computation = Rc::new(RefCell::new(EffectComputation(f)));
        let id =
            with_runtime(|rt| rt.create_computed(Kind::Effect, None, computation, Some(origin)));
        Self { id }
    }

    /// Like [`Effect::new`], but the closure receives the value returned by its previous run.
    #[track_caller]
    pub fn with_prev<T: 'static>(mut f: impl FnMut(Option<T>) -> T + 'static) -> Self {
        let mut prev = None;
        Self::new(move || prev = Some(f(prev.take())))
    }

    /// Stops the effect and disposes everything it owns.
    pub fn dispose(self) {
        with_runtime(|rt| rt.batch(|| rt.dispose(self.id)));
    }
}

/// Shows the current value (subscribing like [`Memo::get`]).
impl<T: fmt::Display + PartialEq + 'static> fmt::Display for Memo<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.with(|value| fmt::Display::fmt(value, f))
    }
}
