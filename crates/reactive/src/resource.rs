use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use crate::computed::Effect;
use crate::executor::spawn_local;
use crate::owner::{Owner, batch, on_cleanup, provide_context, untrack, use_context};
use crate::signal::{Signal, StoredValue};

// --- MARK: Resource

/// Async data derived from reactive inputs.
///
/// Whenever the source changes, the fetcher runs again and the previous, still running
/// fetch is cancelled. While reloading, the last value stays available.
pub struct Resource<T> {
    value: Signal<Option<T>>,
    loading: Signal<bool>,
    version: Signal<u64>,
}

/// Creates a [`Resource`] that re-fetches whenever `source` changes.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui_reactive::*;
/// # mod api { pub async fn fetch_user(id: u32) -> String { String::new() } }
/// # fn main() { let _ = {
/// # let user_id = signal(1_u32);
/// let user = resource(move || user_id.get(), |id| async move { api::fetch_user(id).await });
/// # }; }
/// ```
pub fn resource<S, T, Fut>(
    source: impl Fn() -> S + 'static,
    fetcher: impl Fn(S) -> Fut + 'static,
) -> Resource<T>
where
    S: 'static,
    T: 'static,
    Fut: Future<Output = T> + 'static,
{
    let value = Signal::new(None);
    let loading = Signal::new(false);
    let version = Signal::new(0u64);
    // Report loading state to the nearest suspense boundary.
    if let Some(suspense) = use_context::<SuspenseContext>() {
        // A batched disposal may precede the effect that observes the last
        // change to loading. Undo only the contribution actually published.
        let counted = Rc::new(std::cell::Cell::new(false));
        let current = counted.clone();
        Effect::new(move || {
            let is_loading = loading.get();
            if current.replace(is_loading) != is_loading {
                suspense.pending.try_update(|p| {
                    if is_loading {
                        *p += 1
                    } else {
                        *p = p.saturating_sub(1)
                    }
                });
            }
        });
        on_cleanup(move || {
            if counted.get() {
                suspense.pending.try_update(|p| *p = p.saturating_sub(1));
            }
        });
    }
    Effect::new(move || {
        version.with(|_| ());
        let input = source();
        if loading.try_update(|l| *l = true).is_none() {
            return;
        }
        let future = untrack(|| fetcher(input));
        // Owned by this effect: aborted automatically on the next run.
        spawn_local(async move {
            let result = future.await;
            batch(|| {
                // Disposing the owner inside the final poll cancels future polls
                // but cannot interrupt this one.
                value.try_update(|v| *v = Some(result));
                loading.try_update(|l| *l = false);
            });
        });
    });
    Resource {
        value,
        loading,
        version,
    }
}

impl<T: 'static> Resource<T> {
    /// Borrows the latest value (`None` until the first fetch finished).
    pub fn with<R>(&self, f: impl FnOnce(Option<&T>) -> R) -> R {
        self.value.with(|v| f(v.as_ref()))
    }

    /// Whether a fetch is running (reactive).
    pub fn loading(&self) -> bool {
        self.loading.get()
    }

    /// Runs the fetcher again with the current source value.
    pub fn refetch(&self) {
        self.version.update(|v| *v += 1);
    }

    /// Overwrites the value locally (e.g. for optimistic updates).
    pub fn set(&self, value: T) {
        self.value.set(Some(value));
    }
}

impl<T: Clone + 'static> Resource<T> {
    /// A clone of the latest value (`None` until the first fetch finished).
    pub fn get(&self) -> Option<T> {
        self.value.get()
    }
}

impl<T> Clone for Resource<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Resource<T> {}

// --- MARK: Suspense

/// Counts the resources below a suspense boundary that are still loading.
/// Provided as a context by `suspense` views; resources register automatically.
#[derive(Clone, Copy)]
pub struct SuspenseContext {
    pending: Signal<usize>,
}

impl SuspenseContext {
    /// Creates a boundary and provides it to the current owner's descendants.
    pub fn provide() -> Self {
        let ctx = Self {
            pending: Signal::new(0),
        };
        provide_context(ctx);
        ctx
    }

