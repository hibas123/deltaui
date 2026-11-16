//! Small helpers shared by the layout types.

/// Panic in debug and `tracing::error` in release mode.
///
/// This macro is in some way a combination of `panic` and `debug_assert`,
/// but it will log the provided message instead of ignoring it in release builds.
///
/// It's useful when a backtrace would aid debugging but a crash can be avoided in release.
macro_rules! debug_panic {
    ($msg:expr$(,)?) => {
        if cfg!(debug_assertions) {
            panic!($msg);
        } else {
            tracing::error!($msg);
        }
    };
    ($fmt:expr, $($arg:tt)+) => {
        if cfg!(debug_assertions) {
            panic!($fmt, $($arg)*);
        } else {
            tracing::error!($fmt, $($arg)*);
        }
    };
}

pub(crate) use debug_panic;

/// Provides sanitization of values.
///
/// This is a generic trait that doesn't specify what sanitization exactly means,
/// as that will be implementations specific per type.
///
/// Right now it is also implemented for `f64` and `Option<f64>` in a way
/// where it forbids non-finite and negative values.
pub trait Sanitize {
    /// Returns the sanitized value.
    ///
    /// Generally should remove all invariants.
    /// Depending on the implementation, may also panic or log.
    ///
    /// See the specific implementation docs for more details.
    #[track_caller]
    fn sanitize(self, name: &str) -> Self;
}

impl Sanitize for f64 {
    /// Ensures the value is finite and non-negative.
    ///
    /// Non-finite or negative value falls back to zero.
    ///
    /// `name` is how the value will be named in the log message.
    ///
    /// # Panics
    ///
    /// Panics if the value is non-finite or negative and debug assertions are enabled.
    #[track_caller]
    fn sanitize(self, name: &str) -> Self {
        if !self.is_finite() {
            debug_panic!("{name} must be finite. Received: {self}");
            0.
        } else if self < 0. {
            debug_panic!("{name} must be non-negative. Received: {self}");
            0.
        } else {
            self
        }
    }
}

impl Sanitize for Option<f64> {
    /// Ensures the value is finite and non-negative.
    ///
    /// Non-finite or negative value falls back to `None`.
    ///
    /// `name` is how the value will be named in the log message.
    ///
    /// # Panics
    ///
    /// Panics if the value is non-finite or negative and debug assertions are enabled.
    #[track_caller]
    fn sanitize(self, name: &str) -> Self {
        match self {
            Some(val) => {
                if !val.is_finite() {
                    debug_panic!("{name} must be finite. Received: {val}");
                    None
                } else if val < 0. {
                    debug_panic!("{name} must be non-negative. Received: {val}");
                    None
                } else {
                    Some(val)
                }
            }
            None => None,
        }
    }
}

/// A `FnMut` callback made callable through a shared `Fn`: the library takes `FnMut` everywhere
/// and calls it from several places. A call while the callback is running (it triggered
/// itself) is skipped.
pub(crate) fn shared0(f: impl FnMut() + 'static) -> std::rc::Rc<dyn Fn()> {
    let f = std::cell::RefCell::new(f);
    std::rc::Rc::new(move || {
        if let Ok(mut f) = f.try_borrow_mut() {
            f()
        }
    })
}

/// [`shared0`] for a callback with one argument.
pub(crate) fn shared1<A: 'static>(f: impl FnMut(A) + 'static) -> std::rc::Rc<dyn Fn(A)> {
    let f = std::cell::RefCell::new(f);
    std::rc::Rc::new(move |a| {
        if let Ok(mut f) = f.try_borrow_mut() {
            f(a)
        }
    })
}

/// [`shared0`] for a callback with two arguments.
pub(crate) fn shared2<A: 'static, B: 'static>(
    f: impl FnMut(A, B) + 'static,
) -> std::rc::Rc<dyn Fn(A, B)> {
    let f = std::cell::RefCell::new(f);
    std::rc::Rc::new(move |a, b| {
        if let Ok(mut f) = f.try_borrow_mut() {
            f(a, b)
        }
    })
}
