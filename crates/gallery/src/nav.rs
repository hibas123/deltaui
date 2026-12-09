//! Pages, the sidebar and the top bar.

use crate::chrome::{fps_counter, language_picker, switch_cybercore, switch_theme};
use deltaui::prelude::*;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Page {
    Counter,
    Inputs,
    Forms,
    Layout,
    Todos,
    Lists,
    Inventory,
    Async,
    Reactivity,
    Overlays,
    Menus,
    TableTree,
    More,
    Visuals,
    IconSet,
    Canvas,
    Charts,
    Nodes,
    Gestures,
    Motion,
    Video,
    Accessibility,
    Windows,
    Theme,
    Languages,
    #[cfg(feature = "bench")]
    Bench,
}

/// Each page with the key of its name in the catalogs (`nav.<key>`).
pub(crate) const PAGES: &[(Page, &str)] = &[
    (Page::Counter, "counter"),
    (Page::Inputs, "inputs"),
    (Page::Forms, "forms"),
    (Page::Layout, "layout"),
    (Page::Todos, "todos"),
    (Page::Lists, "lists"),
    (Page::Inventory, "inventory"),
    (Page::TableTree, "table"),
    (Page::Async, "async"),
    (Page::Reactivity, "reactivity"),
    (Page::Overlays, "overlays"),
    (Page::Menus, "menus"),
    (Page::More, "more"),
    (Page::Visuals, "visuals"),
    (Page::IconSet, "icons"),
    (Page::Canvas, "canvas"),
    (Page::Charts, "charts"),
    (Page::Nodes, "nodes"),
    (Page::Gestures, "gestures"),
    (Page::Motion, "motion"),
    (Page::Video, "video"),
    (Page::Accessibility, "accessibility"),
    (Page::Windows, "windows"),
    (Page::Theme, "theme"),
    (Page::Languages, "languages"),
    #[cfg(feature = "bench")]
    (Page::Bench, "bench"),
];

const ICON_MENU: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h16"/><path d="M4 12h16"/><path d="M4 18h16"/></svg>"#;

/// Below this window width (logical px) the sidebar moves into a drawer.
pub(crate) const NARROW: f64 = 700.0;

/// The bar on narrow windows: the menu button and the current page's name.
pub(crate) fn top_bar(current: Signal<Page>, menu_open: Signal<bool>) -> impl View {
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
        Page::Inventory => nav_svg!(r#"<path d="M3 9h18v12H3zM2 3h20v6H2zM9 13h6"/>"#),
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
        Page::IconSet => {
            nav_svg!(r#"<path d="M12 2l3 7h7l-5.5 4.5L18 21l-6-4-6 4 1.5-7.5L2 9h7z"/>"#)
        }
        Page::Canvas => nav_svg!(
            r#"<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>"#
        ),
        Page::Charts => nav_svg!(r#"<path d="M3 3v18h18"/><path d="M8 17v-6M13 17V8M18 17v-9"/>"#),
        Page::Nodes => nav_svg!(
            r#"<rect x="3" y="4" width="7" height="6" rx="1.5"/><rect x="14" y="14" width="7" height="6" rx="1.5"/><path d="M10 7h2a2 2 0 0 1 2 2v6"/>"#
        ),
        Page::Gestures => nav_svg!(
            r#"<path d="M5 9l-3 3 3 3M9 5l3-3 3 3M15 19l-3 3-3-3M19 9l3 3-3 3M2 12h20M12 2v20"/>"#
        ),
        Page::Motion => nav_svg!(r#"<path d="M3 12h4l3-8 4 16 3-8h4"/>"#),
        Page::Video => nav_svg!(
            r#"<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M10 9l5 3-5 3z"/>"#
        ),
        Page::Accessibility => nav_svg!(
            r#"<circle cx="12" cy="4" r="2"/><path d="M4 8l8 2 8-2M12 10v5M9 22l3-7 3 7"/>"#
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
        #[cfg(feature = "bench")]
        Page::Bench => nav_svg!(r#"<path d="M3 3v18h18"/><path d="M7 15l4-4 3 3 6-7"/>"#),
    }
}

/// The group a page belongs to in the sidebar (`nav.section.<key>`); the pages of a group are
/// next to each other in [`PAGES`].
fn section_of(page: Page) -> &'static str {
    match page {
        Page::Counter | Page::Inputs | Page::Forms | Page::Layout => "basics",
        Page::Todos
        | Page::Lists
        | Page::Inventory
        | Page::TableTree
        | Page::Async
        | Page::Reactivity => "data",
        Page::Overlays
        | Page::Menus
        | Page::More
        | Page::Visuals
        | Page::IconSet
        | Page::Canvas
        | Page::Charts
        | Page::Nodes
        | Page::Gestures
        | Page::Motion
        | Page::Video
        | Page::Accessibility
        | Page::Windows => "interface",
        Page::Theme | Page::Languages => "app",
        #[cfg(feature = "bench")]
        Page::Bench => "debug",
    }
}

/// Whether the sidebar shows only icons. Kept at the app root: the sidebar is rebuilt with the
/// drawer.
pub(crate) fn sidebar_collapsed() -> Signal<bool> {
    if let Some(c) = use_context::<SidebarCollapsed>() {
        return c.0;
    }
    let collapsed = persisted("sidebar_collapsed", false);
    provide_context(SidebarCollapsed(collapsed));
    collapsed
}

#[derive(Clone, Copy)]
pub(crate) struct SidebarCollapsed(Signal<bool>);

/// Width of the sidebar column (logical px).
pub(crate) fn sidebar_width(collapsed: bool) -> f64 {
    if collapsed { 64.0 } else { 224.0 }
}

/// `in_drawer`: fill the drawer instead of being a fixed-width column; it is never collapsed.
pub(crate) fn sidebar(current: Signal<Page>, in_drawer: bool) -> impl View {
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
        button(icon(move || {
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
                style { gap: 4.0 },
                row(align: Align::Center) { text(t("nav.language")), spacer(), language_picker().accessible_name(t("nav.language")) },
                row(align: Align::Center) { text(t("nav.dark")), spacer(), switch_theme().accessible_name(t("nav.dark")) },
                row(align: Align::Center) { text(t("nav.cybercore")), spacer(), switch_cybercore().accessible_name(t("nav.cybercore")) },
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
                show(move || !rail.get(), title),
                spacer(),
                toggle,
            },
            // The pages scroll when the screen is too short for all of them; the settings below
            // stay in view.
            scroll(flex: 1.0) {
                nav.style(move |s| s
                    .fill_width()
                    // Content height: it scrolls when taller than the space left.
                    .auto_height()
                    .padding_each(8.0, if rail.get() { 0.0 } else { 10.0 }, 8.0, 0.0)
                    .background(Color::TRANSPARENT)),
            },
            show(move || !rail.get(), settings),
        }
    }
}

/// Returns a closure telling whether `page` is the visible page, so pages can pause
/// timers and animations while hidden.
pub(crate) fn page_visible(page: Page) -> impl Fn() -> bool + Clone + 'static {
    let current = use_context::<Signal<Page>>();
    move || current.is_none_or(|c| c.get() == page)
}

/// The page named in the URL (`#visuals`), so pages can be linked to on the web.
pub(crate) fn url_page() -> Option<Page> {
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
