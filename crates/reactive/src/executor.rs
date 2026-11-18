//! A single-threaded executor that is driven by the UI event loop.
//!
//! The platform layer installs a wake handler with [`set_wake_handler`]. Whenever a task is
//! woken (possibly from another thread) or a closure is sent via [`UiDispatcher`], the
//! handler is called; the event loop should then call [`run_tasks`] on the UI thread.

use std::cell::{Cell, RefCell};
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
/// Spawned while a component is built (in its body, an effect, a resource), the task belongs
/// to the current owner: it is aborted when that owner is disposed or re-runs. While polled,
/// the task runs inside its owner (so [`use_context`] works) and signal writes are batched.
///
/// Spawned by an event handler (a click, a key, a submit; see [`run_handler`]), the task runs
/// to its end even when the handler's component goes away meanwhile, like the click that
/// started it: a dialog's "Save" can save and close the dialog. It still sees the component's
/// contexts while the component lives.
///
/// To tie work started by a handler to a component, call [`spawn_in`] with its owner, or keep
/// the [`TaskHandle`] and abort it in an [`on_cleanup`](crate::on_cleanup).
///
/// [`use_context`]: crate::use_context
pub fn spawn_local(future: impl Future<Output = ()> + 'static) -> TaskHandle {
    let owner = Owner::current();
    let from_handler = owner.is_some() && HANDLER_OWNER.with(Cell::get) == owner;
    spawn_task(owner, !from_handler, future)
}

thread_local! {
    /// The owner of the event handler that is running, see [`run_handler`].
    static HANDLER_OWNER: Cell<Option<Owner>> = const { Cell::new(None) };
}

/// Runs the event handler `f` inside `owner` (the component it was attached in), so contexts,
/// `on_cleanup` and the window of the component are available in it. Tasks that `f` spawns with
/// [`spawn_local`] directly (not from a component it builds) keep running when `owner` is
/// disposed. The UI calls this for every handler; custom widgets get it through the tree.
pub fn run_handler<R>(owner: Owner, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Owner>);
    impl Drop for Restore {
        fn drop(&mut self) {
            HANDLER_OWNER.with(|h| h.set(self.0));
        }
    }
    let _restore = Restore(HANDLER_OWNER.with(|h| h.replace(Some(owner))));
    owner.with(f)
}

/// Spawns a future that ends with the current owner, also when called from an event handler
/// (unlike [`spawn_local`]): for timers, which call back into the component that set them.
pub(crate) fn spawn_owned(future: impl Future<Output = ()> + 'static) -> TaskHandle {
    spawn_task(Owner::current(), true, future)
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
        let mut state = self.state.lock().unwrap();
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
        self.state.lock().unwrap().senders += 1;
        Self {
            state: self.state.clone(),
        }
    }
}

impl<T> Drop for UiSender<T> {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap();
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
            let mut state = self.state.lock().unwrap();
            if let Some(value) = state.queue.pop_front() {
                return Poll::Ready(Some(value));
            }
            if state.senders == 0 {
                return Poll::Ready(None);
            }
            state.waker = Some(cx.waker().clone());
            Poll::Pending
        })
    }

    /// The next value if one is queued.
    pub fn try_recv(&mut self) -> Option<T> {
        self.state.lock().unwrap().queue.pop_front()
    }
}

impl<T> Drop for UiReceiver<T> {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap();
        state.receiver_alive = false;
        state.queue.clear();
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
