//! The deltaui gallery: one app that shows every feature, on desktop and on the web.
//!
//! - Desktop: `cargo run -p gallery`
//! - Web:     `cd crates/gallery && trunk serve`

mod languages;
pub mod pages;
mod theme_editor;

use deltaui::prelude::*;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Page {
    Counter,
    Inputs,
    Forms,
    Layout,
    Todos,
    Lists,
    Async,
    Overlays,
    Menus,
    TableTree,
    More,
    Visuals,
    Canvas,
    Gestures,
    Windows,
    Theme,
    Languages,
}

/// Each page with the key of its name in the catalogs (`nav.<key>`).
const PAGES: [(Page, &str); 17] = [
    (Page::Counter, "counter"),
    (Page::Inputs, "inputs"),
    (Page::Forms, "forms"),
    (Page::Layout, "layout"),
    (Page::Todos, "todos"),
    (Page::Lists, "lists"),
    (Page::Async, "async"),
    (Page::Overlays, "overlays"),
    (Page::Menus, "menus"),
    (Page::TableTree, "table"),
    (Page::More, "more"),
    (Page::Visuals, "visuals"),
    (Page::Canvas, "canvas"),
    (Page::Gestures, "gestures"),
    (Page::Windows, "windows"),
    (Page::Theme, "theme"),
    (Page::Languages, "languages"),
];

fn nav_item(current: Signal<Page>, page: Page, key: &'static str) -> impl View {
    let selected = move || current.get() == page;
    // A tab turned on its side: the indicator is the bar at the right edge.
    button(
        row((
            text(t(format!("nav.{key}"))).style(|s| s.padding_xy(12.0, 8.0)),
            spacer(),
            container(empty())
                .style(move |s| tab_indicator_style(s, selected()).width(3.0).fill_height()),
        ))
        .style(|s| s.fill_width()),
    )
    .on_click(move || current.set(page))
    .style(move |s| {
        let s = s
            .fill_width()
            .padding(0.0)
            .border(0.0, Color::TRANSPARENT)
            .background(Color::TRANSPARENT)
            .pressed(|s| s.background(theme().control_active))
            // The glow belongs to the indicator, not to the whole entry.
            .focused(|s| s.shadow(0.0, 0.0, 0.0, Color::TRANSPARENT));
        tab_style(s, selected())
    })
}

const ICON_MENU: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h16"/><path d="M4 12h16"/><path d="M4 18h16"/></svg>"#;

/// Below this window width (logical px) the sidebar moves into a drawer.
pub(crate) const NARROW: f64 = 700.0;

/// The bar on narrow windows: the menu button and the current page's name.
fn top_bar(current: Signal<Page>, menu_open: Signal<bool>) -> impl View {
    let title = move || {
        let key = PAGES
            .iter()
            .find(|(p, _)| *p == current.get())
            .map_or("counter", |(_, key)| *key);
        t(format!("nav.{key}"))
    };
    ui! {
        row(align: Align::Center) {
            style { gap: 8.0, padding_xy: (8.0, 6.0), background: theme().surface },
            button(
                label: t("nav.menu"),
                on_click: move || menu_open.set(true),
                style: { padding: 8.0, background: Color::TRANSPARENT, border: (0.0, Color::TRANSPARENT) },
            ) {
                svg_icon(ICON_MENU, style: { size: (24.0, 24.0) })
            },
            text(title).font_size(18.0).bold(),
        }
    }
}

/// `in_drawer`: fill the drawer instead of being a fixed-width column.
fn sidebar(current: Signal<Page>, in_drawer: bool) -> impl View {
    let items: Vec<_> = PAGES
        .iter()
        .map(|&(page, key)| nav_item(current, page, key))
        .collect();
    ui! {
        column(align: Align::Start) {
            style {
                width: if in_drawer { 268.0 } else { 190.0 },
                fill_height,
                padding: if in_drawer { 0.0 } else { 16.0 },
                gap: 4.0,
                background: theme().surface,
            },
            text("deltaui").font_size(20.0).bold(),
            text("gallery", style: { color: theme().text_muted }),
            // The pages scroll when the screen is too short for all of them; the settings below
            // stay in view.
            scroll(flex: 1.0) {
                column {
                    style { gap: 2.0, padding_each: (12.0, 0.0, 12.0, 0.0) },
                    ..items,
                },
            },
            row(align: Align::Center) { text(t("nav.language")), spacer(), language_picker() },
            row(align: Align::Center) { text(t("nav.dark")), spacer(), switch_theme() },
            row(align: Align::Center) { text(t("nav.cybercore")), spacer(), switch_cybercore() },
            fps_counter(),
        }
    }
}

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

