//! Timers and animation helpers built on the executor.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use crate::computed::Effect;
use crate::executor::spawn_local;
use crate::owner::untrack;
use crate::signal::Signal;

// --- MARK: Clock

/// How far this thread's clock was moved ahead of the real one ([`advance_clock`]), in ns.
/// Shared with the timer thread, which wakes this thread's timers by it.
type Offset = std::sync::Arc<std::sync::atomic::AtomicU64>;

thread_local! {
    static OFFSET: Offset = Offset::default();
}

fn offset() -> Duration {
    Duration::from_nanos(OFFSET.with(|o| o.load(std::sync::atomic::Ordering::Relaxed)))
}

/// Moves this thread's clock ahead by `by`: [`Instant::now`] jumps, and timers and animations
/// that are due by then wake up. For tests (the harness lets time pass this way instead of
/// sleeping). Other threads keep the real time.
pub fn advance_clock(by: Duration) {
    OFFSET.with(|o| {
        o.fetch_add(by.as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
    });
    platform::wake_due();
}

/// A point in time, like `std::time::Instant` (and web-compatible on wasm), on this thread's
/// clock: real time, unless a test moved it ahead with [`advance_clock`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant(platform::Now);

impl Instant {
    /// The current time.
    pub fn now() -> Self {
        Self(platform::Now::now() + offset())
    }

    /// The time passed since `self` (zero if `self` is later).
    pub fn elapsed(&self) -> Duration {
        Self::now().saturating_duration_since(*self)
    }

    /// The time from `earlier` to `self` (zero if `earlier` is later).
    pub fn duration_since(&self, earlier: Instant) -> Duration {
        self.saturating_duration_since(earlier)
    }

    /// The time from `earlier` to `self`, or `None` if `earlier` is later.
    pub fn checked_duration_since(&self, earlier: Instant) -> Option<Duration> {
        self.0.checked_duration_since(earlier.0)
    }

    /// The time from `earlier` to `self` (zero if `earlier` is later).
    pub fn saturating_duration_since(&self, earlier: Instant) -> Duration {
        self.0.saturating_duration_since(earlier.0)
    }

    /// `self + duration`, or `None` on overflow.
    pub fn checked_add(&self, duration: Duration) -> Option<Instant> {
        self.0.checked_add(duration).map(Self)
    }

    /// `self - duration`, or `None` on underflow.
    pub fn checked_sub(&self, duration: Duration) -> Option<Instant> {
        self.0.checked_sub(duration).map(Self)
    }
}

impl std::ops::Add<Duration> for Instant {
    type Output = Instant;
    fn add(self, d: Duration) -> Instant {
        Self(self.0 + d)
    }
}

impl std::ops::AddAssign<Duration> for Instant {
    fn add_assign(&mut self, d: Duration) {
        self.0 += d;
    }
}

impl std::ops::Sub<Duration> for Instant {
    type Output = Instant;
    fn sub(self, d: Duration) -> Instant {
        Self(self.0 - d)
    }
}

impl std::ops::SubAssign<Duration> for Instant {
    fn sub_assign(&mut self, d: Duration) {
        self.0 -= d;
    }
}

impl std::ops::Sub<Instant> for Instant {
    type Output = Duration;
    fn sub(self, earlier: Instant) -> Duration {
        self.saturating_duration_since(earlier)
    }
}

// --- MARK: Platform timer

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use std::sync::atomic::Ordering;
    use std::sync::{Condvar, Mutex, PoisonError};
    use std::task::Waker;
    use std::time::{Duration, Instant};

    pub use std::time::Instant as Now;

    use super::Offset;

    struct Entry {
        /// The deadline on the clock of the thread that waits.
        at: Instant,
        clock: Offset,
        waker: Waker,
    }

    impl Entry {
        /// The deadline in real time (earlier once that thread's clock moved ahead).
        fn real(&self) -> Instant {
            let ahead = Duration::from_nanos(self.clock.load(Ordering::Relaxed));
            self.at.checked_sub(ahead).unwrap_or(self.at)
        }
    }

    struct Timers {
        entries: Vec<Entry>,
        worker: Option<std::thread::JoinHandle<()>>,
    }

    static TIMERS: Mutex<Timers> = Mutex::new(Timers {
        entries: Vec::new(),
        worker: None,
    });
    static CHANGED: Condvar = Condvar::new();

    /// Move due wakers out of the queue. Waking can itself register timers.
    fn take_due(entries: &mut Vec<Entry>, due: &mut Vec<Waker>) -> Option<Instant> {
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        due.extend(
            entries
                .extract_if(.., |e| {
                    let at = e.real();
                    if at > now {
                        next = Some(next.map_or(at, |n| n.min(at)));
                        false
                    } else {
                        true
                    }
                })
                .map(|e| e.waker),
        );
        next
    }

    fn run_timers() {
        let mut due = Vec::new();
        let mut guard = TIMERS.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let next = take_due(&mut guard.entries, &mut due);
            if !due.is_empty() {
                drop(guard);
                for waker in due.drain(..) {
                    waker.wake();
                }
                // A registration may have arrived while unlocked. Recheck before waiting.
                guard = TIMERS.lock().unwrap_or_else(PoisonError::into_inner);
            } else if let Some(at) = next {
                let wait = at.saturating_duration_since(Instant::now());
                guard = CHANGED
                    .wait_timeout(guard, wait)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            } else {
                guard = CHANGED.wait(guard).unwrap_or_else(PoisonError::into_inner);
            }
        }
    }

    pub fn register(at: super::Instant, waker: Waker) {
        let clock = super::OFFSET.with(|o| o.clone());
        let mut timers = TIMERS.lock().unwrap_or_else(PoisonError::into_inner);
        timers.entries.push(Entry {
            at: at.0,
            clock,
            waker,
        });
        if timers.worker.as_ref().is_none_or(|t| t.is_finished()) {
            match std::thread::Builder::new()
                .name("deltaui-timers".into())
                .spawn(run_timers)
            {
                Ok(worker) => timers.worker = Some(worker),
                // Keep the queue. A later registration retries starting the worker.
                Err(e) => eprintln!("deltaui: timer thread unavailable: {e}"),
            }
        }
        drop(timers);
        CHANGED.notify_one();
    }

    /// Wakes what a clock that just moved ahead made due, before the caller goes on.
    pub fn wake_due() {
        let mut due = Vec::new();
        let mut timers = TIMERS.lock().unwrap_or_else(PoisonError::into_inner);
        take_due(&mut timers.entries, &mut due);
        drop(timers);
        for waker in due {
            waker.wake();
        }
        CHANGED.notify_one();
    }
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use std::task::Waker;

    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    pub use web_time::Instant as Now;

    pub fn register(at: super::Instant, waker: Waker) {
        let delay = at
            .saturating_duration_since(super::Instant::now())
            .as_millis()
            .min(i32::MAX as u128) as i32;
        let global = js_sys::global();
        let Some(set_timeout) = js_sys::Reflect::get(&global, &"setTimeout".into())
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        else {
            return;
        };
        let callback = Closure::once_into_js(move || waker.wake());
        let _ = set_timeout.call2(&global, &callback, &delay.into());
    }

    /// Timers already handed to the browser fire on its clock.
    pub fn wake_due() {}
}

