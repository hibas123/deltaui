//! Content other apps send to this one: the share sheet, "open with", links.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! on_incoming(|content| match content {
//!     Incoming::Text(text) => println!("shared text: {text}"),
//!     Incoming::Url(url) => println!("link: {url}"),
//!     Incoming::Files(files) => println!("{} files", files.len()),
//! });
//! # }; }
//! ```
//!
//! Only Android delivers anything today (an activity that was started by a share or by
//! "open with", or was already open when one arrived). The app declares what it accepts in its
//! manifest (`intent-filter`s).

use std::cell::RefCell;
use std::rc::Rc;

use deltaui_reactive::{Owner, batch, on_cleanup};

use crate::files::DroppedFile;

/// Something another app sent.
#[derive(Clone, Debug)]
pub enum Incoming {
    /// Plain text (a share of text that isn't a link).
    Text(String),
    /// A link.
    Url(String),
    /// Files or documents (read them with [`DroppedFile::read`]).
    Files(Vec<DroppedFile>),
}

type Handler = Rc<RefCell<dyn FnMut(Incoming)>>;

thread_local! {
    static HANDLERS: RefCell<Vec<Handler>> = const { RefCell::new(Vec::new()) };
    /// Arrived before anyone listened (the app was started by the share).
    static PENDING: RefCell<Vec<Incoming>> = const { RefCell::new(Vec::new()) };
}

/// Calls `f` with everything other apps send. Content that arrived before the first handler
/// existed is delivered right away. The handler is removed together with the component.
pub fn on_incoming(f: impl FnMut(Incoming) + 'static) {
    let owner = Owner::current();
    let mut f = f;
    let handler: Handler = Rc::new(RefCell::new(move |content: Incoming| match owner {
        Some(owner) if !owner.is_disposed() => deltaui_reactive::run_handler(owner, || f(content)),
        Some(_) => (),
        None => f(content),
    }));
    let registered = handler.clone();
    let pending: Vec<Incoming> = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    HANDLERS.with(|h| h.borrow_mut().push(handler.clone()));
    on_cleanup(move || HANDLERS.with(|h| h.borrow_mut().retain(|x| !Rc::ptr_eq(x, &registered))));
    if !pending.is_empty() {
        batch(|| {
            for content in pending {
                (handler.borrow_mut())(content);
            }
        });
    }
}

/// Delivers content to the handlers (called by the backends).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn deliver(content: Incoming) {
    let handlers: Vec<Handler> = HANDLERS.with(|h| h.borrow().clone());
    if handlers.is_empty() {
        PENDING.with(|p| p.borrow_mut().push(content));
        return;
    }
    batch(|| {
        for handler in handlers {
            (handler.borrow_mut())(content.clone());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_that_arrives_before_a_handler_is_delivered_to_the_first_one() {
        let owner = Owner::new_root();
        deliver(Incoming::Text("early".into()));
        deliver(Incoming::Url("https://example.com".into()));

        let seen = Rc::new(RefCell::new(Vec::<String>::new()));
        let log = seen.clone();
        owner.with(|| {
            on_incoming(move |content| {
                log.borrow_mut().push(match content {
                    Incoming::Text(t) => format!("text {t}"),
                    Incoming::Url(u) => format!("url {u}"),
                    Incoming::Files(f) => format!("{} files", f.len()),
                })
            })
        });
        assert_eq!(*seen.borrow(), ["text early", "url https://example.com"]);

        // Later content goes straight to the handler, and not twice.
        deliver(Incoming::Text("later".into()));
        assert_eq!(seen.borrow().len(), 3);
        assert_eq!(seen.borrow()[2], "text later");

        // Without handlers it waits again.
        owner.dispose();
        deliver(Incoming::Text("waiting".into()));
        assert_eq!(seen.borrow().len(), 3);
        PENDING.with(|p| p.borrow_mut().clear());
    }
}
