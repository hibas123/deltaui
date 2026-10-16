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
    ui! {
        button(
            on_click: move || current.set(page),
            style: {
                fill_width,
                padding_xy: (12.0, 8.0),
                radius: theme().radius,
                border: (0.0, Color::TRANSPARENT),
                background: Color::TRANSPARENT,
                color: theme().text_muted,
                hovered { background: theme().control_hover },
                pressed { background: theme().control_active },
                when(current.get() == page) {
                    background: theme().accent,
                    color: theme().on_accent,
                    hovered { background: theme().accent_hover },
                },
            },
        ) {
            row { text(t(format!("nav.{key}"))), spacer() },
        }
    }
}

fn sidebar(current: Signal<Page>) -> impl View {
    let items: Vec<_> = PAGES
        .iter()
        .map(|&(page, key)| nav_item(current, page, key))
        .collect();
    ui! {
        column(align: Align::Start) {
            style {
                width: 190.0,
                fill_height,
                padding: 16.0,
                gap: 4.0,
                background: theme().surface,
            },
            text("deltaui").font_size(20.0).bold(),
            text("gallery", style: { color: theme().text_muted }),
            column {
                style { gap: 2.0, padding_each: (12.0, 0.0, 12.0, 0.0) },
                ..items,
            },
            spacer(),
            row(align: Align::Center) { text(t("nav.language")), spacer(), language_picker() },
            row(align: Align::Center) { text(t("nav.dark")), spacer(), switch_theme() },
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

fn switch_theme() -> impl View {
    let dark = signal(theme().is_dark);
    // Ctrl+D (Cmd+D on macOS) toggles dark mode from anywhere in the app.
    on_shortcut(Shortcut::cmd_or_ctrl("d"), move || {
        dark.update(|d| *d = !*d)
    });
    effect(move || {
        set_theme(if dark.get() {
            Theme::dark()
        } else {
            Theme::light()
        })
    });
    switch(dark)
}

/// Returns a closure telling whether `page` is the visible page, so pages can pause
/// timers and animations while hidden.
pub(crate) fn page_visible(page: Page) -> impl Fn() -> bool + Clone + 'static {
    let current = use_context::<Signal<Page>>();
    move || current.is_none_or(|c| c.get() == page)
}

/// The page named in the URL (`#visuals`), so pages can be linked to on the web.
fn initial_page() -> Page {
    #[cfg(target_arch = "wasm32")]
    if let Some(hash) = web_sys::window().and_then(|w| w.location().hash().ok()) {
        let key = hash.trim_start_matches('#');
        if let Some((page, _)) = PAGES.iter().find(|(_, k)| *k == key) {
            return *page;
        }
    }
    Page::Counter
}

pub fn app() -> impl View {
    init_i18n();
    let current = signal(initial_page());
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
    ui! {
        row {
            style { gap: 0.0, fill_width, fill_height },
            sidebar(current),
            scroll(flex: 1.0) {
                switcher(active, style: { padding: 24.0 }) { ..pages },
            },
        }
    }
}
