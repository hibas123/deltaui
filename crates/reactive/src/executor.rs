//! A single-threaded executor that is driven by the UI event loop.
//!
//! The platform layer installs a wake handler with [`set_wake_handler`]. Whenever a task is
//! woken (possibly from another thread) or a closure is sent via [`UiDispatcher`], the
//! handler is called; the event loop should then call [`run_tasks`] on the UI thread.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};

use slotmap::{SlotMap, new_key_type};

use crate::owner::{Owner, batch, on_cleanup};
use crate::signal::Signal;

new_key_type! {
    struct TaskId;
}

type WakeHandler = Arc<dyn Fn() + Send + Sync>;
type RemoteFn = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Shared {
    ready: Mutex<VecDeque<TaskId>>,
    remote: Mutex<Vec<RemoteFn>>,
    wake_handler: Mutex<Option<WakeHandler>>,
}

impl Shared {
    fn notify(&self) {
        let handler = self.wake_handler.lock().unwrap().clone();
        if let Some(handler) = handler {
            handler();
        }
    }
}

struct TaskWaker {
    id: TaskId,
    shared: Arc<Shared>,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.shared.ready.lock().unwrap().push_back(self.id);
        self.shared.notify();
    }
}

struct Task {
    /// `None` while the task is being polled.
    future: Option<Pin<Box<dyn Future<Output = ()>>>>,
    owner: Option<Owner>,
    waker: Waker,
}

struct Executor {
    tasks: RefCell<SlotMap<TaskId, Task>>,
    shared: Arc<Shared>,
}

thread_local! {
    static EXECUTOR: Executor = Executor {
        tasks: RefCell::new(SlotMap::with_key()),
        shared: Arc::default(),
    };
}

/// Installs the callback used to wake the event loop. It may be called from any thread
/// and should be cheap; coalescing repeated wake-ups is up to the handler.
pub fn set_wake_handler(handler: impl Fn() + Send + Sync + 'static) {
    EXECUTOR.with(|ex| *ex.shared.wake_handler.lock().unwrap() = Some(Arc::new(handler)));
}

/// Handle to a spawned task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskHandle {
    id: TaskId,
}

impl TaskHandle {
    /// Cancels the task by dropping its future.
    pub fn abort(self) {
        let removed = EXECUTOR.with(|ex| ex.tasks.borrow_mut().remove(self.id));
        drop(removed);
    }

    /// Whether the task completed or was aborted.
    pub fn is_finished(self) -> bool {
        EXECUTOR.with(|ex| !ex.tasks.borrow().contains_key(self.id))
    }
}

/// Spawns a future on the UI thread.
///
/// The task belongs to the current owner: it is aborted when that owner is disposed or
/// re-runs. While polled, the task runs inside its owner (so [`use_context`] works) and
/// signal writes are batched.
///
/// **Work that must outlive a dialog, a `Show` branch or a list item** (saving something, then
/// refreshing the page) must not be spawned from inside it: closing it cancels the task. Use
/// [`spawn_detached`], or [`spawn_in`] with the owner that should keep it.
///
/// [`use_context`]: crate::use_context
pub fn spawn_local(future: impl Future<Output = ()> + 'static) -> TaskHandle {
    spawn_owned(Owner::current(), future)
}

/// Spawns a future that belongs to no owner: it runs until it finishes or is
/// [aborted](TaskHandle::abort), whatever view started it. It has no context
/// ([`use_context`](crate::use_context) finds nothing) and its signals must outlive it.
pub fn spawn_detached(future: impl Future<Output = ()> + 'static) -> TaskHandle {
    spawn_owned(None, future)
}

/// Spawns a future owned by `owner`: it is aborted when `owner` is disposed, and runs inside it
/// (so its contexts are available), no matter where `spawn_in` is called from. Capture
/// `Owner::current()` where the long-lived owner is current (the app's root, say) to use it
/// later from a dialog.
pub fn spawn_in(owner: Owner, future: impl Future<Output = ()> + 'static) -> TaskHandle {
    owner.with(|| spawn_local(future))
}

fn spawn_owned(owner: Option<Owner>, future: impl Future<Output = ()> + 'static) -> TaskHandle {
    let id = EXECUTOR.with(|ex| {
        let shared = ex.shared.clone();
        let id = ex.tasks.borrow_mut().insert_with_key(|id| Task {
            future: Some(Box::pin(future)),
            owner,
            waker: Waker::from(Arc::new(TaskWaker { id, shared })),
        });
        ex.shared.ready.lock().unwrap().push_back(id);
        ex.shared.notify();
        id
    });
    let handle = TaskHandle { id };
    if owner.is_some() {
        on_cleanup(move || handle.abort());
    }
    handle
}

