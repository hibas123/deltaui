//! The nativegui gallery: one app that shows every feature, on desktop and on the web.
//!
//! - Desktop: `cargo run -p gallery`
//! - Web:     `cd crates/gallery && trunk serve`

pub mod pages;
mod theme_editor;

use nativegui::prelude::*;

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
}

const PAGES: [(Page, &str); 16] = [
    (Page::Counter, "Counter"),
    (Page::Inputs, "Inputs"),
    (Page::Forms, "Forms"),
    (Page::Layout, "Layout"),
    (Page::Todos, "To-dos"),
    (Page::Lists, "Big lists"),
    (Page::Async, "Async"),
    (Page::Overlays, "Overlays"),
    (Page::Menus, "Menus & tabs"),
    (Page::TableTree, "Table & tree"),
    (Page::More, "More widgets"),
    (Page::Visuals, "Visuals & media"),
    (Page::Canvas, "Canvas"),
    (Page::Gestures, "Gestures & drop"),
    (Page::Windows, "Windows"),
    (Page::Theme, "Theme editor"),
];

fn nav_item(current: Signal<Page>, page: Page, label: &'static str) -> impl View {
    button(row((text(label), spacer())))
        .on_click(move || current.set(page))
        .style(move |s| {
            let selected = current.get() == page;
            s.fill_width()
                .padding_xy(12.0, 8.0)
                .radius(theme().radius)
                .border(0.0, Color::TRANSPARENT)
                .background(Color::TRANSPARENT)
                .color(theme().text_muted)
                .hovered(|s| s.background(theme().control_hover))
                .pressed(|s| s.background(theme().control_active))
                .when(selected, |s| {
                    s.background(theme().accent)
                        .color(theme().on_accent)
                        .hovered(|s| s.background(theme().accent_hover))
                })
        })
}

fn sidebar(current: Signal<Page>) -> impl View {
    let items: Vec<_> = PAGES
        .iter()
        .map(|&(page, label)| nav_item(current, page, label))
        .collect();
    column((
        text("nativegui").font_size(20.0).bold(),
        text("gallery").style(|s| s.color(theme().text_muted)),
        column(items).style(|s| s.gap(2.0).padding_each(12.0, 0.0, 12.0, 0.0)),
        spacer(),
        row((text("Dark"), switch_theme())).align(Align::Center),
    ))
    .align(Align::Start)
    .style(|s| {
        s.width(190.0)
            .fill_height()
            .padding(16.0)
            .gap(4.0)
            .background(theme().surface)
    })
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

pub fn app() -> impl View {
    let current = signal(Page::Counter);
    provide_context(current);
    row((
        sidebar(current),
        scroll(
            switcher(
                move || {
                    PAGES
                        .iter()
                        .position(|(p, _)| *p == current.get())
                        .unwrap_or(0)
                },
                (
                    pages::counter(),
                    pages::inputs(),
                    pages::forms(),
                    pages::layout(),
                    pages::todos(),
                    pages::lists(),
                    pages::async_page(),
                    pages::overlays(),
                    pages::menus(),
                    pages::table_tree(),
                    pages::more_widgets(),
                    pages::visuals(),
                    pages::canvas(),
                    pages::gestures(),
                    pages::windows(),
                    theme_editor::theme_editor(),
                ),
            )
            .style(|s| s.padding(24.0)),
        )
        .flex(1.0),
    ))
    .style(|s| s.gap(0.0).fill_width().fill_height())
}
