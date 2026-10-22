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
    Reactivity,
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
const PAGES: [(Page, &str); 18] = [
    (Page::Counter, "counter"),
    (Page::Inputs, "inputs"),
    (Page::Forms, "forms"),
    (Page::Layout, "layout"),
    (Page::Todos, "todos"),
    (Page::Lists, "lists"),
    (Page::TableTree, "table"),
    (Page::Async, "async"),
    (Page::Reactivity, "reactivity"),
    (Page::Overlays, "overlays"),
    (Page::Menus, "menus"),
    (Page::More, "more"),
    (Page::Visuals, "visuals"),
    (Page::Canvas, "canvas"),
    (Page::Gestures, "gestures"),
    (Page::Windows, "windows"),
    (Page::Theme, "theme"),
    (Page::Languages, "languages"),
];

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

macro_rules! nav_svg {
    ($body:expr) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
            $body,
            "</svg>"
        )
    };
}

/// The icon beside a page in the sidebar.
fn page_icon(page: Page) -> &'static str {
    match page {
        Page::Counter => nav_svg!(r#"<circle cx="12" cy="12" r="9"/><path d="M12 8v8M8 12h8"/>"#),
        Page::Inputs => {
            nav_svg!(r#"<rect x="3" y="7" width="18" height="10" rx="2"/><path d="M7 11v2"/>"#)
        }
        Page::Forms => {
            nav_svg!(r#"<path d="M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01"/>"#)
        }
        Page::Layout => {
            nav_svg!(
                r#"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M9 3v18M9 12h12"/>"#
            )
        }
        Page::Todos => nav_svg!(
            r#"<path d="M9 11l3 3 8-8"/><path d="M20 12v7a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h9"/>"#
        ),
        Page::Lists => nav_svg!(
            r#"<rect x="3" y="4" width="18" height="4" rx="1"/><rect x="3" y="10" width="18" height="4" rx="1"/><rect x="3" y="16" width="18" height="4" rx="1"/>"#
        ),
        Page::TableTree => nav_svg!(
            r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 10h18M3 15h18M9 4v16"/>"#
        ),
        Page::Async => {
            nav_svg!(r#"<path d="M21 12a9 9 0 1 1-3-6.7"/><path d="M21 3v6h-6"/>"#)
        }
        Page::Reactivity => nav_svg!(r#"<path d="M13 2L4 14h7l-1 8 9-12h-7z"/>"#),
        Page::Overlays => nav_svg!(r#"<path d="M12 3l9 5-9 5-9-5z"/><path d="M3 13l9 5 9-5"/>"#),
        Page::Menus => nav_svg!(r#"<path d="M4 6h16M4 12h16M4 18h16"/>"#),
        Page::More => nav_svg!(
            r#"<rect x="3" y="3" width="7" height="7"/><rect x="14" y="3" width="7" height="7"/><rect x="3" y="14" width="7" height="7"/><rect x="14" y="14" width="7" height="7"/>"#
        ),
        Page::Visuals => nav_svg!(
            r#"<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="9" cy="9" r="2"/><path d="M21 15l-5-5L5 21"/>"#
        ),
        Page::Canvas => nav_svg!(
            r#"<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>"#
        ),
        Page::Gestures => nav_svg!(
            r#"<path d="M5 9l-3 3 3 3M9 5l3-3 3 3M15 19l-3 3-3-3M19 9l3 3-3 3M2 12h20M12 2v20"/>"#
        ),
        Page::Windows => {
            nav_svg!(r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18"/>"#)
        }
        Page::Theme => nav_svg!(
            r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>"#
        ),
        Page::Languages => nav_svg!(
            r#"<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>"#
        ),
    }
}

/// The group a page belongs to in the sidebar (`nav.section.<key>`); the pages of a group are
/// next to each other in [`PAGES`].
fn section_of(page: Page) -> &'static str {
    match page {
        Page::Counter | Page::Inputs | Page::Forms | Page::Layout => "basics",
        Page::Todos | Page::Lists | Page::TableTree | Page::Async | Page::Reactivity => "data",
        Page::Overlays
        | Page::Menus
        | Page::More
        | Page::Visuals
        | Page::Canvas
        | Page::Gestures
        | Page::Windows => "interface",
        Page::Theme | Page::Languages => "app",
    }
}

/// Whether the sidebar shows only icons. Kept at the app root: the sidebar is rebuilt with the
/// drawer.
fn sidebar_collapsed() -> Signal<bool> {
    if let Some(c) = use_context::<SidebarCollapsed>() {
        return c.0;
    }
    let collapsed = persisted("sidebar_collapsed", false);
    provide_context(SidebarCollapsed(collapsed));
    collapsed
}

#[derive(Clone, Copy)]
struct SidebarCollapsed(Signal<bool>);

/// Width of the sidebar column (logical px).
fn sidebar_width(collapsed: bool) -> f64 {
    if collapsed { 64.0 } else { 190.0 }
}

/// `in_drawer`: fill the drawer instead of being a fixed-width column; it is never collapsed.
fn sidebar(current: Signal<Page>, in_drawer: bool) -> impl View {
    let rail = if in_drawer {
        signal(false)
    } else {
        sidebar_collapsed()
    };
    let mut nav = deltaui::sidebar(current).collapsed(rail);
    let mut section = "";
    for &(page, key) in PAGES.iter() {
        if section_of(page) != section {
            section = section_of(page);
            nav = nav.section(move || t(format!("nav.section.{section}")));
        }
        nav = nav.item(page, deltaui::Icon::svg(page_icon(page)), move || {
            t(format!("nav.{key}"))
        });
    }
    let toggle = (!in_drawer).then(|| {
        button(icon_dynamic(move || {
            if rail.get() {
                deltaui::Icon::ChevronRight
            } else {
                deltaui::Icon::ChevronLeft
            }
        }))
        .on_click(move || rail.update(|c| *c = !*c))
        .style(|s| s.padding_xy(6.0, 4.0))
        .tooltip(move || {
            if rail.get() {
                t("nav.expand")
            } else {
                t("nav.collapse")
            }
        })
    });
    let title = || {
        ui! {
            column(align: Align::Start) {
                text("deltaui").font_size(20.0).bold(),
                text("gallery", style: { color: theme().text_muted }),
            }
        }
    };
    let settings = || {
        ui! {
            column {
                style { gap: 4.0, fill_width },
                row(align: Align::Center) { text(t("nav.language")), spacer(), language_picker() },
                row(align: Align::Center) { text(t("nav.dark")), spacer(), switch_theme() },
                row(align: Align::Center) { text(t("nav.cybercore")), spacer(), switch_cybercore() },
                fps_counter(),
            }
        }
    };
    ui! {
        column(align: Align::Start) {
            style {
                width: if in_drawer { 268.0 } else { sidebar_width(rail.get()) },
                fill_height,
                padding: if in_drawer { 0.0 } else if rail.get() { 8.0 } else { 16.0 },
                gap: 4.0,
                background: theme().surface,
            },
            row(align: Align::Center) {
                style { fill_width },
                show(move || !rail.get(), title),
                spacer(),
                toggle,
            },
            // The pages scroll when the screen is too short for all of them; the settings below
            // stay in view.
            scroll(flex: 1.0) {
                nav.style(move |s| s
                    .width(if in_drawer { 252.0 } else if rail.get() { 48.0 } else { 174.0 })
                    .padding_xy(0.0, 8.0)
                    .background(Color::TRANSPARENT)),
            },
            show(move || !rail.get(), settings),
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
                width - sidebar_width(sidebar_collapsed().get()) - 48.0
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
        pages::table_tree().into_any(),
        pages::async_page().into_any(),
        pages::reactivity().into_any(),
        pages::overlays().into_any(),
        pages::menus().into_any(),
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
