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
    static PENDING: RefCell<Vec<(Incoming, Option<String>)>> = const { RefCell::new(Vec::new()) };
    /// The subject of what is being delivered.
    static SUBJECT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The subject the other app gave what is being delivered: the title of the page a browser
/// shares, the subject of an e-mail. Ask for it in the handler of [`on_incoming`], before its
/// first `await`; outside of it, and without a subject, it is `None`.
///
/// ```no_run
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() {
/// on_incoming(|content| {
///     let title = incoming_subject().unwrap_or_else(|| "Untitled".into());
///     if let Incoming::Url(url) = content {
///         println!("{title}: {url}");
///     }
/// });
/// # }
/// ```
pub fn incoming_subject() -> Option<String> {
    SUBJECT.with(|s| s.borrow().clone())
}

/// Calls `f` while [`incoming_subject`] answers `subject`.
fn with_subject(subject: Option<String>, f: impl FnOnce()) {
    /// Puts the one before back, also when a handler panics.
    struct Back(Option<String>);
    impl Drop for Back {
        fn drop(&mut self) {
            let before = self.0.take();
            let _ = SUBJECT.try_with(|s| s.replace(before));
        }
    }
    let _back = Back(SUBJECT.with(|s| s.replace(subject)));
    f();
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
    let pending: Vec<_> = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    HANDLERS.with(|h| h.borrow_mut().push(handler.clone()));
    on_cleanup(move || HANDLERS.with(|h| h.borrow_mut().retain(|x| !Rc::ptr_eq(x, &registered))));
    if !pending.is_empty() {
        batch(|| {
            for (content, subject) in pending {
                with_subject(subject, || (handler.borrow_mut())(content));
            }
        });
    }
}

/// Delivers content with its subject to the handlers (called by the backends).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn deliver(content: Incoming, subject: Option<String>) {
    let handlers: Vec<Handler> = HANDLERS.with(|h| h.borrow().clone());
    if handlers.is_empty() {
        PENDING.with(|p| p.borrow_mut().push((content, subject)));
        return;
    }
    with_subject(subject, || {
        batch(|| {
            for handler in handlers {
                (handler.borrow_mut())(content.clone());
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_that_arrives_before_a_handler_is_delivered_to_the_first_one() {
        let owner = Owner::new_root();
        deliver(Incoming::Text("early".into()), None);
        deliver(Incoming::Url("https://example.com".into()), None);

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
        deliver(Incoming::Text("later".into()), None);
        assert_eq!(seen.borrow().len(), 3);
        assert_eq!(seen.borrow()[2], "text later");

        // Without handlers it waits again.
        owner.dispose();
        deliver(Incoming::Text("waiting".into()), None);
        assert_eq!(seen.borrow().len(), 3);
        PENDING.with(|p| p.borrow_mut().clear());
    }

    #[test]
    fn a_subject_is_there_only_while_its_content_is_delivered() {
        let owner = Owner::new_root();
        let text = |t: &str| Incoming::Text(t.into());
        deliver(text("waited"), Some("A page".into()));
        deliver(text("plain"), None);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        owner.with(|| on_incoming(move |_| log.borrow_mut().push(incoming_subject())));
        deliver(text("later"), Some("Another".into()));
        assert_eq!(
            *seen.borrow(),
            [Some("A page".to_owned()), None, Some("Another".to_owned())]
        );
        assert_eq!(incoming_subject(), None);
        owner.dispose();
    }
}
