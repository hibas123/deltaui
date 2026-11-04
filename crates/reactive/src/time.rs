//! Timers and animation helpers built on the executor.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use crate::computed::Effect;
use crate::executor::spawn_local;
use crate::owner::untrack;
use crate::signal::Signal;

// --- MARK: Platform timer

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    use std::sync::{Condvar, Mutex, OnceLock};
    use std::task::Waker;
    use std::time::Instant;

    pub use std::time::Instant as Now;

    struct Entry {
        at: Instant,
        seq: u64,
        waker: Waker,
    }

    impl PartialEq for Entry {
        fn eq(&self, other: &Self) -> bool {
            (self.at, self.seq) == (other.at, other.seq)
        }
    }
    impl Eq for Entry {}
    impl PartialOrd for Entry {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }
    impl Ord for Entry {
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            (self.at, self.seq).cmp(&(other.at, other.seq))
        }
    }

    struct Timers {
        heap: Mutex<(BinaryHeap<Reverse<Entry>>, u64)>,
        changed: Condvar,
    }

    /// One background thread wakes all timers in deadline order.
    fn timers() -> &'static Timers {
        static TIMERS: OnceLock<&'static Timers> = OnceLock::new();
        TIMERS.get_or_init(|| {
            let timers: &'static Timers = Box::leak(Box::new(Timers {
                heap: Mutex::new((BinaryHeap::new(), 0)),
                changed: Condvar::new(),
            }));
            std::thread::Builder::new()
                .name("deltaui-timers".into())
                .spawn(move || {
                    let mut guard = timers.heap.lock().unwrap();
                    loop {
                        let now = Instant::now();
                        while guard.0.peek().is_some_and(|Reverse(e)| e.at <= now) {
                            let Reverse(entry) = guard.0.pop().unwrap();
                            entry.waker.wake();
                        }
                        guard = match guard.0.peek() {
                            Some(Reverse(next)) => {
                                let wait = next.at.saturating_duration_since(now);
                                timers.changed.wait_timeout(guard, wait).unwrap().0
                            }
                            None => timers.changed.wait(guard).unwrap(),
                        };
                    }
                })
                .expect("failed to spawn timer thread");
            timers
        })
    }

    pub fn register(at: Instant, waker: Waker) {
        let timers = timers();
        let mut guard = timers.heap.lock().unwrap();
        guard.1 += 1;
        let seq = guard.1;
        guard.0.push(Reverse(Entry { at, seq, waker }));
        timers.changed.notify_one();
    }
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use std::task::Waker;

    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    pub use web_time::Instant as Now;

    pub fn register(at: Now, waker: Waker) {
        let delay = at.saturating_duration_since(Now::now()).as_millis() as i32;
        let callback = Closure::once_into_js(move || waker.wake());
        let global = js_sys::global();
        let set_timeout = js_sys::Reflect::get(&global, &"setTimeout".into())
            .expect("setTimeout missing")
            .unchecked_into::<js_sys::Function>();
        let _ = set_timeout.call2(&global, &callback, &delay.into());
    }
}

/// A point in time (`std::time::Instant`, or a web-compatible equivalent on wasm).
pub type Instant = platform::Now;

/// Completes after `duration`.
pub fn sleep(duration: Duration) -> Sleep {
    Sleep {
        at: Instant::now() + duration,
        registered: false,
    }
}

/// The future returned by [`sleep`].
pub struct Sleep {
    at: Instant,
    registered: bool,
}

impl Future for Sleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if Instant::now() >= self.at {
            return Poll::Ready(());
        }
        // Registering again on spurious polls is harmless (an extra wake-up at most).
        self.registered = true;
        platform::register(self.at, cx.waker().clone());
        Poll::Pending
    }
}

/// Calls `f` every `period` until the current owner is disposed. Ticks missed while the thread
/// was busy are skipped, not caught up: the next one comes a full `period` after the late one.
pub fn interval(period: Duration, mut f: impl FnMut() + 'static) {
    spawn_local(async move {
        let mut next = Instant::now() + period;
        loop {
            let now = Instant::now();
            if next > now {
                sleep(next - now).await;
            }
            f();
            // Catching up would run the missed ticks back to back without yielding: no frame
            // gets drawn in between, which makes the next ticks late too, and the app spirals.
            next += period;
            let now = Instant::now();
            if next <= now {
                next = now + period;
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
/// ```ignore
/// let width = tween(Duration::from_millis(200), Easing::EaseOut, move || if open.get() { 240.0 } else { 0.0 });
/// view.style(move |s| s.width(width.get()))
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
/// ```ignore
/// let offset = animate(Duration::from_millis(250), Easing::EaseOut, move || if open.get() { (0.0, 0.0) } else { (320.0, 0.0) });
/// page.style(move |s| { let (x, y) = offset.get(); s.translate(x, y) })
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
