//! What kind of text the on-screen keyboard should offer.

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

/// A text field gained (`true`) or lost focus: the on-screen keyboard comes up or goes away.
/// Only Android has one to manage; elsewhere this does nothing.
pub(crate) fn set_active(active: bool) {
    #[cfg(feature = "testing")]
    LAST_ACTIVE.with(|a| a.set(Some(active)));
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
