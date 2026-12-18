//! The editor window: colors and sizes on the left, a live preview on the right.
//!
//! The window itself keeps one fixed look (the system's light or dark theme); only the preview
//! is drawn in the theme being edited (`themed`), so a wild color never makes the controls
//! unreadable. With a file, every change is saved to it after a short pause and changes made
//! to it from outside (the MCP server) show up here.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use deltaui::AnyView;
use deltaui::prelude::*;
use deltaui::reactive::{debounced, interval, untrack};
use deltaui::theme_serde::ColorSpec;
use serde_json::json;

use crate::audit;
use crate::doc::{BASES, ThemeDoc, ThemeFile, base_name};
use crate::preview::Scene;
use crate::tokens;

// --- MARK: State

#[derive(Default)]
struct History {
    undo: Vec<ThemeDoc>,
    redo: Vec<ThemeDoc>,
    /// What the last edit was and when, so a drag of a slider is one step to undo.
    last: Option<(String, Instant)>,
}

/// The theme being edited, with undo.
#[derive(Clone)]
struct Editor {
    doc: Signal<ThemeDoc>,
    theme: Memo<Theme>,
    history: Rc<RefCell<History>>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
}

impl Editor {
    fn new(doc: ThemeDoc) -> Self {
        let doc = signal(doc);
        Self {
            doc,
            theme: memo(move || doc.with(ThemeDoc::theme)),
            history: Rc::default(),
            can_undo: signal(false),
            can_redo: signal(false),
        }
    }

    fn sync(&self) {
        let h = self.history.borrow();
        self.can_undo.set_if_changed(!h.undo.is_empty());
        self.can_redo.set_if_changed(!h.redo.is_empty());
    }

    /// Changes the doc. Edits with the same `key` within a second are one step of undo.
    fn edit(&self, key: &str, f: impl FnOnce(&mut ThemeDoc)) {
        let before = self.doc.get_untracked();
        let mut next = before.clone();
        f(&mut next);
        if next == before {
            return;
        }
        {
            let mut h = self.history.borrow_mut();
            let now = Instant::now();
            let same = h
                .last
                .as_ref()
                .is_some_and(|(k, t)| k == key && now.duration_since(*t).as_secs_f32() < 1.0);
            if !same {
                h.undo.push(before);
                h.undo.truncate(200);
            }
            h.last = Some((key.to_string(), now));
            h.redo.clear();
        }
        self.doc.set(next);
        self.sync();
    }

    /// A whole new doc (opened, or changed by another program): one step of undo.
    fn replace(&self, next: ThemeDoc) {
        self.edit("replace", |d| *d = next);
        self.history.borrow_mut().last = None;
    }

    fn undo(&self) {
        let step = {
            let mut h = self.history.borrow_mut();
            h.last = None;
            h.undo.pop()
        };
        if let Some(prev) = step {
            let now = self.doc.get_untracked();
            self.history.borrow_mut().redo.push(now);
            self.doc.set(prev);
        }
        self.sync();
    }

    fn redo(&self) {
        let step = {
            let mut h = self.history.borrow_mut();
            h.last = None;
            h.redo.pop()
        };
        if let Some(next) = step {
            let now = self.doc.get_untracked();
            self.history.borrow_mut().undo.push(now);
            self.doc.set(next);
        }
        self.sync();
    }
}

// --- MARK: Controls

fn card_of(title: &'static str, content: impl View) -> impl View {
    card(column((text(title).bold(), content)).style(|s| s.gap(10.0))).style(|s| s.fill_width())
}

fn hex(c: Color) -> String {
    ColorSpec(c).to_hex()
}

fn token_row(editor: &Editor, selected: Signal<usize>, index: usize) -> impl View + use<> {
    let token = &tokens::COLORS[index];
    let edited = editor.theme;
    let doc = editor.doc;
    let name = token.name;
    let get = token.get;
    ui! {
        row(on_tap: move |_| selected.set(index)) {
            style {
                padding_xy: (8.0, 4.0),
                gap: 10.0,
                rounded,
                hovered { background: theme().control_hover },
                when(selected.get() == index) { background: theme().control_active },
            },
            container {
                style {
                    size: (22.0, 22.0),
                    rounded_small,
                    background: edited.with(get),
                    border: (1.0, theme().border_hover),
                },
                empty(),
            },
            // Plain: the theme sets this color itself; muted: it follows the base theme.
            text(name).flex(1.0).style(move |s| {
                if doc.with(|d| d.sets_color(name)) { s.color(theme().text) } else { s.color(theme().text_muted) }
            }),
            text(move || hex(edited.with(get)), style: { color: theme().text_muted }),
        }
    }
}

