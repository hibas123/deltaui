//! The theme editor: pick a token, change its color, see the whole gallery follow, and copy
//! the result as Rust code.

use nativegui::prelude::*;
use nativegui::reactive::{StoredValue, debounced, untrack};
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
            .radius(theme().radius_large())
            .background(theme().surface)
            .border(1.0, theme().border)
    })
}

fn accent_button(label: &'static str) -> ButtonView {
    button(label)
}

fn token_row(index: usize, selected: Signal<usize>, draft: Signal<Theme>) -> impl View {
    let (name, get, _) = TOKENS[index];
    row((
        container(empty()).style(move |s| {
            s.size(22.0, 22.0)
                .radius(theme().radius_small())
                .background(draft.with(get))
                .border(1.0, theme().border_hover)
        }),
        text(name).flex(1.0),
        text(move || color_hex(draft.with(get))).style(|s| s.color(theme().text_muted)),
    ))
    .style(move |s| {
        s.padding_xy(8.0, 5.0)
            .gap(10.0)
            .radius(theme().radius)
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
    // What is being edited. The theme follows it after a short pause: re-styling the whole app
    // on every mouse move while dragging in the picker would lag.
    let draft = signal(untrack(theme));
    let applied = StoredValue::new(untrack(theme));
    let color = signal(untrack(|| TOKENS[0].1(&theme())));
    let radius = signal(untrack(|| theme().radius));
    let is_dark = signal(untrack(|| theme().is_dark));

    // The theme changed from elsewhere (the sidebar's dark switch, the presets): start over.
    effect(move || {
        let t = theme();
        untrack(|| {
            if t != applied.get_value() {
                applied.update_value(|a| *a = t.clone());
                draft.set(t);
            }
        });
    });
    // The draft is applied once it stopped changing.
    let settled = debounced(Duration::from_millis(80), move || draft.get());
    effect(move || {
        let d = settled.get();
        untrack(|| {
            if d != applied.get_value() {
                applied.update_value(|a| *a = d.clone());
                set_theme(d);
            }
        });
    });
    // The controls follow the draft...
    effect(move || {
        let d = draft.get();
        color.set_if_changed(TOKENS[selected.get()].1(&d));
        radius.set_if_changed(d.radius);
        is_dark.set_if_changed(d.is_dark);
    });
    // ...and the draft follows the controls.
    effect(move || {
        let c = color.get();
        untrack(|| {
            let (_, get, set) = TOKENS[selected.get_untracked()];
            if draft.with(get) != c {
                draft.update(|d| set(d, c));
            }
        });
    });
    effect(move || {
        let (r, dark) = (radius.get(), is_dark.get());
        untrack(|| {
            if draft.with(|d| (d.radius, d.is_dark)) != (r, dark) {
                draft.update(|d| {
                    d.radius = r;
                    d.is_dark = dark;
                });
            }
        });
    });

    let rows: Vec<AnyView> = (0..TOKENS.len())
        .map(|i| token_row(i, selected, draft).into_any())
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
                        button("Copy theme").on_click(move || {
                            clipboard::write_text(draft.get_untracked().to_rust());
                            toast(Toast::success("Theme copied to the clipboard"));
                        }),
                    ))
                    .style(|s| s.width(320.0)),
                    scroll(selectable_text(move || draft.with(Theme::to_rust)))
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
