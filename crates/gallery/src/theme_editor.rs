//! The theme editor: pick a token, change its color, see the whole gallery follow, and copy
//! the result as Rust code, as a theme file (JSON) or as base64 for an environment variable.

use crate::cap;
use deltaui::AnyView;
use deltaui::prelude::*;
use deltaui::reactive::{StoredValue, debounced, untrack};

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

fn card(content: Children) -> impl View {
    ui! {
        container.style(card_style) {
            ..content,
        }
    }
}

fn token_row(index: usize, selected: Signal<usize>, draft: Signal<Theme>) -> impl View {
    let (name, get, _) = TOKENS[index];
    ui! {
        row(on_tap: move |_| selected.set(index)) {
            style {
                padding_xy: (8.0, 5.0),
                gap: 10.0,
                rounded,

                hovered { background: theme().control_hover },
                when(selected.get() == index) { background: theme().control_active },
            },
            container {
                style {
                    size: (22.0, 22.0),
                    rounded_small,
                    background: draft.with(get),
                    border: (1.0, theme().border_hover),
                },
                empty(),
            },
            text(name).flex(1.0),
            text("{color_hex(draft.with(get))}", style: { color: theme().text_muted }),
        }
    }
}

fn preview() -> impl View {
    let (checked, on, value, text_value) = (
        signal(true),
        signal(true),
        signal(60.0),
        signal(String::from("Some text")),
    );
    ui! {
        card {
            column {
                style { gap: 10.0, width: cap(320.0) },
                text("Preview").bold(),
                wrap(gap: 8.0) {
                    button("Button"),
                    button("Accent", style: {
                        background: theme().accent,
                        border_color: theme().accent,
                        color: theme().on_accent,
                        hovered { background: theme().accent_hover },
                        pressed { background: theme().accent_active },
                    }),
                    button("Disabled", disabled: || true),
                },
                text_input(text_value, placeholder: "Text input"),
                row { style { gap: 16.0 }, checkbox(checked, "Checkbox"), switch(on) },
                slider(value, 0.0..=100.0),
                progress(|| Some(0.6)),
                banner(BannerKind::Info, "Information"),
                banner(BannerKind::Success, "Success"),
                banner(BannerKind::Warning, "Warning"),
                banner(BannerKind::Error, "Error"),
                row {
                    style { gap: 10.0 },
                    chip("Chip"),
                    badge("3"),
                    avatar("Ada Lovelace").size(28.0),
                },
            }
        }
    }
}