/// A slider for one number of the theme.
fn number_row(
    editor: &Editor,
    label: &'static str,
    range: std::ops::RangeInclusive<f64>,
    get: fn(&Theme) -> f64,
    set: fn(&mut ThemeDoc, f64),
) -> impl View + use<> {
    let edited = editor.theme;
    let value = signal(get(&edited.get_untracked()));
    effect(move || {
        let v = edited.with(get);
        value.set_if_changed(v);
    });
    let editor = editor.clone();
    effect(move || {
        let v = value.get();
        untrack(|| {
            if edited.with(get) != v {
                editor.edit(label, |d| set(d, v));
            }
        });
    });
    column((
        row((
            text(label),
            spacer(),
            text(move || format!("{:.0}", value.get())),
        )),
        slider(value, range).step(1.0),
    ))
    .style(|s| s.gap(4.0))
}

fn colors_card(editor: &Editor, selected: Signal<usize>) -> impl View + use<> {
    let rows: Vec<AnyView> = (0..tokens::COLORS.len())
        .map(|i| token_row(editor, selected, i).into_any())
        .collect();
    card_of("Colors", column(rows).style(|s| s.gap(1.0).fill_width()))
}

/// The picker for the selected color, and the way back to the base theme's value.
fn picker_card(editor: &Editor, selected: Signal<usize>) -> impl View + use<> {
    let edited = editor.theme;
    let color = signal(edited.with(tokens::COLORS[selected.get_untracked()].get));
    // The picker follows the doc...
    effect(move || {
        let token = &tokens::COLORS[selected.get()];
        let c = edited.with(token.get);
        if hex(color.get_untracked()) != hex(c) {
            color.set(c);
        }
    });
    // ...and the doc follows the picker, once it stops moving.
    let picked = debounced(Duration::from_millis(60), move || {
        (selected.get(), color.get())
    });
    let ed = editor.clone();
    effect(move || {
        let (index, c) = picked.get();
        untrack(|| {
            let token = &tokens::COLORS[index];
            if hex(edited.with(token.get)) != hex(c) {
                ed.edit(token.name, |d| d.set_color(token.name, c));
            }
        });
    });
    let ed = editor.clone();
    let doc = editor.doc;
    let title = move || tokens::COLORS[selected.get()].name;
    let doc_line = move || tokens::COLORS[selected.get()].doc;
    card_of(
        "Selected color",
        column((
            text(title).bold().font_size(16.0),
            text(doc_line).wrap().style(|s| s.color(theme().text_muted)),
            color_picker(color).alpha(),
            show(
                move || doc.with(|d| d.sets_color(tokens::COLORS[selected.get()].name)),
                {
                    let ed = ed.clone();
                    move || {
                        let ed = ed.clone();
                        button("Follow the base theme").on_click(move || {
                            let name = tokens::COLORS[selected.get_untracked()].name;
                            ed.edit(name, |d| {
                                let _ = d.patch(&json!({ "colors": { name: null } }));
                            });
                        })
                    }
                },
            ),
        ))
        .style(|s| s.gap(8.0)),
    )
}

fn shape_card(editor: &Editor) -> impl View + use<> {
    let base = signal(
        BASES
            .iter()
            .position(|b| *b == editor.doc.get_untracked().base())
            .unwrap_or(0),
    );
    {
        let doc = editor.doc;
        effect(move || {
            let b = doc.with(ThemeDoc::base);
            base.set_if_changed(BASES.iter().position(|x| *x == b).unwrap_or(0));
        });
        let ed = editor.clone();
        effect(move || {
            let i = base.get();
            untrack(|| {
                if ed.doc.with(ThemeDoc::base) != BASES[i] {
                    ed.edit("base", |d| d.set_base(BASES[i]));
                }
            });
        });
    }
    card_of(
        "Base and shape",
        column((
            row((text("Starts from"), spacer())),
            dropdown(base, DropdownOption::indexed(BASES.map(base_name))),
            number_row(
                editor,
                "Corner radius",
                0.0..=24.0,
                |t| t.radius,
                |d, v| d.set_number("radius", Some(v)),
            ),
            number_row(
                editor,
                "Font size",
                10.0..=26.0,
                |t| f64::from(t.font_size),
                |d, v| d.set_number("font_size", Some(v)),
            ),
            number_row(
                editor,
                "Spacing",
                2.0..=8.0,
                |t| t.spacing,
                |d, v| d.set_number("spacing", Some(v)),
            ),
            number_row(
                editor,
                "Control height",
                24.0..=60.0,
                |t| t.control_height,
                |d, v| d.set_number("control_height", Some(v)),
            ),
            number_row(
                editor,
                "Border width",
                0.0..=4.0,
                |t| t.border_width(),
                |d, v| {
                    let _ = d.patch(&json!({ "shape": { "border_width": v } }));
                },
            ),
        ))
        .style(|s| s.gap(10.0)),
    )
}

