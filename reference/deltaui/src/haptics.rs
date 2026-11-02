//! Haptic feedback: a short vibration for long presses and toggles on devices that have it
//! (Android). Everywhere else these calls do nothing.

/// What happened, which decides the pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Haptic {
    /// A long press was recognised (text selection, context menus, ...).
    LongPress,
    /// A switch, checkbox or radio button changed.
    Toggle,
}

/// Gives haptic feedback.
pub fn haptic(kind: Haptic) {
    #[cfg(target_os = "android")]
    crate::android::haptic(match kind {
        // HapticFeedbackConstants.LONG_PRESS / CONTEXT_CLICK (the latter needs API 23).
        Haptic::LongPress => 0,
        Haptic::Toggle => 6,
    });
    #[cfg(not(target_os = "android"))]
    let _ = kind;
}

/// Connects Masonry's text widgets (they recognise long presses themselves).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn install_hooks() {
    masonry::core::set_long_press_hook(|| haptic(Haptic::LongPress));
}
