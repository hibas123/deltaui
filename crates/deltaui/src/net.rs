//! HTTP from UI tasks, on every platform, without a tokio runtime (feature `net`).
//!
//! Natively a request runs on a thread of its own; in the browser it goes through `fetch`. The
//! result comes back to the UI task that awaits it, so the code is the same everywhere:
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn parse(text: &str) -> Vec<String> { vec![] }
//! # fn main() { let _ = {
//! # let items = signal(Vec::<String>::new());
//! # let error = signal(String::new());
//! use deltaui::net::{self, Request};
//!
//! spawn_local(async move {
//!     match net::send(Request::get("https://example.org/data.json")).await {
//!         Ok(response) if response.ok => items.set(parse(response.text().unwrap_or(""))),
//!         Ok(response) => error.set(format!("HTTP {}", response.status)),
//!         Err(e) => error.set(e.to_string()),
//!     }
//! });
//! # }; }
//! ```
//!
//! An error status (404, 500) is a normal [`Response`]; `Err` ([`Error::Network`]) means no
//! response arrived. For
//! a response that arrives piece by piece (server-sent events, a model's answer, a big
//! download) use [`stream`].
//!
//! The types are `ehttp`'s: build a request with `Request::get`, `Request::post(url, body)`
//! and the `with_header`, `with_timeout` methods.

use deltaui_reactive::{UiReceiver, UiSender, ui_channel};

use crate::Error;

pub use ehttp::{Headers, Method, Request, Response, streaming::Part};

/// Sends `request` and waits for the whole response.
pub async fn send(request: Request) -> Result<Response, Error> {
    let (tx, mut rx) = ui_channel::<Result<Response, String>>();
    ehttp::fetch(request, move |result| {
        let _ = tx.send(result);
    });
    rx.recv()
        .await
        .unwrap_or_else(|| Err("the request was dropped".to_owned()))
        .map_err(Error::Network)
}

/// A response that arrives in parts; see [`stream`].
pub struct Stream {
    parts: UiReceiver<Result<Part, String>>,
}

impl Stream {
    /// The next part: first the head ([`Part::Response`]), then the body's chunks. `None` after
    /// the last one (or after an `Err`). Dropping the stream cancels the request.
    pub async fn next(&mut self) -> Option<Result<Part, Error>> {
        match self.parts.recv().await? {
            Ok(Part::Chunk(bytes)) if bytes.is_empty() => None,
            other => Some(other.map_err(Error::Network)),
        }
    }
}

/// Sends `request` and streams the response.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # use deltaui::net::{self, Request};
/// # fn feed(bytes: &[u8]) {}
/// # fn main() { let _ = {
/// # let (url, body) = ("https://example.org", Vec::<u8>::new());
/// # let status = signal(0_u16);
/// # let error = signal(String::new());
/// # spawn_local(async move {
/// let mut response = net::stream(Request::post(url, body).with_header("Accept", "text/event-stream"));
/// while let Some(part) = response.next().await {
///     match part {
///         Ok(net::Part::Response(head)) => status.set(head.status),
///         Ok(net::Part::Chunk(bytes)) => feed(&bytes),
///         Err(e) => {
///             error.set(e.to_string());
///             break;
///         }
///     }
/// }
/// # });
/// # }; }
/// ```
pub fn stream(request: Request) -> Stream {
    let (tx, parts) = ui_channel::<Result<Part, String>>();
    let tx: UiSender<_> = tx;
    ehttp::streaming::fetch(request, move |part| {
        let failed = part.is_err();
        // The receiver is gone when the stream is dropped: that stops the download.
        if tx.send(part).is_err() || failed {
            std::ops::ControlFlow::Break(())
        } else {
            std::ops::ControlFlow::Continue(())
        }
    });
    Stream { parts }
}