/// One line under the preview: how the theme's contrast is, and the way to the details.
fn audit_line(editor: &Editor, pane: Signal<usize>, details: usize) -> impl View + use<> {
    let edited = editor.theme;
    let failing = memo(move || {
        audit::audit(&edited.get())
            .iter()
            .filter(|p| !p.passes())
            .count()
    });
    row((
        text(move || match failing.get() {
            0 => "Contrast: every checked pair reads well".to_string(),
            n => format!("Contrast: {n} pair(s) read badly"),
        })
        .style(move |s| {
            s.color(if failing.get() == 0 {
                theme().success
            } else {
                theme().warning
            })
        }),
        button("Details").on_click(move || pane.set(details)),
    ))
    .style(|s| s.gap(10.0))
}

/// Every checked pair with its contrast, sampled in its colors.
fn contrast_view(editor: &Editor) -> impl View + use<> {
    let edited = editor.theme;
    scroll(dynamic(
        move || edited.get(),
        |t| {
            let rows: Vec<AnyView> = audit::audit(&t)
                .into_iter()
                .map(|p| {
                    let (fg, bg) = (p.fg, p.bg);
                    let mark = if p.exempt {
                        ("–", theme().text_muted)
                    } else if p.passes() {
                        ("ok", theme().success)
                    } else {
                        ("FAIL", theme().danger)
                    };
                    row((
                        text(mark.0)
                            .style(move |s| s.color(mark.1))
                            .style(|s| s.width(40.0)),
                        text(format!("{:.2}:1", p.ratio)).style(|s| s.width(70.0)),
                        text(format!("needs {:.1}", p.required))
                            .style(|s| s.width(90.0).color(theme().text_muted)),
                        container(text("Aa").bold()).style(move |s| {
                            s.background(bg)
                                .color(fg)
                                .border(1.0, theme().border)
                                .radius(4.0)
                                .padding_xy(10.0, 2.0)
                        }),
                        text(p.name),
                    ))
                    .style(|s| s.gap(10.0).padding_xy(0.0, 3.0))
                    .into_any()
                })
                .collect();
            column(rows)
        },
    ))
    .style(|s| s.fill_width().padding(12.0))
    .flex(1.0)
}

// --- MARK: Window

