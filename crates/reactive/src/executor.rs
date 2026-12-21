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

// Only queues, counters and optional wake handlers live behind these locks.
// Keep shutdown and channel destructors usable after an interrupted operation.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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
        let handler = lock(&self.wake_handler).clone();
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
        lock(&self.shared.ready).push_back(self.id);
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
    let old = EXECUTOR.with(|ex| lock(&ex.shared.wake_handler).replace(Arc::new(handler)));
    drop(old);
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

/// Spawns a future on the UI thread. It belongs to the current owner: it is aborted when that
/// owner is disposed or re-runs. While polled, the task runs inside its owner (so
/// [`use_context`] works) and signal writes are batched.
///
/// That holds for a task an event handler spawns too (a click, a key, a submit; see
/// [`run_handler`]): it ends with the handler's component, so the code after an `.await` never
/// meets that component's signals disposed. Work that must finish after the component is gone
/// (a "Save" that also closes its dialog) goes to [`spawn_detached`], or to [`spawn_in`] with a
/// longer-lived owner.
///
/// [`use_context`]: crate::use_context
pub fn spawn_local(future: impl Future<Output = ()> + 'static) -> TaskHandle {
    spawn_task(Owner::current(), true, future)
}

/// Runs the event handler `f` inside `owner` (the component it was attached in), so contexts,
/// `on_cleanup` and the window of the component are available in it, and the tasks it spawns
/// with [`spawn_local`] belong to it. The UI calls this for every handler; custom widgets get it
/// through the tree.
pub fn run_handler<R>(owner: Owner, f: impl FnOnce() -> R) -> R {
    owner.with(f)
}

/// Spawns a future that belongs to no owner: it runs until it finishes or is
/// [aborted](TaskHandle::abort), whatever view started it. It has no context
/// ([`use_context`](crate::use_context) finds nothing) and its signals must outlive it.
pub fn spawn_detached(future: impl Future<Output = ()> + 'static) -> TaskHandle {
    spawn_task(None, false, future)
}

/// Spawns a future owned by `owner`: it is aborted when `owner` is disposed, and runs inside it
/// (so its contexts are available), no matter where `spawn_in` is called from. Capture
/// `Owner::current()` where the long-lived owner is current (the app's root, say) to use it
/// later from a dialog.
pub fn spawn_in(owner: Owner, future: impl Future<Output = ()> + 'static) -> TaskHandle {
    owner.with(|| spawn_task(Some(owner), true, future))
}

/// Spawns `future`, polled inside `owner`; `abort_with_owner` ties its life to the owner.
fn spawn_task(
    owner: Option<Owner>,
    abort_with_owner: bool,
    future: impl Future<Output = ()> + 'static,
) -> TaskHandle {
    if owner.is_some_and(|o| o.is_disposed()) {
        return TaskHandle {
            id: TaskId::default(),
        };
    }
    let id = EXECUTOR.with(|ex| {
        let shared = ex.shared.clone();
        let id = ex.tasks.borrow_mut().insert_with_key(|id| Task {
            future: Some(Box::pin(future)),
            owner,
            waker: Waker::from(Arc::new(TaskWaker { id, shared })),
        });
        lock(&ex.shared.ready).push_back(id);
        ex.shared.notify();
        id
    });
    let handle = TaskHandle { id };
    if owner.is_some() && abort_with_owner {
        on_cleanup(move || handle.abort());
    }
    handle
}