/// Polls all ready tasks and runs closures sent from other threads, until nothing is left.
/// Call this from the event loop after the wake handler fired.
pub fn run_tasks() {
    EXECUTOR.with(|ex| {
        loop {
            let remote = std::mem::take(&mut *ex.shared.remote.lock().unwrap());
            let had_remote = !remote.is_empty();
            if had_remote {
                batch(|| remote.into_iter().for_each(|f| f()));
            }

            let next = ex.shared.ready.lock().unwrap().pop_front();
            let Some(id) = next else {
                if had_remote {
                    continue;
                }
                break;
            };

            let taken = ex.tasks.borrow_mut().get_mut(id).and_then(|task| {
                let future = task.future.take()?;
                Some((future, task.owner, task.waker.clone()))
            });
            let Some((mut future, owner, waker)) = taken else {
                continue;
            };

            let mut cx = Context::from_waker(&waker);
            let poll = || batch(|| future.as_mut().poll(&mut cx));
            let result = match owner {
                Some(owner) if !owner.is_disposed() => owner.with(poll),
                _ => crate::owner::untrack(poll),
            };

            let finished = {
                let mut tasks = ex.tasks.borrow_mut();
                match (result, tasks.get_mut(id)) {
                    (Poll::Pending, Some(task)) => {
                        task.future = Some(future);
                        None
                    }
                    (Poll::Ready(()), Some(_)) => tasks.remove(id).map(|_| future),
                    // Aborted while being polled.
                    (_, None) => Some(future),
                }
            };
            drop(finished);
        }
    });
}

/// Returns `true` if there are tasks or remote closures waiting to run.
pub fn has_pending_work() -> bool {
    EXECUTOR.with(|ex| {
        !ex.shared.ready.lock().unwrap().is_empty() || !ex.shared.remote.lock().unwrap().is_empty()
    })
}

// --- MARK: Cross-thread

/// A `Send + Sync` handle that runs closures on the UI thread.
#[derive(Clone)]
pub struct UiDispatcher {
    shared: Arc<Shared>,
}

impl UiDispatcher {
    /// Returns a dispatcher for the current (UI) thread.
    pub fn current() -> Self {
        EXECUTOR.with(|ex| Self {
            shared: ex.shared.clone(),
        })
    }

    /// Queues `f` to run on the UI thread during the next [`run_tasks`].
    pub fn dispatch(&self, f: impl FnOnce() + Send + 'static) {
        self.shared.remote.lock().unwrap().push(Box::new(f));
        self.shared.notify();
    }
}

/// Writes a [`Signal`] from any thread. Writes are applied on the UI thread.
pub struct RemoteSetter<T> {
    signal_id: crate::runtime::NodeId,
    dispatcher: UiDispatcher,
    _marker: PhantomData<fn(T)>,
}

impl<T: 'static> Signal<T> {
    /// Returns a `Send` handle that can set this signal from other threads.
    pub fn remote_setter(&self) -> RemoteSetter<T> {
        RemoteSetter {
            signal_id: self.id,
            dispatcher: UiDispatcher::current(),
            _marker: PhantomData,
        }
    }
}

impl<T: Send + 'static> RemoteSetter<T> {
    /// Sets the signal. Ignored if the signal was disposed in the meantime.
    pub fn set(&self, value: T) {
        let id = self.signal_id;
        self.dispatcher.dispatch(move || {
            Signal::<T>::from_id(id).try_update(|v| *v = value);
        });
    }
}

impl<T> Clone for RemoteSetter<T> {
    fn clone(&self) -> Self {
        Self {
            signal_id: self.signal_id,
            dispatcher: self.dispatcher.clone(),
            _marker: PhantomData,
        }
    }
}

// --- MARK: Helpers

#[cfg(not(target_arch = "wasm32"))]
static BLOCKING_IN_FLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Whether an [`unblock`]ed function is still running on its thread. Kept out of
/// [`has_pending_work`] (an event loop must be able to sleep while one runs); tests use it to
/// wait for results.
#[cfg(not(target_arch = "wasm32"))]
pub fn has_blocking_work() -> bool {
    BLOCKING_IN_FLIGHT.load(std::sync::atomic::Ordering::SeqCst) > 0
}

/// Runs a blocking function on a new thread and awaits its result.
#[cfg(not(target_arch = "wasm32"))]
pub fn unblock<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = T> {
    struct State<T> {
        result: Option<T>,
        waker: Option<Waker>,
    }
    let state = Arc::new(Mutex::new(State {
        result: None,
        waker: None,
    }));
    let thread_state = state.clone();
    BLOCKING_IN_FLIGHT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        let result = f();
        let mut state = thread_state.lock().unwrap();
        state.result = Some(result);
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
        // After the wake: the result is queued by now, so pump sees the task as ready.
        BLOCKING_IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    });
    std::future::poll_fn(move |cx| {
        let mut state = state.lock().unwrap();
        match state.result.take() {
            Some(result) => Poll::Ready(result),
            None => {
                state.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    })
}

/// Yields once to the executor, letting other tasks run.
pub async fn yield_now() {
    let mut yielded = false;
    std::future::poll_fn(move |cx| {
        if yielded {
            Poll::Ready(())
        } else {
            yielded = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    })
    .await;
}