/// The editor for the theme in `path` (a file that need not exist yet), or for a theme kept in
/// memory.
pub fn app(path: Option<PathBuf>) -> impl View {
    deltaui::follow_system_theme();
    let mut file = path.map(ThemeFile::new);
    let mut initial = ThemeDoc::default();
    let mut notice = None;
    if let Some(f) = file.as_mut() {
        match f.load() {
            Ok(Some(doc)) => initial = doc,
            Ok(None) => {}
            Err(e) => notice = Some(e),
        }
    }
    let file_label = file.as_ref().map_or_else(
        || "not saved to a file".to_string(),
        |f| f.path().display().to_string(),
    );
    let linked = file.is_some();
    let file = Rc::new(RefCell::new(file));
    let editor = Editor::new(initial);
    if let Some(e) = notice {
        toast(Toast::error(e));
    }

    // Saved to the file after a pause; the file's changes by somebody else are taken over.
    let settled = debounced(Duration::from_millis(250), move || editor.doc.get());
    {
        let file = file.clone();
        effect(move || {
            let doc = settled.get();
            if let Some(Err(e)) = file.borrow_mut().as_mut().map(|f| f.save(&doc)) {
                toast(Toast::error(e));
            }
        });
    }
    {
        let (file, editor) = (file.clone(), editor.clone());
        interval(Duration::from_millis(400), move || {
            let changed = file.borrow_mut().as_mut().and_then(ThemeFile::changed);
            if let Some(doc) = changed {
                editor.replace(doc);
            }
        });
    }

    let selected = signal(0usize);
    let pane = signal(0usize);
    let json_pane = Scene::ALL.len();
    let contrast_pane = json_pane + 1;
    let tab_options: Vec<(usize, &'static str)> = Scene::ALL
        .iter()
        .enumerate()
        .map(|(i, s)| (i, s.label()))
        .chain([(json_pane, "JSON"), (contrast_pane, "Contrast")])
        .collect();

    // The preview is drawn in the theme being edited; scenes are built when chosen.
    let edited = editor.theme;
    let preview = move || {
        themed(
            move |_| edited.get(),
            scroll(dynamic(
                move || pane.get(),
                move |i| match Scene::ALL.get(i) {
                    Some(scene) => scene.view_in(true),
                    None => empty().into_any(),
                },
            ))
            .style(|s| s.fill_width().fill_height()),
        )
        .flex(1.0)
    };
    // A frame, so the preview is told apart from the window around it.
    let framed_preview = move || {
        container(preview())
            .style(|s| s.border(1.0, theme().border_hover).radius(8.0))
            .clip()
            .flex(1.0)
    };
    let doc = editor.doc;
    let json_view = move || {
        scroll(selectable_text(move || doc.with(ThemeDoc::json)))
            .style(|s| s.fill_width().padding(12.0))
            .flex(1.0)
    };
    let right = column((
        row((
            segmented(pane, tab_options),
            spacer(),
            text("The preview is drawn in the theme being edited")
                .style(|s| s.color(theme().text_muted)),
        ))
        .style(|s| s.gap(10.0)),
        show(move || pane.get() < json_pane, framed_preview),
        show(move || pane.get() == json_pane, json_view),
        show(move || pane.get() == contrast_pane, {
            let editor = editor.clone();
            move || contrast_view(&editor)
        }),
        audit_line(&editor, pane, contrast_pane),
    ))
    .style(|s| s.gap(10.0))
    .flex(1.0);

    let left = scroll(
        column((
            shape_card(&editor),
            colors_card(&editor, selected),
            picker_card(&editor, selected),
        ))
        .style(|s| s.gap(14.0).padding_each(0.0, 14.0, 0.0, 0.0)),
    )
    .style(|s| s.width(360.0));

    column((
        toolbar(&editor, file_label, linked),
        row((left, right))
            .style(|s| s.gap(16.0).padding(16.0))
            .flex(1.0),
    ))
    .style(|s| s.fill_width().fill_height())
}

// --- MARK: Toolbar

fn toolbar(editor: &Editor, file_label: String, linked: bool) -> impl View + use<> {
    let (can_undo, can_redo) = (editor.can_undo, editor.can_redo);
    let (ed_undo, ed_redo) = (editor.clone(), editor.clone());
    let doc = editor.doc;
    let copy = |what: &'static str, f: fn(&Theme, &ThemeDoc) -> String| {
        move || {
            let d = doc.get_untracked();
            clipboard::write_text(f(&d.theme(), &d));
            toast(Toast::success(format!("{what} copied to the clipboard")));
        }
    };
    let (copy_json, copy_rust, copy_base64) = (
        copy("Theme file", |_, d| d.json()),
        copy("Rust code", |t, _| t.to_rust()),
        copy("Base64 theme", |t, _| t.to_base64()),
    );
    let ed_load = editor.clone();
    let load = move |text: String, source: String| match ThemeDoc::parse(&text) {
        Ok(d) => {
            ed_load.replace(d);
            toast(Toast::success(format!("Theme loaded from {source}")));
        }
        Err(e) => toast(Toast::error(format!("Not a theme file: {e}"))),
    };
    let open_file = {
        let load = load.clone();
        move || {
            let load = load.clone();
            spawn_local(async move {
                let file = FileDialog::new()
                    .title("Open theme")
                    .filter("Theme", &["json", "txt"])
                    .open_file()
                    .await;
                if let Some(file) = file {
                    match file.read_text().await {
                        Ok(text) => load(text, file.name().to_string()),
                        Err(e) => toast(Toast::error(format!("Could not read the file: {e}"))),
                    }
                }
            });
        }
    };
    let paste = move || {
        let load = load.clone();
        spawn_local(async move {
            match clipboard::read_text().await {
                Some(text) => load(text, "the clipboard".to_string()),
                None => toast(Toast::warning("The clipboard has no text")),
            }
        });
    };
    let save_copy = move || {
        let json = doc.get_untracked().json();
        spawn_local(async move {
            let saved = FileDialog::new()
                .title("Save a copy of the theme")
                .filter("Theme", &["json"])
                .file_name("theme.json")
                .save(json)
                .await;
            if saved {
                toast(Toast::success("Theme saved"));
            }
        });
    };
    let hint = if linked {
        format!("Saved automatically to {file_label}")
    } else {
        "Not saved to a file: start with `theme-studio my-theme.json` to keep one".to_string()
    };
    row((
        text("Theme Studio").bold().font_size(18.0),
        text(hint).style(|s| s.color(theme().text_muted)),
        spacer(),
        button("Undo")
            .on_click(move || ed_undo.undo())
            .disabled(move || !can_undo.get()),
        button("Redo")
            .on_click(move || ed_redo.redo())
            .disabled(move || !can_redo.get()),
        button("Open…").on_click(open_file),
        button("Paste").on_click(paste),
        button("Save a copy…").on_click(save_copy),
        menu_button("Copy", move || {
            menu()
                .item("Theme file (JSON)", copy_json)
                .item("Rust code", copy_rust)
                .item("Base64 (environment variable)", copy_base64)
        }),
    ))
    .style(|s| {
        s.gap(8.0)
            .padding_xy(16.0, 10.0)
            .background(theme().surface)
            .border_each(0.0, 0.0, 1.0, 0.0, theme().border)
    })
}