/// Completes after `duration`. A deadline beyond the clock range never expires.
pub fn sleep(duration: Duration) -> Sleep {
    Sleep {
        at: Instant::now().checked_add(duration),
    }
}

/// The future returned by [`sleep`].
pub struct Sleep {
    // A deadline beyond the clock's range never becomes due.
    at: Option<Instant>,
}

impl Future for Sleep {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let Some(at) = self.at else {
            return Poll::Pending;
        };
        if Instant::now() >= at {
            return Poll::Ready(());
        }
        // Registering again on spurious polls is harmless (an extra wake-up at most).
        platform::register(at, cx.waker().clone());
        Poll::Pending
    }
}

/// Calls `f` every `period` (at least 1 ms for a zero period) until the current owner is disposed. Ticks missed while the thread
/// was busy are skipped, not caught up: the next one comes a full `period` after the late one.
pub fn interval(period: Duration, mut f: impl FnMut() + 'static) {
    spawn_local(async move {
        let period = if period.is_zero() {
            Duration::from_millis(1)
        } else {
            period
        };
        let Some(mut next) = Instant::now().checked_add(period) else {
            return;
        };
        loop {
            let now = Instant::now();
            if next > now {
                sleep(next - now).await;
            }
            f();
            // Catching up would run the missed ticks back to back without yielding: no frame
            // gets drawn in between, which makes the next ticks late too, and the app spirals.
            let now = Instant::now();
            let Some(deadline) = next.checked_add(period) else {
                return;
            };
            if deadline <= now {
                let Some(restarted) = now.checked_add(period) else {
                    return;
                };
                next = restarted;
            } else {
                next = deadline;
            }
        }
    });
}

/// Like [`interval`], but only ticks while `active` returns `true` (e.g. while a page is
/// visible). Pausing stops the timer completely, so an idle app doesn't wake up.
pub fn interval_while(
    active: impl Fn() -> bool + 'static,
    period: Duration,
    f: impl FnMut() + 'static,
) {
    let f = std::rc::Rc::new(std::cell::RefCell::new(f));
    // The interval task belongs to the effect: it is cancelled whenever `active` changes.
    Effect::new(move || {
        if active() {
            let f = f.clone();
            interval(period, move || (f.borrow_mut())());
        }
    });
}

