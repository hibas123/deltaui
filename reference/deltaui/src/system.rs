//! Settings the user made in the system: dark or light mode, font size.
//!
//! The hosts report them (winit's theme on the desktop, `Configuration` on Android,
//! `prefers-color-scheme` on the web); [`follow_system_theme`] and
//! [`follow_system_font_scale`] apply them to the app's theme.

use std::cell::RefCell;

use deltaui_reactive::{Effect, Owner, Signal};

use crate::theme::{Theme, update_theme};

struct Settings {
    dark: Signal<bool>,
    /// Whether the host has told us the mode at all (some platforms never do).
    dark_known: Signal<bool>,
    font_scale: Signal<f64>,
}

thread_local! {
    static SETTINGS: RefCell<Option<Settings>> = const { RefCell::new(None) };
}

fn with_settings<R>(f: impl FnOnce(&Settings) -> R) -> R {
    SETTINGS.with(|s| {
        let mut s = s.borrow_mut();
        let settings = s.get_or_insert_with(|| {
            // Outlives every component.
            Owner::new_root().with(|| Settings {
                dark: Signal::new(false),
                dark_known: Signal::new(false),
                font_scale: Signal::new(1.0),
            })
        });
        f(settings)
    })
}

/// Whether the system is set to dark mode (reactive). `false` where the platform doesn't say.
pub fn prefers_dark() -> Signal<bool> {
    with_settings(|s| s.dark)
}

/// The system's font size setting as a factor of the default (1.0 = default; reactive). On
/// Android this is "Font size" in the display settings.
pub fn font_scale() -> Signal<f64> {
    with_settings(|s| s.font_scale)
}

#[cfg_attr(
    not(any(target_os = "android", target_arch = "wasm32", test)),
    allow(dead_code)
)]
pub(crate) fn report_dark(dark: bool) {
    deltaui_reactive::batch(|| {
        with_settings(|s| s.dark_known.set_if_changed(true));
        prefers_dark().set_if_changed(dark);
    });
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn report_font_scale(scale: f64) {
    font_scale().set_if_changed(scale.clamp(0.5, 3.0));
}

/// Switches between [`Theme::dark`] and [`Theme::light`] with the system's setting, now and
/// whenever it changes. Font size, corner radius and spacing of the current theme stay. Call it
/// while building the app (it lives as long as the component that calls it).
///
/// Changing the theme yourself (a theme editor) is possible; the next change of the system
/// setting switches back to the system's mode.
pub fn follow_system_theme() {
    let dark = prefers_dark();
    let known = with_settings(|s| s.dark_known);
    Effect::new(move || {
        let dark = dark.get();
        if !known.get() {
            // The platform doesn't say: keep the app's own theme.
            return;
        }
        let current = crate::theme::theme_untracked();
        let mut next = if dark { Theme::dark() } else { Theme::light() };
        next.font_size = current.font_size;
        next.radius = current.radius;
        next.spacing = current.spacing;
        crate::theme::set_theme(next);
    });
}

/// Scales the theme's font size by the system's font size setting, now and whenever it changes
/// (the size you set before stays the base).
pub fn follow_system_font_scale() {
    let scale = font_scale();
    let applied = std::cell::Cell::new(1.0f64);
    Effect::new(move || {
        let scale = scale.get();
        let factor = scale / applied.replace(scale);
        if (factor - 1.0).abs() > f64::EPSILON {
            update_theme(|t| t.font_size = (f64::from(t.font_size) * factor) as f32);
        }
    });
}
