//! What the input method and the on-screen keyboard are told: whether a text field has the
//! focus, what kind of text it takes, and where its caret is.

use std::cell::RefCell;

use kurbo::Rect;

use crate::tree::WinId;

/// What a window's input method should be told; the host applies it after each event.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Request {
    /// A text field gained (`true`) or lost the focus: the input method is on only while one has
    /// it, so keys in a list or on a button aren't composed.
    pub allowed: Option<bool>,
    /// Where the caret or the composed word is, in logical window coordinates: the candidate
    /// window opens below it.
    pub area: Option<Rect>,
    /// The field takes a password: no composing, no suggestions.
    pub password: Option<bool>,
    /// The field's font size, for a host that mirrors the field (the web).
    pub font_size: Option<f32>,
}

thread_local! {
    static REQUESTS: RefCell<Vec<(WinId, Request)>> = const { RefCell::new(Vec::new()) };
}

fn request(win: WinId, f: impl FnOnce(&mut Request)) {
    REQUESTS.with(|r| {
        let mut all = r.borrow_mut();
        let at = match all.iter().position(|(w, _)| *w == win) {
            Some(i) => i,
            None => {
                all.push((win, Request::default()));
                all.len() - 1
            }
        };
        f(&mut all[at].1);
        #[cfg(feature = "testing")]
        LAST_REQUEST.with(|l| {
            let mut l = l.borrow_mut();
            let req = all[at].1;
            l.allowed = req.allowed.or(l.allowed);
            l.area = req.area.or(l.area);
            l.password = req.password.or(l.password);
            l.font_size = req.font_size.or(l.font_size);
        });
    });
    crate::frames::request_frame();
}

/// The requests since the last call, by window (hosts).
#[cfg_attr(feature = "testing", allow(dead_code))]
pub(crate) fn take_requests() -> Vec<(WinId, Request)> {
    REQUESTS.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

/// Keeps a request a host couldn't apply yet (its window isn't open); newer ones win.
#[cfg_attr(
    any(feature = "testing", target_os = "android", target_arch = "wasm32"),
    allow(dead_code)
)]
pub(crate) fn put_back(win: WinId, old: Request) {
    REQUESTS.with(|r| {
        let mut all = r.borrow_mut();
        match all.iter_mut().find(|(w, _)| *w == win) {
            Some((_, new)) => {
                new.allowed = new.allowed.or(old.allowed);
                new.area = new.area.or(old.area);
                new.password = new.password.or(old.password);
                new.font_size = new.font_size.or(old.font_size);
            }
            None => all.push((win, old)),
        }
    });
}

/// Where the focused field's caret, or the word being composed, is (logical window
/// coordinates), with the field's font size.
pub(crate) fn set_area(win: WinId, area: Rect, font_size: f32) {
    request(win, |r| {
        r.area = Some(area);
        r.font_size = Some(font_size);
    });
}

/// Whether the focused field takes several lines (Enter inserts a newline) or one (Enter is
/// "done"). Only Android's on-screen keyboard cares; elsewhere this does nothing.
pub(crate) fn set_multiline(multiline: bool) {
    set_kind(if multiline {
        Kind::Multiline
    } else {
        Kind::Text
    });
}

/// A password is being typed (`true`) or the field lost focus: the keyboard then offers no
/// predictions, suggestions or learning.
pub(crate) fn set_password(password: bool) {
    set_kind(if password { Kind::Password } else { Kind::Text });
}

/// A text field in `win` gained (`true`) or lost focus: the on-screen keyboard comes up or goes
/// away, and the input method is switched on or off. `password` says what the field takes.
pub(crate) fn set_active(win: Option<WinId>, active: bool, password: bool) {
    #[cfg(feature = "testing")]
    LAST_ACTIVE.with(|a| a.set(Some(active)));
    if let Some(win) = win {
        request(win, |r| {
            r.allowed = Some(active);
            r.password = Some(active && password);
        });
    }
    #[cfg(target_os = "android")]
    crate::android::set_ime_visible(active);
    #[cfg(not(target_os = "android"))]
    let _ = active;
}

/// The kind of text the on-screen keyboard is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// One line; Enter is "done".
    Text,
    /// Several lines; Enter is a newline.
    Multiline,
    /// A password.
    Password,
}

fn set_kind(kind: Kind) {
    #[cfg(target_os = "android")]
    crate::android::set_ime_kind(kind);
    #[cfg(not(target_os = "android"))]
    let _ = kind;
}

/// Gives the on-screen keyboard the text before the caret of the focused field, as context for
/// predictions and autocorrect. Only Android's keyboard keeps such a buffer; elsewhere this
/// does nothing.
pub(crate) fn set_context(before_caret: &str) {
    #[cfg(feature = "testing")]
    LAST_CONTEXT.with(|c| *c.borrow_mut() = Some(before_caret.to_owned()));
    #[cfg(target_os = "android")]
    crate::android::set_ime_context(before_caret);
    #[cfg(not(target_os = "android"))]
    let _ = before_caret;
}

/// The field committed the word the keyboard was composing (a button was tapped while typing):
/// the keyboard starts over, with `before_caret` as its context, so it doesn't compose that word
/// again. Only Android's keyboard keeps such a state; elsewhere this does nothing.
pub(crate) fn restart(before_caret: &str) {
    #[cfg(feature = "testing")]
    RESTARTS.with(|r| r.set(r.get() + 1));
    #[cfg(target_os = "android")]
    crate::android::restart_ime(before_caret);
    #[cfg(not(target_os = "android"))]
    let _ = before_caret;
}

#[cfg(feature = "testing")]
thread_local! {
    static RESTARTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static LAST_ACTIVE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    static LAST_CONTEXT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static LAST_REQUEST: std::cell::RefCell<Request> = const { std::cell::RefCell::new(Request {
        allowed: None,
        area: None,
        password: None,
        font_size: None,
    }) };
}

/// What the input method was last told: on or off, the caret area (logical window coordinates)
/// and whether a password is typed (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn last_request() -> (Option<bool>, Option<Rect>, Option<bool>) {
    LAST_REQUEST.with(|l| {
        let l = l.borrow();
        (l.allowed, l.area, l.password)
    })
}

/// The last text-before-the-caret handed to the keyboard (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn last_context() -> Option<String> {
    LAST_CONTEXT.with(|c| c.borrow().clone())
}

/// Whether the last request to the on-screen keyboard was to show (`true`) or hide it (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn last_active() -> Option<bool> {
    LAST_ACTIVE.with(|a| a.get())
}

/// How often the keyboard was asked to start over (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn restarts() -> usize {
    RESTARTS.with(|r| r.get())
}