/// Calls `f` once after `delay`, unless the current owner is disposed first.
pub fn timeout(delay: Duration, f: impl FnOnce() + 'static) {
    spawn_local(async move {
        sleep(delay).await;
        f();
    });
}

/// A signal that follows `source`, but only after it stopped changing for `delay`
/// (e.g. search-as-you-type).
pub fn debounced<T: Clone + PartialEq + 'static>(
    delay: Duration,
    source: impl Fn() -> T + 'static,
) -> Signal<T> {
    let output = Signal::new(untrack(&source));
    Effect::new(move || {
        let value = source();
        // Restarted (and the old timer dropped) whenever the source changes.
        timeout(delay, move || output.set_if_changed(value));
    });
    output
}

// --- MARK: Animation

/// Easing curves for [`tween`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    /// Constant speed.
    Linear,
    /// Starts slow, ends fast.
    EaseIn,
    /// Starts fast, ends slow.
    EaseOut,
    /// Slow at both ends.
    EaseInOut,
}

impl Easing {
    /// Maps progress `t` (0–1) to eased progress.
    pub fn apply(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::EaseIn => t * t * t,
            Easing::EaseOut => 1.0 - (1.0 - t).powi(3),
            Easing::EaseInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
        }
    }
}

/// A signal that smoothly animates towards `target` whenever it changes.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui_reactive::*;
/// # use std::time::Duration;
/// # fn main() { let _ = {
/// # let open = signal(false);
/// let width = tween(Duration::from_millis(200), Easing::EaseOut, move || if open.get() { 240.0 } else { 0.0 });
/// let current_width = width.get(); // in a style closure: `s.width(width.get())`
/// # }; }
/// ```
pub fn tween(
    duration: Duration,
    easing: Easing,
    target: impl Fn() -> f64 + 'static,
) -> Signal<f64> {
    animate(duration, easing, target)
}

/// Values an animation can pass through.
pub trait Lerp: Clone + PartialEq + 'static {
    /// The value `t` of the way (0–1, may overshoot) from `self` to `to`.
    fn lerp(&self, to: &Self, t: f64) -> Self;
}

impl Lerp for f64 {
    fn lerp(&self, to: &Self, t: f64) -> Self {
        self + (to - self) * t
    }
}

impl Lerp for f32 {
    fn lerp(&self, to: &Self, t: f64) -> Self {
        self + (to - self) * t as f32
    }
}

impl<T: Lerp, const N: usize> Lerp for [T; N] {
    fn lerp(&self, to: &Self, t: f64) -> Self {
        std::array::from_fn(|i| self[i].lerp(&to[i], t))
    }
}

impl<A: Lerp, B: Lerp> Lerp for (A, B) {
    fn lerp(&self, to: &Self, t: f64) -> Self {
        (self.0.lerp(&to.0, t), self.1.lerp(&to.1, t))
    }
}

/// Like [`tween`] for any [`Lerp`] value: points, sizes, colors as `[f32; 4]`, ….
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui_reactive::*;
/// # use std::time::Duration;
/// # fn main() { let _ = {
/// # let open = signal(false);
/// let offset = animate(Duration::from_millis(250), Easing::EaseOut, move || if open.get() { (0.0, 0.0) } else { (320.0, 0.0) });
/// let (x, y) = offset.get(); // in a style closure: `s.translate(x, y)`
/// # }; }
/// ```
pub fn animate<T: Lerp>(
    duration: Duration,
    easing: Easing,
    target: impl Fn() -> T + 'static,
) -> Signal<T> {
    animate_with(duration, easing, target, |from, to, t| from.lerp(to, t))
}

/// Like [`animate`] with your own interpolation, for types that can't implement [`Lerp`] here
/// (such as colors from another crate).
pub fn animate_with<T: Clone + PartialEq + 'static>(
    duration: Duration,
    easing: Easing,
    target: impl Fn() -> T + 'static,
    lerp: impl Fn(&T, &T, f64) -> T + 'static,
) -> Signal<T> {
    let value = Signal::new(untrack(&target));
    let lerp = std::rc::Rc::new(lerp);
    Effect::new(move || {
        let to = target();
        let from = value.get_untracked();
        if from == to {
            return;
        }
        let lerp = lerp.clone();
        // The task belongs to this effect: a new target cancels the running animation.
        spawn_local(async move {
            let start = Instant::now();
            loop {
                let t = start.elapsed().as_secs_f64() / duration.as_secs_f64().max(1e-6);
                if t >= 1.0 {
                    value.set(to);
                    break;
                }
                value.set(lerp(&from, &to, easing.apply(t)));
                sleep(Duration::from_millis(16)).await;
            }
        });
    });
    value
}