fn language_of(locale: &str) -> String {
    locale.split('-').next().unwrap_or("en").to_string()
}

/// A dropdown with every language that has a catalog; `deltaui::i18n` does the switching.
fn language_picker() -> impl View {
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
    dropdown(language, options).style(|s| s.width(100.0))
}

/// The theme the gallery's two switches choose: Cybercore wins over dark/light.
#[derive(Clone, Copy)]
struct ThemeChoice {
    dark: Signal<bool>,
    cybercore: Signal<bool>,
}

fn theme_choice() -> ThemeChoice {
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
fn fps_counter() -> impl View {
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
            switch(on),
        }
    }
}

fn fps_enabled() -> Signal<bool> {
    if let Some(on) = use_context::<FpsEnabled>() {
        return on.0;
    }
    let on = signal(false);
    provide_context(FpsEnabled(on));
    on
}

/// The state of the FPS switch, kept at the app root: the sidebar is rebuilt with the drawer.
#[derive(Clone, Copy)]
struct FpsEnabled(Signal<bool>);

fn switch_theme() -> impl View {
    switch(theme_choice().dark)
}

fn switch_cybercore() -> impl View {
    switch(theme_choice().cybercore)
}

/// Returns a closure telling whether `page` is the visible page, so pages can pause
/// timers and animations while hidden.
pub(crate) fn page_visible(page: Page) -> impl Fn() -> bool + Clone + 'static {
    let current = use_context::<Signal<Page>>();
    move || current.is_none_or(|c| c.get() == page)
}

/// The page named in the URL (`#visuals`), so pages can be linked to on the web.
fn url_page() -> Option<Page> {
    #[cfg(target_arch = "wasm32")]
    if let Some(hash) = web_sys::window().and_then(|w| w.location().hash().ok()) {
        let key = hash.trim_start_matches('#');
        if let Some((page, _)) = PAGES.iter().find(|(_, k)| *k == key) {
            return Some(*page);
        }
    }
    // `DELTAUI_PAGE=lists` starts on a page (benchmarks, screenshots).
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(key) = std::env::var("DELTAUI_PAGE")
        && let Some((page, _)) = PAGES.iter().find(|(_, k)| *k == key)
    {
        return Some(*page);
    }
    None
}

/// Pages are saved by their navigation key.
impl deltaui::persist::Persist for Page {
    fn encode(&self) -> String {
        PAGES
            .iter()
            .find(|(p, _)| p == self)
            .map_or("counter", |(_, k)| k)
            .to_owned()
    }

    fn decode(text: &str) -> Option<Self> {
        PAGES.iter().find(|(_, k)| *k == text).map(|(p, _)| *p)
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
    // The card around most content takes padding and border.
    let room = ROOM.with(|r| r.borrow().map(|s| s.get())).unwrap_or(2000.0);
    px.min(room - 36.0).max(120.0)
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
    // Dark / light mode and the font size follow the system's settings where the platform
    // reports them (Android, Windows, the web, ...).
    deltaui::follow_system_theme();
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
        deltaui::toast(deltaui::Toast::new(message));
    });
    {
        let window = use_window();
        let room = move || {
            let width = window.size().width;
            if width < NARROW {
                width - 24.0
            } else {
                width - 190.0 - 48.0
            }
        };
        let signal = Signal::new(room());
        ROOM.with(|r| *r.borrow_mut() = Some(signal));
        effect(move || signal.set_if_changed(room()));
    }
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
        pages::async_page().into_any(),
        pages::overlays().into_any(),
        pages::menus().into_any(),
        pages::table_tree().into_any(),
        pages::more_widgets().into_any(),
        pages::visuals().into_any(),
        pages::canvas().into_any(),
        pages::gestures().into_any(),
        pages::windows().into_any(),
        theme_editor::theme_editor().into_any(),
        languages::languages().into_any(),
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
    let page = scroll(ui! {
        switcher(active, style: { padding: if narrow() { 12.0 } else { 24.0 } }) { ..pages }
    })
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
                style { gap: 0.0, fill_width },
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
    deltaui::App::new("deltaui gallery").run(self::app).unwrap();
}
