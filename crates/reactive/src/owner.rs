use std::any::TypeId;

use crate::runtime::{Kind, NodeId, with_runtime};

/// A scope that owns reactive nodes, cleanups, contexts and tasks.
///
/// Disposing an owner disposes everything created inside it. Components, `Show` branches
/// and list items each get their own owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Owner {
    id: NodeId,
}

impl Owner {
    /// Creates a new owner as a child of the current one.
    #[track_caller]
    pub fn new() -> Self {
        let origin = std::panic::Location::caller();
        let id = with_runtime(|rt| rt.create_node(Kind::Owner, None, Some(origin)));
        Self { id }
    }

    /// Creates a new owner without a parent. It lives until [`Owner::dispose`] is called.
    #[track_caller]
    pub fn new_root() -> Self {
        let origin = std::panic::Location::caller();
        let id = with_runtime(|rt| {
            rt.with_owner(None, || rt.create_node(Kind::Owner, None, Some(origin)))
        });
        Self { id }
    }

    #[cfg(feature = "devtools")]
    pub(crate) fn id(&self) -> NodeId {
        self.id
    }

    /// Returns the current owner, if any.
    pub fn current() -> Option<Self> {
        with_runtime(|rt| rt.owner()).map(|id| Self { id })
    }

    /// Runs `f` with this owner as the current owner and without tracking.
    pub fn with<R>(&self, f: impl FnOnce() -> R) -> R {
        with_runtime(|rt| rt.with_owner(Some(self.id), || rt.with_observer(None, f)))
    }

    /// Whether this owner was disposed.
    pub fn is_disposed(&self) -> bool {
        !with_runtime(|rt| rt.exists(self.id))
    }

    /// Disposes the owner and everything it owns (runs cleanups, aborts tasks).
    pub fn dispose(self) {
        with_runtime(|rt| rt.batch(|| rt.dispose(self.id)));
    }
}

impl Default for Owner {
    fn default() -> Self {
        Self::new()
    }
}

/// Runs `f` inside a fresh root owner and returns its result together with the owner.
pub fn create_root<R>(f: impl FnOnce() -> R) -> (R, Owner) {
    let owner = Owner::new_root();
    (owner.with(f), owner)
}

/// Registers `f` to run when the current owner is disposed or re-run.
/// Its own signals are still available during cleanup. Child scopes and effects
/// have already been disposed.
pub fn on_cleanup(f: impl FnOnce() + 'static) {
    with_runtime(|rt| rt.on_cleanup(Box::new(f)));
}

/// Runs `f` without subscribing to anything it reads.
pub fn untrack<R>(f: impl FnOnce() -> R) -> R {
    with_runtime(|rt| rt.with_observer(None, f))
}

/// Runs `f` and defers effects until it returns, so they see all writes at once.
pub fn batch<R>(f: impl FnOnce() -> R) -> R {
    with_runtime(|rt| rt.batch(f))
}

/// Makes `value` available to all descendants of the current owner via [`use_context`].
///
/// # Panics
///
/// Panics if there is no current owner.
pub fn provide_context<T: Clone + 'static>(value: T) {
    assert!(
        try_provide_context(value),
        "provide_context must be called inside an owner (component, root, effect)"
    );
}

/// Provides a context if a live owner is current, returning whether it was installed.
pub fn try_provide_context<T: Clone + 'static>(value: T) -> bool {
    with_runtime(|rt| rt.provide_context(std::rc::Rc::new(value), TypeId::of::<T>()))
}

/// Looks up a context value provided by the current owner or one of its ancestors.
pub fn use_context<T: Clone + 'static>() -> Option<T> {
    with_runtime(|rt| rt.use_context::<T>())
}

/// Like [`use_context`], but panics with a helpful message if the context is missing.
#[track_caller]
pub fn expect_context<T: Clone + 'static>() -> T {
    use_context().unwrap_or_else(|| {
        panic!(
            "context of type `{}` was not provided",
            std::any::type_name::<T>()
        )
    })
}