/// Polls all ready tasks and runs closures sent from other threads, until nothing is left.
/// Call this from the event loop after the wake handler fired.
pub fn run_tasks() {
    EXECUTOR.with(|ex| {
        loop {
            let remote = std::mem::take(&mut *lock(&ex.shared.remote));
            let had_remote = !remote.is_empty();
            if had_remote {
                batch(|| remote.into_iter().for_each(|f| f()));
            }

            let next = lock(&ex.shared.ready).pop_front();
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
                Some(owner) if owner.is_disposed() => Poll::Ready(()),
                Some(owner) => owner.with(poll),
                None => crate::runtime::with_runtime(|rt| {
                    rt.with_owner(None, || crate::owner::untrack(poll))
                }),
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
    EXECUTOR.with(|ex| !lock(&ex.shared.ready).is_empty() || !lock(&ex.shared.remote).is_empty())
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
        lock(&self.shared.remote).push(Box::new(f));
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

// --- MARK: Channel

struct ChannelState<T> {
    queue: VecDeque<T>,
    waker: Option<Waker>,
    senders: usize,
    receiver_alive: bool,
}

/// The sending half of [`ui_channel`]: `Send`, `Clone`, usable from any thread.
pub struct UiSender<T> {
    state: Arc<Mutex<ChannelState<T>>>,
}

/// The receiving half of [`ui_channel`]: awaited on the UI executor (`spawn_local`).
pub struct UiReceiver<T> {
    state: Arc<Mutex<ChannelState<T>>>,
}

/// A channel from any thread into a UI task: worker threads `send`, a task started with
/// [`spawn_local`] awaits `recv`, and the UI runs only when something arrived (no polling
/// timer).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui_reactive::*;
/// # fn main() { let _ = {
/// # let status = signal(String::new());
/// let (tx, mut rx) = ui_channel::<String>();
/// std::thread::spawn(move || { tx.send("done".into()).ok(); });
/// spawn_local(async move {
///     while let Some(message) = rx.recv().await {
///         status.set(message);
///     }
/// });
/// # }; }
/// ```
///
/// `recv` yields `None` once every sender is dropped and the queue is empty.
pub fn ui_channel<T: Send + 'static>() -> (UiSender<T>, UiReceiver<T>) {
    let state = Arc::new(Mutex::new(ChannelState {
        queue: VecDeque::new(),
        waker: None,
        senders: 1,
        receiver_alive: true,
    }));
    (
        UiSender {
            state: state.clone(),
        },
        UiReceiver { state },
    )
}

impl<T> UiSender<T> {
    /// Queues `value` and wakes the receiving task. Gives it back if the receiver is gone.
    pub fn send(&self, value: T) -> Result<(), T> {
        let mut state = lock(&self.state);
        if !state.receiver_alive {
            return Err(value);
        }
        state.queue.push_back(value);
        if let Some(waker) = state.waker.take() {
            drop(state);
            waker.wake();
        }
        Ok(())
    }
}

impl<T> Clone for UiSender<T> {
    fn clone(&self) -> Self {
        lock(&self.state).senders += 1;
        Self {
            state: self.state.clone(),
        }
    }
}

impl<T> Drop for UiSender<T> {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        state.senders -= 1;
        if state.senders == 0
            && let Some(waker) = state.waker.take()
        {
            drop(state);
            waker.wake();
        }
    }
}

impl<T> UiReceiver<T> {
    /// The next value, waiting for one; `None` when all senders are gone.
    pub fn recv(&mut self) -> impl Future<Output = Option<T>> + '_ {
        std::future::poll_fn(move |cx| {
            let mut state = lock(&self.state);
            if let Some(value) = state.queue.pop_front() {
                return Poll::Ready(Some(value));
            }
            if state.senders == 0 {
                return Poll::Ready(None);
            }
            let old = state.waker.replace(cx.waker().clone());
            drop(state);
            drop(old);
            Poll::Pending
        })
    }

    /// The next value if one is queued.
    pub fn try_recv(&mut self) -> Option<T> {
        lock(&self.state).queue.pop_front()
    }
}

impl<T> Drop for UiReceiver<T> {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        state.receiver_alive = false;
        // Destructors can send to this channel again.
        let queued = std::mem::take(&mut state.queue);
        drop(state);
        drop(queued);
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
///
/// # Panics
/// If the thread cannot start or exits without a result. Use [`try_unblock`]
/// to handle these errors.
#[cfg(not(target_arch = "wasm32"))]
pub fn unblock<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = T> {
    let task = try_unblock(f);
    async move { task.await.expect("blocking task failed") }
}

/// Runs a blocking function on a new thread. Returns an error if the thread
/// could not start or exited without producing a result (e.g. it panicked).
#[cfg(not(target_arch = "wasm32"))]
pub fn try_unblock<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = std::io::Result<T>> {
    struct InFlight;
    impl Drop for InFlight {
        fn drop(&mut self) {
            BLOCKING_IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    let (tx, mut rx) = ui_channel();
    BLOCKING_IN_FLIGHT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let guard = InFlight;
    let started = std::thread::Builder::new().spawn(move || {
        // Close the channel (waking the UI) before the harness sees idle,
        // including on unwind. A failed spawn also drops the guard.
        let _guard = guard;
        let sender = tx;
        let _ = sender.send(f());
    });
    async move {
        started?;
        rx.recv()
            .await
            .ok_or_else(|| std::io::Error::other("blocking task exited without a result"))
    }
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
