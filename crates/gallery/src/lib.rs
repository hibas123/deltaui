//! The deltaui gallery: one app that shows every feature, on desktop and on the web.
//!
//! - Desktop: `cargo run -p gallery`
//! - Web:     `cd crates/gallery && trunk serve`

mod chrome;
mod languages;
mod nav;
pub mod pages;
mod theme_editor;

use chrome::{fps_enabled, theme_choice};
use deltaui::prelude::*;
pub(crate) use nav::NARROW;
use nav::{
    PAGES, Page, page_visible, sidebar, sidebar_collapsed, sidebar_width, top_bar, url_page,
};

/// Loads the gallery's own catalogs (the library's texts are built in).
pub fn init_i18n() {
    for (locale, source) in [
        ("en", include_str!("i18n/en.txt")),
        ("de", include_str!("i18n/de.txt")),
        ("fr", include_str!("i18n/fr.txt")),
        ("es", include_str!("i18n/es.txt")),
    ] {
        i18n::add_catalog(locale, source);
    }
}

thread_local! {
    /// The width the current page has for its content (logical px): the window minus the
    /// sidebar and the page's padding. Made anew for every app instance.
    static ROOM: std::cell::RefCell<Option<Signal<f64>>> = const { std::cell::RefCell::new(None) };
}

thread_local! {
    /// Counts the pull-to-refresh gestures of the page scroll (pages that load data watch it).
    static REFRESHES: std::cell::RefCell<Option<Signal<u32>>> = const { std::cell::RefCell::new(None) };
}

/// Changes whenever the person pulls the page down to refresh it. Read it in a resource's
/// source to load again.
pub(crate) fn refresh_tick() -> u32 {
    REFRESHES.with(|r| r.borrow().map(|s| s.get())).unwrap_or(0)
}

/// `px`, but never wider than the page's room: for content that has a comfortable width on a
/// large window and shrinks on a small one. Read inside a style, it follows the window.
pub(crate) fn cap(px: f64) -> f64 {
    // The card around most content takes padding (which grows with the theme's spacing) and
    // border.
    let room = ROOM.with(|r| r.borrow().map(|s| s.get())).unwrap_or(2000.0);
    px.min(room - 2.0 * deltaui::space(16.0) - 4.0).max(120.0)
}

/// Whether the page has little room (a phone): layouts then stack instead of sitting side by
/// side. Reactive, like [`cap`].
pub(crate) fn compact() -> bool {
    ROOM.with(|r| r.borrow().map(|s| s.get())).unwrap_or(2000.0) < 520.0
}

pub fn app() -> impl View {
    init_i18n();
    // Made before the pages: they read it while they are built (and an earlier app instance's
    // signal, in the same thread, is disposed).
    let refreshes = signal(0u32);
    REFRESHES.with(|r| *r.borrow_mut() = Some(refreshes));
    // Dark / light mode, the accent color and the font size follow the system's settings where
    // the platform reports them (the Linux settings portal, Android, Windows, the web, ...).
    deltaui::follow_system_theme();
    deltaui::follow_system_accent();
    deltaui::follow_system_font_scale();
    // The theme choice lives as long as the app: the sidebar is rebuilt every time the drawer of a
    // narrow window opens, and a choice made there would be gone (and reset the theme) with it.
    theme_choice();
    fps_enabled();
    // Whatever other apps share to the gallery shows up as a message.
    deltaui::on_incoming(|content| {
        use deltaui::Incoming;
        let message = match content {
            Incoming::Text(text) => {
                format!("Shared text: {}", text.chars().take(80).collect::<String>())
            }
            Incoming::Url(url) => format!("Shared link: {url}"),
            Incoming::Files(files) => format!(
                "Shared {} file(s): {}",
                files.len(),
                files
                    .iter()
                    .map(|f| f.name().to_owned())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        let message = match deltaui::incoming_subject() {
            Some(subject) => format!("{message} ({subject})"),
            None => message,
        };
        deltaui::toast(deltaui::Toast::new(message));
    });
    // The page's room: measured on the page itself (below), guessed from the window until the
    // first layout.
    let room = {
        let width = use_window().size().width;
        let guess = if width < NARROW {
            width - 24.0
        } else {
            width - sidebar_width(sidebar_collapsed().get_untracked()) - 48.0
        };
        let signal = Signal::new(guess);
        ROOM.with(|r| *r.borrow_mut() = Some(signal));
        signal
    };
    // The page you were on survives a restart (and Android killing the app in the background);
    // a page named in the URL wins.
    let current = persisted("page", Page::Counter);
    if let Some(page) = url_page() {
        current.set(page);
    }
    provide_context(current);
    let pages = vec![
        pages::counter().into_any(),
        pages::inputs().into_any(),
        pages::forms().into_any(),
        pages::layout().into_any(),
        pages::todos().into_any(),
        pages::lists().into_any(),
        pages::inventory().into_any(),
        pages::table_tree().into_any(),
        pages::async_page().into_any(),
        pages::reactivity().into_any(),
        pages::overlays().into_any(),
        pages::menus().into_any(),
        pages::more_widgets().into_any(),
        pages::visuals().into_any(),
        pages::icon_set().into_any(),
        pages::canvas().into_any(),
        pages::charts().into_any(),
        pages::nodes().into_any(),
        pages::gestures().into_any(),
        pages::motion().into_any(),
        pages::video_page().into_any(),
        pages::accessibility().into_any(),
        pages::windows().into_any(),
        theme_editor::theme_editor().into_any(),
        languages::languages().into_any(),
        #[cfg(feature = "bench")]
        pages::bench().into_any(),
    ];
    let active = move || {
        PAGES
            .iter()
            .position(|(p, _)| *p == current.get())
            .unwrap_or(0)
    };
    let window = use_window();
    let narrow = move || window.size().width < NARROW;
    let menu_open = signal(false);
    // Choosing a page closes the menu.
    effect(move || {
        current.get();
        menu_open.set(false);
    });
    // Pulling the page down at the top refreshes it: the Async page loads again, the rest just
    // shows the spinner for a moment.
    let refreshing = signal(false);
    let padding = move || if narrow() { 12.0 } else { 24.0 };
    let page = scroll(
        ui! {
            switcher(active, style: { padding: padding() }) { ..pages }
        }
        .on_width(move |w| room.set_if_changed(w - 2.0 * untrack(padding))),
    )
    .pull_to_refresh(
        move || {
            refreshing.set(true);
            refreshes.update(|n| *n += 1);
            spawn_local(async move {
                sleep(std::time::Duration::from_millis(900)).await;
                refreshing.set(false);
            });
        },
        move || refreshing.get(),
    )
    .flex(1.0);
    ui! {
        column {
            style { gap: 0.0, fill_width, fill_height },
            show(narrow, move || top_bar(current, menu_open)),
            row(flex: 1.0) {
                style { gap: 0.0 },
                show(move || !narrow(), move || sidebar(current, false)),
                page,
            },
            drawer(menu_open, Edge::Left, move || sidebar(current, true)).swipe_open(),
        }
    }
}

/// The Android entry point (called by the activity's native glue).
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: deltaui::android::AndroidApp) {
    deltaui::android::init(app);
    init_i18n();
    deltaui::i18n::use_system_locale();
    deltaui::App::new("deltaui gallery")
        .crash_reports(true)
        .run(self::app)
        .unwrap();
}
