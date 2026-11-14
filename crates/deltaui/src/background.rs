//! Work that needs a tokio reactor, awaited from UI tasks (feature `background`).
//!
//! deltaui's executor has no reactor, so `reqwest`, `tokio::net` and `tokio::time` panic ("there
//! is no reactor running") when polled in a `spawn_local` task. [`run`] and [`stream`] run the
//! future on one shared runtime (two worker threads) and hand the result back:
//!
//! ```ignore
//! spawn_local(async move {
//!     let body = deltaui::background::run(async move {
//!         reqwest::get(url).await?.text().await
//!     }).await;
//!     page.set(body.unwrap_or_default());
//! });
//! ```
//!
//! On the web there is no runtime to need: the futures run on the browser's single thread (and
//! need not be `Send` there).

use deltaui_reactive::{UiReceiver, UiSender, ui_channel};
use std::future::Future;

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::*;
    use std::sync::OnceLock;

    fn runtime() -> &'static tokio::runtime::Runtime {
        static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
        RUNTIME.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("deltaui-background")
                .enable_all()
                .build()
                .expect("cannot start the background runtime")
        })
    }

    /// Runs `future` on the background runtime and returns its output.
    ///
    /// # Panics
    /// If `future` panics.
    pub async fn run<T: Send + 'static>(future: impl Future<Output = T> + Send + 'static) -> T {
        match runtime().spawn(future).await {
            Ok(value) => value,
            Err(e) => panic!("background task failed: {e}"),
        }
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
        runtime().spawn(work(tx));
        rx
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::*;

    /// Runs `future` and returns its output (on the browser's thread).
    pub async fn run<T: 'static>(future: impl Future<Output = T> + 'static) -> T {
        future.await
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

pub use imp::{run, stream};
