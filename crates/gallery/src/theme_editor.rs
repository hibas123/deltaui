//! The theme editor: pick a token, change its color, see the whole gallery follow, and copy
//! the result as Rust code.

use nativegui::prelude::*;
use nativegui::reactive::untrack;
use nativegui::{AnyView, ButtonView};

type Getter = fn(&Theme) -> Color;
type Setter = fn(&mut Theme, Color);

macro_rules! tokens {
    ($($field:ident),* $(,)?) => {
        &[$((stringify!($field), (|t: &Theme| t.$field) as Getter, (|t: &mut Theme, c| t.$field = c) as Setter)),*]
    };
}

/// Every color of the theme.
const TOKENS: &[(&str, Getter, Setter)] = tokens![
    background,
    surface,
    control,
    control_hover,
    control_active,
    control_disabled,
    border,
    border_hover,
    border_input,
    input_background,
    text,
    text_muted,
    text_disabled,
    placeholder,
    accent,
    accent_hover,
    accent_active,
    on_accent,
    focus,
    danger,
    success,
    warning,
];

fn color_hex(color: Color) -> String {
    let c = color.to_rgba8();
    if c.a == 255 {
        format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
    } else {
        format!("#{:02X}{:02X}{:02X}{:02X}", c.r, c.g, c.b, c.a)
    }
}

fn card(content: impl View) -> impl View {
    container(content).style(|s| {
        s.padding(16.0)
            .radius(10.0)
            .background(theme().surface)
            .border(1.0, theme().border)
    })
}

fn accent_button(label: &'static str) -> ButtonView {
    button(label)
}

fn token_row(index: usize, selected: Signal<usize>) -> impl View {
    let (name, get, _) = TOKENS[index];
    row((
        container(empty()).style(move |s| {
            s.size(22.0, 22.0)
                .radius(5.0)
                .background(get(&theme()))
                .border(1.0, theme().border_hover)
        }),
        text(name).flex(1.0),
        text(move || color_hex(get(&theme()))).style(|s| s.color(theme().text_muted)),
    ))
    .style(move |s| {
        s.padding_xy(8.0, 5.0)
            .gap(10.0)
            .radius(6.0)
            .fill_width()
            .hovered(|s| s.background(theme().control_hover))
            .when(selected.get() == index, |s| {
                s.background(theme().control_active)
            })
    })
    .on_tap(move |_| selected.set(index))
}

fn preview() -> impl View {
    let (checked, on, value, text_value) = (
        signal(true),
        signal(true),
        signal(60.0),
        signal(String::from("Some text")),
    );
    card(
        column((
            text("Preview").bold(),
            row((
                button("Button"),
                accent_button("Accent").style(|s| {
                    let t = theme();
                    s.background(t.accent)
                        .border_color(t.accent)
                        .color(t.on_accent)
                        .hovered(|s| s.background(theme().accent_hover))
                        .pressed(|s| s.background(theme().accent_active))
                }),
                button("Disabled").disabled(|| true),
            ))
            .style(|s| s.gap(8.0)),
            text_input(text_value).placeholder("Text input"),
            row((checkbox(checked, "Checkbox"), switch(on))).style(|s| s.gap(16.0)),
            slider(value, 0.0..=100.0),
            progress(|| Some(0.6)),
            banner(BannerKind::Info, "Information"),
            banner(BannerKind::Success, "Success"),
            banner(BannerKind::Warning, "Warning"),
            banner(BannerKind::Error, "Error"),
            row((chip("Chip"), badge("3"), avatar("Ada Lovelace").size(28.0)))
                .style(|s| s.gap(10.0)),
        ))
        .style(|s| s.gap(10.0).width(320.0)),
    )
}

pub fn theme_editor() -> impl View {
    let selected = signal(0usize);
    let color = signal(untrack(|| TOKENS[0].1(&theme())));
    let radius = signal(untrack(|| theme().radius));
    let is_dark = signal(untrack(|| theme().is_dark));

    // The editor follows the theme (e.g. when the sidebar switches to dark or light)...
    effect(move || {
        let t = theme();
        color.set_if_changed(TOKENS[selected.get()].1(&t));
        radius.set_if_changed(t.radius);
        is_dark.set_if_changed(t.is_dark);
    });
    // ...and the theme follows the editor.
    effect(move || {
        let c = color.get();
        untrack(|| {
            let (_, get, set) = TOKENS[selected.get_untracked()];
            if get(&theme()) != c {
                update_theme(|t| set(t, c));
            }
        });
    });
    effect(move || {
        let r = radius.get();
        untrack(|| {
            if theme().radius != r {
                update_theme(|t| t.radius = r);
            }
        });
    });
    effect(move || {
        let d = is_dark.get();
        untrack(|| {
            if theme().is_dark != d {
                update_theme(|t| t.is_dark = d);
            }
        });
    });

    let rows: Vec<AnyView> = (0..TOKENS.len())
        .map(|i| token_row(i, selected).into_any())
        .collect();

    column((
        text("Theme editor").font_size(26.0).bold(),
        text("Pick a color, change it, and the whole gallery follows. Copy the result as Rust.")
            .style(|s| s.color(theme().text_muted)),
        row((
            card(
                column((
                    text("Colors").bold(),
                    scroll(
                        column(rows)
                            .style(|s| s.gap(2.0).fill_width().padding_each(0.0, 14.0, 0.0, 0.0)),
                    )
                    .style(|s| s.size(300.0, 440.0)),
                ))
                .style(|s| s.gap(10.0)),
            ),
            column((
                card(
                    column((
                        text(move || TOKENS[selected.get()].0).bold(),
                        color_picker(color).alpha(),
                    ))
                    .style(|s| s.gap(10.0)),
                ),
                card(
                    column((
                        row((
                            text("Corner radius"),
                            spacer(),
                            text(move || format!("{:.0}", radius.get())),
                        ))
                        .style(|s| s.width(240.0)),
                        slider(radius, 0.0..=16.0)
                            .step(1.0)
                            .style(|s| s.width(240.0)),
                        row((text("Dark theme"), spacer(), switch(is_dark)))
                            .style(|s| s.width(240.0)),
                        row((
                            button("Start from dark").on_click(|| set_theme(Theme::dark())),
                            button("Start from light").on_click(|| set_theme(Theme::light())),
                        ))
                        .style(|s| s.gap(8.0)),
                    ))
                    .style(|s| s.gap(12.0)),
                ),
            ))
            .style(|s| s.gap(16.0)),
        ))
        .align(Align::Start)
        .style(|s| s.gap(16.0)),
        row((
            preview(),
            column((card(
                column((
                    row((
                        text("Rust code").bold(),
                        spacer(),
                        button("Copy theme").on_click(|| {
                            clipboard::write_text(theme().to_rust());
                            toast(Toast::success("Theme copied to the clipboard"));
                        }),
                    ))
                    .style(|s| s.width(320.0)),
                    scroll(selectable_text(move || theme().to_rust()))
                        .style(|s| s.size(320.0, 260.0)),
                ))
                .style(|s| s.gap(10.0)),
            ),))
            .style(|s| s.gap(16.0)),
        ))
        .align(Align::Start)
        .style(|s| s.gap(16.0)),
    ))
    .align(Align::Start)
    .style(|s| s.gap(14.0).fill_width())
}
