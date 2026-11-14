//! Frame bookkeeping: how many frames were painted, and whether a widget asked for another
//! frame right away (animations).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll, Waker};

static PAINTED: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static REQUESTED: Cell<bool> = const { Cell::new(false) };
    static FIRST_DONE: Cell<bool> = const { Cell::new(false) };
    static FIRST_WAKERS: RefCell<Vec<Waker>> = const { RefCell::new(Vec::new()) };
    static IDLE_WAKERS: RefCell<VecDeque<Waker>> = const { RefCell::new(VecDeque::new()) };
}

/// Called by the host whenever it draws a frame.
pub(crate) fn painted() {
    PAINTED.fetch_add(1, Ordering::Relaxed);
    first_frame_reached();
}

/// The first frame is on screen: wakes what waited for it.
pub(crate) fn first_frame_reached() {
    if !FIRST_DONE.with(|d| d.replace(true)) {
        for waker in FIRST_WAKERS.with(|w| std::mem::take(&mut *w.borrow_mut())) {
            waker.wake();
        }
    }
}

/// The host calls this when no frame is due: lets the next waiting [`idle`] future go on.
/// One at a time, so a long queue of idle tasks doesn't delay a frame that becomes due.
pub(crate) fn wake_idle() {
    if !FIRST_DONE.with(|d| d.get()) {
        return;
    }
    if let Some(waker) = IDLE_WAKERS.with(|w| w.borrow_mut().pop_front()) {
        waker.wake();
    }
}

/// Whether tasks are waiting for an idle moment (the test harness keeps pumping for them).
#[cfg(feature = "testing")]
pub(crate) fn has_idle_waiters() -> bool {
    IDLE_WAKERS.with(|w| !w.borrow().is_empty())
}

/// Waits until the first frame has been drawn. Use it in a task that must not compete with the
/// start (`first_frame().await; preload_icons()`); [`on_first_frame`] is the callback form.
pub fn first_frame() -> impl Future<Output = ()> {
    struct FirstFrame;
    impl Future for FirstFrame {
        type Output = ();
        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
            if FIRST_DONE.with(|d| d.get()) {
                Poll::Ready(())
            } else {
                FIRST_WAKERS.with(|w| w.borrow_mut().push(cx.waker().clone()));
                Poll::Pending
            }
        }
    }
    FirstFrame
}

/// Waits until the first frame has been drawn and no frame is due (nothing changed, no
/// animation running), one waiting task at a time. See [`spawn_idle`].
pub fn idle() -> impl Future<Output = ()> {
    struct Idle {
        queued: bool,
    }
    impl Future for Idle {
        type Output = ();
        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
            if self.queued {
                return Poll::Ready(());
            }
            self.queued = true;
            IDLE_WAKERS.with(|w| w.borrow_mut().push_back(cx.waker().clone()));
            Poll::Pending
        }
    }
    Idle { queued: false }
}

/// Runs `f` once, after the first frame has been drawn (right away if it already was), inside
/// the component that calls this. For work that the first screen doesn't need: preloading
/// icons, warming caches, reading a file.
pub fn on_first_frame(f: impl FnOnce() + 'static) {
    deltaui_reactive::spawn_local(async move {
        first_frame().await;
        f();
    });
}

/// Spawns a future that starts when the app is idle: after the first frame, and when no frame
/// is due. Several idle tasks start one after the other, each only when nothing is waiting to
/// be drawn, so work like loading one icon per app doesn't compete with the start or with a
/// scroll. Once started the future runs like any [`spawn_local`](deltaui_reactive::spawn_local)
/// task (it belongs to the current component and ends with it); split long work into steps
/// with `idle().await` between them.
pub fn spawn_idle(future: impl Future<Output = ()> + 'static) -> deltaui_reactive::TaskHandle {
    deltaui_reactive::spawn_local(async move {
        idle().await;
        future.await;
    })
}

/// The number of frames drawn so far. Windows only redraw when something changed, so sampling
/// this at a fixed rate gives the frame rate while the UI is busy (scrolling, dragging,
/// animating) and no change while it is idle.
pub fn frames_painted() -> u64 {
    PAINTED.load(Ordering::Relaxed)
}

/// Asks for another frame after this one (a spinner, a kinetic scroll).
pub fn request_frame() {
    REQUESTED.with(|r| r.set(true));
}

pub(crate) fn take_requested() -> bool {
    REQUESTED.with(|r| r.replace(false))
}