pub fn theme_editor() -> impl View {
    let selected = signal(0usize);
    // What is being edited. The theme follows it after a short pause: re-styling the whole app
    // on every mouse move while dragging in the picker would lag.
    let draft = signal(untrack(theme));
    let applied = StoredValue::new(untrack(theme));
    let color = signal(untrack(|| TOKENS[0].1(&theme())));
    let radius = signal(untrack(|| theme().radius));
    let font_size = signal(untrack(|| theme().font_size as f64));
    let spacing = signal(untrack(|| theme().spacing));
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
        font_size.set_if_changed(d.font_size as f64);
        spacing.set_if_changed(d.spacing);
        is_dark.set_if_changed(d.is_dark);
    });
    // ...and the draft follows the controls. A color is taken over once it stops changing, so
    // dragging in the picker only redraws the picker; the swatches, the preview and the rest
    // of the page wait for the pause.
    let picked = debounced(Duration::from_millis(60), move || {
        (selected.get(), color.get())
    });
    effect(move || {
        let (index, c) = picked.get();
        untrack(|| {
            let (_, get, set) = TOKENS[index];
            if draft.with(get) != c {
                draft.update(|d| set(d, c));
            }
        });
    });
    effect(move || {
        let (r, size, space, dark) = (
            radius.get(),
            font_size.get() as f32,
            spacing.get(),
            is_dark.get(),
        );
        untrack(|| {
            if draft.with(|d| (d.radius, d.font_size, d.spacing, d.is_dark))
                != (r, size, space, dark)
            {
                draft.update(|d| {
                    d.radius = r;
                    d.font_size = size;
                    d.spacing = space;
                    d.is_dark = dark;
                });
            }
        });
    });

    let rows: Vec<AnyView> = (0..TOKENS.len())
        .map(|i| token_row(i, selected, draft).into_any())
        .collect();

    let copy_theme = move || {
        clipboard::write_text(draft.get_untracked().to_rust());
        toast(Toast::success("Theme copied to the clipboard"));
    };
    // Theme files: JSON or base64 JSON, to a file, the clipboard, or back from there.
    let load = move |text: String, source: &str| match Theme::from_encoded(&text) {
        Ok(t) => {
            draft.set(t);
            toast(Toast::success(format!("Theme loaded from {source}")));
        }
        Err(e) => toast(Toast::error(format!("Not a theme file: {e}"))),
    };
    let copy_json = move || {
        clipboard::write_text(draft.get_untracked().to_json());
        toast(Toast::success("Theme JSON copied to the clipboard"));
    };
    let copy_base64 = move || {
        clipboard::write_text(draft.get_untracked().to_base64());
        toast(Toast::success(
            "Theme as base64 copied (for an environment variable)",
        ));
    };
    let save_file = move || {
        let json = draft.get_untracked().to_json();
        spawn_local(async move {
            let saved = FileDialog::new()
                .title("Save theme")
                .filter("Theme", &["json"])
                .file_name("theme.json")
                .save(json)
                .await;
            if saved {
                toast(Toast::success("Theme saved"));
            }
        });
    };
    let open_file = move || {
        spawn_local(async move {
            let file = FileDialog::new()
                .title("Open theme")
                .filter("Theme", &["json", "txt"])
                .open_file()
                .await;
            if let Some(file) = file {
                match file.read_text().await {
                    Ok(text) => load(text, file.name()),
                    Err(e) => toast(Toast::error(format!("Could not read the file: {e}"))),
                }
            }
        });
    };
    let paste = move || {
        spawn_local(async move {
            match clipboard::read_text().await {
                Some(text) => load(text, "the clipboard"),
                None => toast(Toast::warning("The clipboard has no text")),
            }
        });
    };
    ui! {
        column(align: Align::Start) {
            style { gap: 14.0, fill_width },
            text("Theme editor").font_size(26.0).bold(),
            text("Pick a color, change it, and the whole gallery follows. Copy the result as Rust, or save it as a theme file.",
                style: { color: theme().text_muted },
            ).wrap(),
            wrap(gap: 16.0) {
                card {
                    column {
                        style { gap: 10.0 },
                        text("Colors").bold(),
                        scroll(style: { size: (cap(300.0), 440.0) }) {
                            column {
                                style { gap: 2.0, fill_width, padding_each: (0.0, 14.0, 0.0, 0.0) },
                                ..rows,
                            }
                        },
                    }
                },
                column {
                    style { gap: 16.0 },
                    card {
                        column {
                            style { gap: 10.0 },
                            text(move || TOKENS[selected.get()].0).bold(),
                            color_picker(color).alpha(),
                        }
                    },
                    card {
                        column {
                            style { gap: 12.0 },
                            row {
                                style { width: cap(240.0) },
                                text("Corner radius"),
                                spacer(),
                                text("{radius:.0}"),
                            },
                            slider(radius, 0.0..=16.0, step: 1.0, style: { width: cap(240.0) }),
                            row {
                                style { width: cap(240.0) },
                                text("Font size"),
                                spacer(),
                                text("{font_size:.0}"),
                            },
                            slider(font_size, 10.0..=24.0, step: 1.0, style: { width: cap(240.0) }),
                            row {
                                style { width: cap(240.0) },
                                text("Spacing"),
                                spacer(),
                                text("{spacing:.0}"),
                            },
                            slider(spacing, 2.0..=8.0, step: 1.0, style: { width: cap(240.0) }),
                            row {
                                style { width: cap(240.0) },
                                text("Dark theme"),
                                spacer(),
                                switch(is_dark),
                            },
                            wrap(gap: 8.0) {
                                button("Start from dark", on_click: || set_theme(Theme::dark())),
                                button("Start from light", on_click: || set_theme(Theme::light())),
                                button("Start from cybercore", on_click: || set_theme(Theme::cybercore())),
                                button("High contrast", on_click: || set_theme(Theme::high_contrast_dark())),
                            },
                        }
                    },
                },
            },
            wrap(gap: 16.0) {
                preview(),
                column {
                    style { gap: 16.0 },
                    card {
                        column {
                            style { gap: 10.0, width: cap(320.0) },
                            text("Theme file").bold(),
                            text("JSON for `Theme::from_json`, or base64 of it for an environment variable (`Theme::from_env`).",
                                style: { color: theme().text_muted },
                            ).wrap(),
                            wrap(gap: 8.0) {
                                button("Save file…", on_click: save_file),
                                button("Open file…", on_click: open_file),
                                button("Copy JSON", on_click: copy_json),
                                button("Copy base64", on_click: copy_base64),
                                button("Paste", on_click: paste),
                            },
                        }
                    },
                    card {
                        column {
                            style { gap: 10.0 },
                            row {
                                style { width: cap(320.0) },
                                text("Rust code").bold(),
                                spacer(),
                                button("Copy theme", on_click: copy_theme),
                            },
                            scroll(style: { size: (cap(320.0), 260.0) }) {
                                selectable_text(move || settled.with(Theme::to_rust)),
                            },
                        }
                    },
                },
            },
            scoped_previews(),
        }
    }
}

/// The same widgets in other themes, side by side with the app's: `themed` gives a part of the
/// app a theme of its own.
fn scoped_previews() -> impl View {
    let sample = |name: &'static str| {
        column((
            text(name).bold(),
            button("Button"),
            row((switch(signal(true)), checkbox(signal(true), "Check"))).style(|s| s.gap(10.0)),
            slider(signal(0.6), 0.0..=1.0).style(|s| s.width(cap(160.0))),
            text("Muted text").style(|s| s.color(theme().text_muted)),
        ))
        .style(|s| {
            // Inside the scope: its own background, rounded (the scope itself is transparent).
            let t = theme();
            s.gap(8.0)
                .padding(12.0)
                .background(t.background)
                .border(t.border_width(), t.border)
                .radius(8.0)
        })
    };
    column((
        text("Scoped themes").bold(),
        text(
            "themed(|t| …, view) gives a part of the app its own theme; menus and dialogs opened \
             inside take it too.",
        )
        .wrap()
        .style(|s| s.color(theme().text_muted)),
        wrap((
            themed(|_| Theme::light(), sample("Light")).transparent(),
            themed(|_| Theme::dark(), sample("Dark")).transparent(),
            themed(
                |_| Theme::high_contrast_light(),
                sample("High contrast light"),
            )
            .transparent(),
            themed(
                |_| Theme::high_contrast_dark(),
                sample("High contrast dark"),
            )
            .transparent(),
            themed(
                |t| t.clone().with_accent(rgb(220, 38, 38)),
                sample("Red accent"),
            )
            .transparent(),
        ))
        .gap(12.0),
    ))
    .style(|s| s.gap(8.0).fill_width())
}
