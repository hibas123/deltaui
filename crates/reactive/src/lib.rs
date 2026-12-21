//! Fine-grained reactivity in the style of SolidJS.
//!
//! - [`Signal`]: a reactive value. `Copy`, so it can be moved into closures freely.
//! - [`Memo`]: a cached derived value.
//! - [`Effect`]: a side effect that re-runs when its dependencies change.
//! - [`Owner`]: a scope; disposing it cleans up everything created inside.
//! - [`spawn_local`], [`Resource`], [`Action`]: async integration.
//!
//! The reactive graph is thread-local and meant to live on the UI thread.

#![warn(missing_docs)]

mod binding;
mod computed;
mod executor;
#[cfg(feature = "devtools")]
pub mod inspect;
mod owner;
mod reactive_value;
mod resource;
mod runtime;
mod signal;
mod store;
mod time;

pub use binding::Binding;
pub use computed::{Effect, Memo, effect, memo};
pub use executor::{
    RemoteSetter, TaskHandle, UiDispatcher, UiReceiver, UiSender, has_pending_work, run_handler,
    run_tasks, set_wake_handler, spawn_detached, spawn_in, spawn_local, ui_channel, yield_now,
};
#[cfg(not(target_arch = "wasm32"))]
pub use executor::{has_blocking_work, try_unblock, unblock};
pub use owner::{
    Owner, batch, create_root, expect_context, on_cleanup, provide_context, try_provide_context,
    untrack, use_context,
};
pub use reactive_value::{IntoReactive, Reactive};
pub use resource::{Action, Resource, SuspenseContext, action, resource};
pub use runtime::{Stats, stats};
pub use signal::{Signal, StoredValue, signal};

/// Names a store's field for the devtools (`#[derive(Store)]` calls it); `show` formats the
/// value when the field's type is `Debug`.
#[doc(hidden)]
pub fn __store_field<T: 'static>(
    signal: &Signal<T>,
    name: &'static str,
    show: Option<fn(&T) -> String>,
) {
    #[cfg(feature = "devtools")]
    signal.name_with(name, show);
    #[cfg(not(feature = "devtools"))]
    let _ = (signal, name, show);
}
pub use store::{Store, StoreVec, store};
pub use time::{
    Easing, Instant, Lerp, Sleep, advance_clock, animate, animate_with, debounced, interval,
    interval_while, sleep, timeout, tween,
};

#[cfg(test)]
mod tests;
