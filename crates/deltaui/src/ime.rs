//! What kind of text the on-screen keyboard should offer.

/// Whether the focused field takes several lines (Enter inserts a newline) or one (Enter is
/// "done"). Only Android's on-screen keyboard cares; elsewhere this does nothing.
pub(crate) fn set_multiline(multiline: bool) {
    #[cfg(target_os = "android")]
    crate::android::set_ime_multiline(multiline);
    #[cfg(not(target_os = "android"))]
    let _ = multiline;
}
