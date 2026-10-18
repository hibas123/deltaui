//! What kind of text the on-screen keyboard should offer.

/// Whether the focused field takes several lines (Enter inserts a newline) or one (Enter is
/// "done"). Only Android's on-screen keyboard cares; elsewhere this does nothing.
pub(crate) fn set_multiline(multiline: bool) {
    #[cfg(target_os = "android")]
    crate::android::set_ime_multiline(multiline);
    #[cfg(not(target_os = "android"))]
    let _ = multiline;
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

#[cfg(feature = "testing")]
thread_local! {
    static LAST_CONTEXT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The last text-before-the-caret handed to the keyboard (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn last_context() -> Option<String> {
    LAST_CONTEXT.with(|c| c.borrow().clone())
}
