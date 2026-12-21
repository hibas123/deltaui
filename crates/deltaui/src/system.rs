//! Settings the user made in the system: dark or light mode, accent color, high contrast, font
//! size.
//!
//! The hosts report them (the settings portal and winit's theme on the Linux desktop, winit's
//! theme on Windows and macOS, `Configuration` on Android, `prefers-color-scheme` and
//! `prefers-contrast` on the web); [`follow_system_theme`], [`follow_system_accent`] and
//! [`follow_system_font_scale`] apply them to the app's theme.

use std::cell::RefCell;

use deltaui_reactive::{Effect, Owner, Signal};

use crate::theme::{Theme, update_theme};

struct Settings {
    dark: Signal<bool>,
    /// Whether the host has told us the mode at all (some platforms never do).
    dark_known: Signal<bool>,
    font_scale: Signal<f64>,
    accent: Signal<Option<peniko::Color>>,
    high_contrast: Signal<bool>,
    app_state: Signal<AppState>,
    /// Windows that currently have focus.
    focused: RefCell<Vec<usize>>,
}

/// Whether the app is in front of the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AppState {
    /// One of the app's windows has focus (on Android: the activity is resumed).
    #[default]
    Foreground,
    /// No window has focus (on Android: the activity is paused or stopped).
    Background,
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
                accent: Signal::new(None),
                high_contrast: Signal::new(false),
                app_state: Signal::new(AppState::Foreground),
                focused: RefCell::new(Vec::new()),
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

/// The accent color the person chose for the desktop (reactive; `None` where there is none or
/// the platform doesn't say). Linux (the settings portal) reports it so far.
pub fn accent_color() -> Signal<Option<peniko::Color>> {
    with_settings(|s| s.accent)
}

/// Whether the person asked for more contrast (reactive): the desktop's high contrast setting
/// on Linux, `prefers-contrast: more` on the web.
pub fn prefers_high_contrast() -> Signal<bool> {
    with_settings(|s| s.high_contrast)
}

/// Whether the app is in the foreground (reactive): one of its windows has focus, or on Android
/// the activity is resumed. Use it to refresh data when the user comes back; see [`on_resume`].
pub fn app_state() -> Signal<AppState> {
    with_settings(|s| s.app_state)
}

/// Runs `f` every time the app comes back to the foreground (not for the initial start). Call it
/// while building the app: it lives as long as the component that calls it.
pub fn on_resume(f: impl FnMut() + 'static) {
    let f = crate::util::shared0(f);
    on_state(AppState::Foreground, move || f());
}

/// Runs `f` every time the app goes to the background; see [`on_resume`].
pub fn on_pause(f: impl FnMut() + 'static) {
    let f = crate::util::shared0(f);
    on_state(AppState::Background, move || f());
}

fn on_state(target: AppState, f: impl Fn() + 'static) {
    let state = app_state();
    let first = std::cell::Cell::new(true);
    Effect::new(move || {
        let now = state.get();
        if !first.replace(false) && now == target {
            deltaui_reactive::untrack(&f);
        }
    });
}

/// A window gained or lost focus. The app is in the background when none has focus.
pub(crate) fn report_window_focus(window: usize, focused: bool) {
    let (signal, state) = with_settings(|s| {
        let mut set = s.focused.borrow_mut();
        set.retain(|w| *w != window);
        if focused {
            set.push(window);
        }
        let state = if set.is_empty() {
            AppState::Background
        } else {
            AppState::Foreground
        };
        (s.app_state, state)
    });
    // Hooks may read the system settings again.
    signal.set_if_changed(state);
}

/// Android took the surface away (`suspended`) or gave it back (`resumed`); no focus event
/// is guaranteed in between.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn report_suspended(suspended: bool) {
    if suspended {
        with_settings(|s| s.focused.borrow_mut().clear());
    }
    app_state().set_if_changed(if suspended {
        AppState::Background
    } else {
        AppState::Foreground
    });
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

#[allow(dead_code)]
pub(crate) fn report_accent(accent: Option<peniko::Color>) {
    accent_color().set_if_changed(accent);
}

#[allow(dead_code)]
pub(crate) fn report_high_contrast(on: bool) {
    prefers_high_contrast().set_if_changed(on);
}

#[allow(dead_code)]
pub(crate) fn report_font_scale(scale: f64) {
    font_scale().set_if_changed(scale.clamp(0.5, 3.0));
}

/// Switches between [`Theme::dark`] and [`Theme::light`] with the system's setting, now and
/// whenever it changes; when the person asked for more contrast ([`prefers_high_contrast`]),
/// between [`Theme::high_contrast_dark`] and [`Theme::high_contrast_light`]. Font size, corner radius and spacing of the current theme stay. Call it
/// while building the app (it lives as long as the component that calls it).
///
/// Changing the theme yourself (a theme editor) is possible; the next change of the system
/// setting switches back to the system's mode.
pub fn follow_system_theme() {
    let dark = prefers_dark();
    let contrast = prefers_high_contrast();
    let known = with_settings(|s| s.dark_known);
    Effect::new(move || {
        let dark = dark.get();
        let contrast = contrast.get();
        if !known.get() && !contrast {
            // The platform doesn't say: keep the app's own theme.
            return;
        }
        let current = crate::theme::theme_untracked();
        let mut next = match (dark, contrast) {
            (true, false) => Theme::dark(),
            (false, false) => Theme::light(),
            (true, true) => Theme::high_contrast_dark(),
            (false, true) => Theme::high_contrast_light(),
        };
        next.font_size = current.font_size;
        next.radius = current.radius;
        next.spacing = current.spacing;
        crate::theme::set_theme(next);
    });
}

/// Uses the desktop's accent color in the theme ([`Theme::with_accent`]), now and whenever it
/// changes; where the desktop has none, the theme's own accent stays. Call it after
/// [`follow_system_theme`] if you use both, while building the app.
pub fn follow_system_accent() {
    let accent = accent_color();
    let dark = prefers_dark();
    Effect::new(move || {
        // Read with the mode: switching dark and light builds a new theme with its own accent.
        dark.get();
        // A high-contrast theme keeps its own accent, chosen for contrast.
        if prefers_high_contrast().get() {
            return;
        }
        if let Some(a) = accent.get() {
            let current = crate::theme::theme_untracked();
            if current.accent != a {
                crate::theme::set_theme(current.with_accent(a));
            }
        }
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
