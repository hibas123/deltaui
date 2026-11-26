//! The sidebar's controls: language, theme and FPS.

use deltaui::prelude::*;

pub(crate) fn language_of(locale: &str) -> String {
    locale.split('-').next().unwrap_or("en").to_string()
}

/// A dropdown with every language that has a catalog; `deltaui::i18n` does the switching.
pub(crate) fn language_picker() -> impl View {
    let language = signal(language_of(&i18n::locale()));
    // The locale may change from elsewhere (e.g. the system language at startup).
    effect(move || language.set_if_changed(language_of(&i18n::locale())));
    effect(move || {
        let chosen = language.get();
        // Keep a regional variant such as `en-GB` while the language stays the same.
        if language_of(&untrack(i18n::locale)) != chosen {
            i18n::set_locale(&chosen);
        }
    });
    let options: Vec<_> = i18n::available_locales()
        .into_iter()
        .map(|l| (l.clone(), i18n::locale_name(&l)))
        .collect();
    // The room next to its label, up to 120 px (the label grows with the font).
    dropdown(language, options)
        .flex(1.0)
        .style(|s| s.max_width(120.0).min_width(0.0))
}

/// The theme the gallery's two switches choose: Cybercore wins over dark/light.
#[derive(Clone, Copy)]
pub(crate) struct ThemeChoice {
    dark: Signal<bool>,
    cybercore: Signal<bool>,
}

pub(crate) fn theme_choice() -> ThemeChoice {
    if let Some(choice) = use_context::<ThemeChoice>() {
        return choice;
    }
    let choice = ThemeChoice {
        dark: signal(theme().is_dark),
        // `DELTAUI_THEME=cybercore` starts with that theme (screenshots).
        cybercore: signal(
            cfg!(not(target_arch = "wasm32"))
                && std::env::var("DELTAUI_THEME").is_ok_and(|t| t == "cybercore"),
        ),
    };
    provide_context(choice);
    // Ctrl+D (Cmd+D on macOS) toggles dark mode from anywhere in the app.
    on_shortcut(Shortcut::cmd_or_ctrl("d"), move || {
        choice.dark.update(|d| *d = !*d)
    });
    effect(move || {
        set_theme(if choice.cybercore.get() {
            Theme::cybercore()
        } else if choice.dark.get() {
            Theme::dark()
        } else {
            Theme::light()
        })
    });
    choice
}

/// The "FPS" switch with the measured frame rate beside it. Windows only redraw when something
/// changed, so it reads "idle" while nothing moves; scroll or drag to see the rate.
pub(crate) fn fps_counter() -> impl View {
    let on = fps_enabled();
    let label = signal(String::new());
    // Frames per tick of the last second; the oldest ticks without any frame are skipped, so a
    // short burst isn't averaged over time that was idle.
    let samples = std::rc::Rc::new(std::cell::RefCell::new(std::collections::VecDeque::new()));
    let last = std::cell::Cell::new(deltaui::frames_painted());
    // Changing the label repaints (up to three frames); those frames aren't the app's, so they aren't counted.
    let own = std::cell::Cell::new(0);
    const TICK: std::time::Duration = std::time::Duration::from_millis(250);
    interval_while(
        move || on.get(),
        TICK,
        move || {
            let now = deltaui::frames_painted();
            let mut samples = samples.borrow_mut();
            samples.push_back((now - last.replace(now)).saturating_sub(own.take()));
            if samples.len() > 4 {
                samples.pop_front();
            }
            let active: Vec<u64> = samples.iter().copied().skip_while(|&n| n == 0).collect();
            // One or two stray frames in a second (a caret, a timer) are not a frame rate.
            let text = if active.iter().sum::<u64>() <= 2 {
                "idle".to_owned()
            } else {
                let fps =
                    active.iter().sum::<u64>() as f64 / (active.len() as f64 * TICK.as_secs_f64());
                format!("{fps:.0}")
            };
            // Writing the same text again would repaint, and show up as a frame itself.
            if label.with(|l| *l != text) {
                label.set(text);
                own.set(3);
            }
        },
    );
    ui! {
        row(align: Align::Center) {
            style { gap: 8.0 },
            text(t("nav.fps")),
            spacer(),
            text(move || if on.get() { label.get() } else { String::new() },
                style: { color: theme().text_muted }),
            switch(on).accessible_name(t("nav.fps")),
        }
    }
}

pub(crate) fn fps_enabled() -> Signal<bool> {
    if let Some(on) = use_context::<FpsEnabled>() {
        return on.0;
    }
    let on = signal(false);
    provide_context(FpsEnabled(on));
    on
}

/// The state of the FPS switch, kept at the app root: the sidebar is rebuilt with the drawer.
#[derive(Clone, Copy)]
pub(crate) struct FpsEnabled(Signal<bool>);

pub(crate) fn switch_theme() -> impl View {
    switch(theme_choice().dark)
}

pub(crate) fn switch_cybercore() -> impl View {
    switch(theme_choice().cybercore)
}
