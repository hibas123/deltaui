//! Work that needs a tokio reactor, awaited from UI tasks (feature `background`).
//!
//! deltaui's executor has no reactor, so `reqwest`, `tokio::net` and `tokio::time` panic ("there
//! is no reactor running") when polled in a `spawn_local` task. [`run`] and [`stream`] run the
//! future on one shared runtime (two worker threads) and hand the result back:
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # async fn fetch_page(url: String) -> String { url }
//! # fn main() { let _ = {
//! # let page = signal(String::new());
//! # let url = String::from("https://example.org");
//! spawn_local(async move {
//!     let body = deltaui::background::run(async move {
//!         fetch_page(url).await
//!     }).await;
//!     page.set(body);
//! });
//! # }; }
//! ```
//!
//! On the web there is no runtime to need: the futures run on the browser's single thread (and
//! need not be `Send` there).

use deltaui_reactive::{UiReceiver, UiSender, ui_channel};
use std::future::Future;

/// A background task that didn't finish: it panicked (the message is the panic's), or the
/// runtime was shut down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskFailed(pub String);

impl std::fmt::Display for TaskFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "background task failed: {}", self.0)
    }
}

impl std::error::Error for TaskFailed {}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::*;
    use std::sync::OnceLock;

    fn runtime() -> Result<&'static tokio::runtime::Runtime, TaskFailed> {
        static RUNTIME: OnceLock<Result<tokio::runtime::Runtime, TaskFailed>> = OnceLock::new();
        RUNTIME
            .get_or_init(|| {
                // Tokio may panic when the OS refuses to create a worker thread.
                std::panic::catch_unwind(|| {
                    tokio::runtime::Builder::new_multi_thread()
                        .worker_threads(2)
                        .thread_name("deltaui-background")
                        .enable_all()
                        .build()
                })
                .map_err(|_| TaskFailed("cannot start the background runtime".into()))?
                .map_err(|e| TaskFailed(e.to_string()))
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Runs `future` on the background runtime and returns its output.
    ///
    /// # Panics
    /// If the runtime cannot start, or if `future` panics, with its panic (in the task that awaits this); [`try_run`] returns
    /// an error instead.
    pub async fn run<T: Send + 'static>(future: impl Future<Output = T> + Send + 'static) -> T {
        match runtime()
            .expect("cannot start the background runtime")
            .spawn(future)
            .await
        {
            Ok(value) => value,
            Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
            Err(e) => panic!("background task failed: {e}"),
        }
    }

    /// Like [`run`], but a panic in `future` (or an unavailable runtime) is an error
    /// instead of a panic in the awaiting task.
    pub async fn try_run<T: Send + 'static>(
        future: impl Future<Output = T> + Send + 'static,
    ) -> Result<T, TaskFailed> {
        runtime()?.spawn(future).await.map_err(|e| {
            if e.is_panic() {
                let payload = e.into_panic();
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "panicked".to_owned());
                TaskFailed(message)
            } else {
                TaskFailed(e.to_string())
            }
        })
    }

    /// Starts `work` on the background runtime; whatever it sends arrives in the returned
    /// receiver, which ends when `work` finishes (and drops its sender).
    pub fn stream<T, F, Fut>(work: F) -> UiReceiver<T>
    where
        T: Send + 'static,
        F: FnOnce(UiSender<T>) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let (tx, rx) = ui_channel();
        match runtime() {
            Ok(rt) => {
                rt.spawn(work(tx));
            }
            Err(e) => tracing::warn!("{e}"),
        }
        rx
    }
    #[cfg(test)]
    mod tests {
        use super::*;

        /// INC-17: a failing task is an error for `try_run`, and `run` re-raises its own panic.
        #[test]
        fn a_panicking_task_is_an_error_or_its_own_panic() {
            let rt = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            assert_eq!(rt.block_on(try_run(async { 7 })), Ok(7));
            let failed = rt.block_on(try_run(async { panic!("no network") }));
            assert_eq!(failed, Err::<(), _>(TaskFailed("no network".into())));
            let caught = std::panic::catch_unwind(|| {
                rt.block_on(run(async { panic!("disk full") }));
            });
            let payload = caught.expect_err("run panics");
            assert_eq!(payload.downcast_ref::<&str>(), Some(&"disk full"));
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::*;

    /// Runs `future` and returns its output (on the browser's thread).
    pub async fn run<T: 'static>(future: impl Future<Output = T> + 'static) -> T {
        future.await
    }

    /// Like [`run`]; on the web a panic can't be caught, so this never returns an error.
    pub async fn try_run<T: 'static>(
        future: impl Future<Output = T> + 'static,
    ) -> Result<T, TaskFailed> {
        Ok(future.await)
    }

    /// Starts `work`; whatever it sends arrives in the returned receiver.
    pub fn stream<T, F, Fut>(work: F) -> UiReceiver<T>
    where
        T: Send + 'static,
        F: FnOnce(UiSender<T>) -> Fut + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        let (tx, rx) = ui_channel();
        deltaui_reactive::spawn_detached(work(tx));
        rx
    }
}

pub use imp::{run, stream, try_run};