    /// Number of resources currently loading.
    pub fn pending(&self) -> usize {
        self.pending.get()
    }
}

// --- MARK: Action

type ActionFn<I, O> = Rc<dyn Fn(I) -> Pin<Box<dyn Future<Output = O>>>>;
type ResultFns<O> = Vec<(Option<Owner>, Rc<dyn Fn(&O)>)>;

/// An async operation triggered explicitly, e.g. by a button (Solid's `action`).
pub struct Action<I, O> {
    run: StoredValue<ActionFn<I, O>>,
    on_result: StoredValue<ResultFns<O>>,
    pending: Signal<usize>,
    value: Signal<Option<O>>,
    owner: Option<Owner>,
}

/// Creates an [`Action`].
pub fn action<I, O, Fut>(f: impl Fn(I) -> Fut + 'static) -> Action<I, O>
where
    I: 'static,
    O: 'static,
    Fut: Future<Output = O> + 'static,
{
    let run: ActionFn<I, O> = Rc::new(move |input| Box::pin(f(input)));
    Action {
        run: StoredValue::new(run),
        on_result: StoredValue::new(Vec::new()),
        pending: Signal::new(0),
        value: Signal::new(None),
        owner: Owner::current(),
    }
}

impl<I: 'static, O: 'static> Action<I, O> {
    /// Starts the action. Several dispatches may run concurrently.
    pub fn dispatch(&self, input: I) {
        let Some(run) = self.run.try_with_value(Rc::clone) else {
            return;
        };
        let future = run(input);
        let (pending, value, on_result) = (self.pending, self.value, self.on_result);
        if pending.try_update(|p| *p += 1).is_none() || pending.is_disposed() {
            return;
        }
        let task = async move {
            let result = future.await;
            let callbacks = on_result.try_with_value(|c| c.clone()).unwrap_or_default();
            for (subscriber, f) in callbacks {
                if pending.is_disposed() {
                    return;
                }
                match subscriber {
                    Some(o) if o.is_disposed() => continue,
                    Some(o) => o.with(|| f(&result)),
                    None => f(&result),
                }
            }
            batch(|| {
                value.try_update(|v| *v = Some(result));
                pending.try_update(|p| *p = p.saturating_sub(1));
            });
        };
        // A short-lived dispatcher must not cancel another scope's action.
        match self.owner {
            Some(owner) => crate::executor::spawn_in(owner, task),
            None => crate::executor::spawn_detached(task),
        };
    }

    /// Calls `f` with the result of every dispatch when it finishes (a toast, navigation),
    /// before [`value`](Self::value) changes. Returns the action, so it can be chained after
    /// [`action`]. The callback ends with the scope that registered it.
    pub fn on_result(self, f: impl Fn(&O) + 'static) -> Self {
        let owner = Owner::current();
        let callbacks = self.on_result;
        let callback: Rc<dyn Fn(&O)> = Rc::new(f);
        if callbacks
            .try_update_value(|c| c.push((owner, callback.clone())))
            .is_none()
        {
            return self;
        }
        if owner.is_some() && owner != self.owner {
            let callback = Rc::downgrade(&callback);
            on_cleanup(move || {
                let Some(callback) = callback.upgrade() else {
                    return;
                };
                callbacks.try_update_value(|c| c.retain(|(_, f)| !Rc::ptr_eq(f, &callback)));
            });
        }
        self
    }

    /// Whether a dispatch is still running (reactive).
    pub fn pending(&self) -> bool {
        self.pending.get() > 0
    }

    /// Borrows the result of the most recently finished dispatch.
    pub fn with_value<R>(&self, f: impl FnOnce(Option<&O>) -> R) -> R {
        self.value.with(|v| f(v.as_ref()))
    }
}

impl<I: 'static, O: Clone + 'static> Action<I, O> {
    /// A clone of the result of the most recently finished dispatch.
    pub fn value(&self) -> Option<O> {
        self.value.get()
    }
}

impl<I, O> Clone for Action<I, O> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<I, O> Copy for Action<I, O> {}
