//! The built-in file picker: a modal that browses the file system, shown when the system's
//! file dialog can't be (see [`FileDialog`](crate::FileDialog)).
//!
//! It has a list of places, a path field, a sortable table (several rows can be selected for
//! "open files"), file type filters, a switch for hidden files and a name field.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use deltaui_reactive::{effect, memo, resource, signal, spawn_local, try_unblock, untrack};

use crate::dialog::FileDialog;
use crate::i18n::ui;
use crate::prelude::*;
use crate::view::{AnyView, Element};
use crate::widgets::{confirm, main_button, show_modal};

/// What the picker is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Open { multiple: bool },
    Folder,
    Save,
}

const FOLDER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>"#;
const FILE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M6 3h8l5 5v13H6z"/><path d="M14 3v5h5"/></svg>"#;

/// Orders names the way people count: `file2` before `file10`, and `a` before `B`. Runs of
/// digits compare as numbers (`007` equals `7` until nothing else differs), everything else
/// compares case-insensitively.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut a_rest, mut b_rest) = (a, b);
    loop {
        match (a_rest.chars().next(), b_rest.chars().next()) {
            (None, None) => break,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
                let (a_end, b_end) = (digits(a_rest), digits(b_rest));
                let (a_num, b_num) = (
                    a_rest[..a_end].trim_start_matches('0'),
                    b_rest[..b_end].trim_start_matches('0'),
                );
                // More digits (without leading zeros) is a bigger number.
                let order = a_num.len().cmp(&b_num.len()).then_with(|| a_num.cmp(b_num));
                if order != Ordering::Equal {
                    return order;
                }
                (a_rest, b_rest) = (&a_rest[a_end..], &b_rest[b_end..]);
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                (a_rest, b_rest) = (&a_rest[x.len_utf8()..], &b_rest[y.len_utf8()..]);
            }
        }
    }
    // Same up to case and leading zeros: keep the order stable and total.
    a.cmp(b)
}

/// A name that sorts naturally, to use as a sort key.
#[derive(Clone, PartialEq, Eq, Debug)]
struct NaturalName(String);

impl PartialOrd for NaturalName {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for NaturalName {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        natural_cmp(&self.0, &other.0)
    }
}

/// One row of the listing.
#[derive(Clone, PartialEq, Debug)]
struct Entry {
    name: String,
    is_dir: bool,
    size: u64,
    modified: Option<SystemTime>,
}

/// The contents of `path`: folders first, then files, each by name.
fn list_dir(path: &Path) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(path).map_err(|e| e.to_string())? {
        let Ok(entry) = entry else { continue };
        // Broken links and the like still show up, as files.
        let meta = entry.metadata().ok();
        let is_dir = std::fs::metadata(entry.path()).is_ok_and(|m| m.is_dir());
        entries.push(Entry {
            name: entry.file_name().to_string_lossy().into_owned(),
            is_dir,
            size: meta.as_ref().map_or(0, |m| m.len()),
            modified: meta.and_then(|m| m.modified().ok()),
        });
    }
    entries.sort_by(|a, b| {
        (!a.is_dir)
            .cmp(&!b.is_dir)
            .then_with(|| natural_cmp(&a.name, &b.name))
    });
    Ok(entries)
}

fn home_dir() -> Option<PathBuf> {
    // Android has no home: the app's own files folder.
    #[cfg(target_os = "android")]
    if let Some(dir) = crate::android::app().and_then(|app| app.internal_data_path()) {
        return Some(dir);
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

/// Folders to jump to: home, the usual folders in it, and the file system's roots.
fn places() -> Vec<(String, PathBuf)> {
    let mut places = Vec::new();
    if let Some(home) = home_dir() {
        places.push((ui("places_home").get(), home.clone()));
        for name in [
            "Desktop",
            "Documents",
            "Downloads",
            "Music",
            "Pictures",
            "Videos",
        ] {
            let path = home.join(name);
            if path.is_dir() {
                places.push((name.to_string(), path));
            }
        }
    }
    #[cfg(target_os = "android")]
    {
        // The app's folder on shared storage, and the shared storage itself (which Android lets
        // an app read only in parts).
        if let Some(dir) = crate::android::app().and_then(|app| app.external_data_path()) {
            places.push((ui("places_app_storage").get(), dir));
        }
        let shared = PathBuf::from("/storage/emulated/0");
        if shared.is_dir() {
            places.push((ui("places_shared_storage").get(), shared));
        }
    }
    if cfg!(windows) {
        for letter in 'A'..='Z' {
            let root = PathBuf::from(format!("{letter}:\\"));
            if root.exists() {
                places.push((format!("{letter}:"), root));
            }
        }
    } else if cfg!(not(target_os = "android")) {
        places.push((ui("places_computer").get(), PathBuf::from("/")));
    }
    places
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn modified_text(time: Option<SystemTime>) -> String {
    time.and_then(|t| jiff::Timestamp::try_from(t).ok())
        .map(|t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// Whether `name` matches the filter's extensions (an empty list or `*` matches everything).
fn matches_filter(name: &str, extensions: &[String]) -> bool {
    if extensions.is_empty() || extensions.iter().any(|e| e == "*") {
        return true;
    }
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    extensions.iter().any(|e| e.eq_ignore_ascii_case(extension))
}

/// A typed name: absolute paths stand for themselves, others are relative to `dir`.
fn resolve(dir: &Path, typed: &str) -> PathBuf {
    let typed = typed.trim();
    let path = Path::new(typed);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    }
}

/// Shows the picker; the chosen paths, or nothing if it was cancelled.
pub(crate) async fn pick(options: FileDialog, kind: Kind) -> Vec<PathBuf> {
    show_modal(Vec::new(), move |finish, focus| {
        picker(options, kind, finish, focus)
    })
    .await
}

fn picker(
    options: FileDialog,
    kind: Kind,
    finish: Rc<dyn Fn(Vec<PathBuf>)>,
    focus: &std::cell::Cell<Option<taffy::NodeId>>,
) -> Element {
    let start = options
        .directory
        .clone()
        .filter(|d| d.is_dir())
        .or_else(home_dir)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("/"));
    let title = options.title.clone().unwrap_or_else(|| {
        match kind {
            Kind::Open { .. } => ui("open_file"),
            Kind::Save => ui("save_file"),
            Kind::Folder => ui("choose_folder"),
        }
        .get()
    });
    let filters = options.filters.clone();

    let dir = signal(start.clone());
    let path_text = signal(start.to_string_lossy().into_owned());
    let show_hidden = signal(false);
    let filter = signal(0usize);
    let selection = signal(None::<Entry>);
    let many = signal(Vec::<Entry>::new());
    let name = signal(options.file_name.clone().unwrap_or_default());

    let listing = resource(
        move || dir.get(),
        |path: PathBuf| async move {
            try_unblock(move || list_dir(&path))
                .await
                .map_err(|e| e.to_string())?
        },
    );
    // A new folder starts with nothing selected and shows its path.
    effect(move || {
        let path = dir.get();
        path_text.set(path.to_string_lossy().into_owned());
        untrack(|| {
            selection.set(None);
            many.set(Vec::new());
        });
    });

    let filter_list = filters.clone();
    let rows = memo(move || {
        let Some(Ok(entries)) = listing.get() else {
            return Vec::new();
        };
        let hidden = show_hidden.get();
        let extensions = match filter.get() {
            0 => Vec::new(),
            i => filter_list
                .get(i - 1)
                .map(|f| f.1.clone())
                .unwrap_or_default(),
        };
        entries
            .into_iter()
            .filter(|e| hidden || !e.name.starts_with('.'))
            .filter(|e| match kind {
                Kind::Folder => e.is_dir,
                _ => e.is_dir || matches_filter(&e.name, &extensions),
            })
            .collect::<Vec<_>>()
    });
    let status = move || match listing.get() {
        Some(Err(error)) => error,
        Some(Ok(_)) if rows.with(|r| r.is_empty()) => ui("empty_folder").get(),
        _ => String::new(),
    };

    // Choosing a file puts its name in the name field.
    effect(move || {
        if let Some(entry) = selection.get().filter(|e| !e.is_dir) {
            name.set(entry.name);
        }
    });

    let go = move |path: PathBuf| {
        if path.is_dir() {
            dir.set(path);
        } else {
            toast(Toast::error(ui("not_a_folder").get()));
        }
    };

    let selected_entries = move || -> Vec<Entry> {
        match kind {
            Kind::Open { multiple: true } => many.get(),
            _ => selection.get().into_iter().collect(),
        }
    };

    let finish_accept = finish.clone();
    let accept = Rc::new(move || {
        let current = dir.get_untracked();
        match kind {
            Kind::Open { .. } => {
                let picked = untrack(selected_entries);
                if let [only] = picked.as_slice()
                    && only.is_dir
                {
                    dir.set(current.join(&only.name));
                    return;
                }
                let files: Vec<PathBuf> = picked
                    .iter()
                    .filter(|e| !e.is_dir)
                    .map(|e| current.join(&e.name))
                    .collect();
                if !files.is_empty() {
                    finish_accept(files);
                    return;
                }
                let typed = name.get_untracked();
                if typed.trim().is_empty() {
                    return;
                }
                let path = resolve(&current, &typed);
                if path.is_file() {
                    finish_accept(vec![path]);
                } else if path.is_dir() {
                    dir.set(path);
                } else {
                    toast(Toast::error(ui("not_found").get()));
                }
            }
            Kind::Folder => {
                let chosen = untrack(selected_entries)
                    .into_iter()
                    .find(|e| e.is_dir)
                    .map_or(current.clone(), |e| current.join(e.name));
                finish_accept(vec![chosen]);
            }
            Kind::Save => {
                let typed = name.get_untracked();
                if typed.trim().is_empty() {
                    return;
                }
                let path = resolve(&current, &typed);
                if path.is_dir() {
                    dir.set(path);
                } else if path.exists() {
                    let finish = finish_accept.clone();
                    let file = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    spawn_local(async move {
                        if confirm(format!("{} “{file}”?", ui("replace").get()))
                            .detail(ui("replace_detail").get())
                            .confirm_label(ui("replace").get())
                            .danger()
                            .await
                        {
                            finish(vec![path]);
                        }
                    });
                } else {
                    finish_accept(vec![path]);
                }
            }
        }
    });

    let can_accept = memo(move || match kind {
        Kind::Folder => true,
        Kind::Save => !name.get().trim().is_empty(),
        Kind::Open { .. } => !selected_entries().is_empty() || !name.get().trim().is_empty(),
    });
    let accept_label = match kind {
        Kind::Open { .. } => ui("open"),
        Kind::Save => ui("save"),
        Kind::Folder => ui("choose"),
    }
    .get();

    // Below this window width the picker is a sheet for small screens (phones).
    let win = use_window();
    let compact = memo(move || win.size().width < COMPACT_BELOW);
    // With the on-screen keyboard up, little height is left: the list gets all of it.
    let short = memo(move || {
        let bars = win.safe_area();
        win.size().height - bars.top - bars.bottom < SHORT_BELOW
    });

    let places_list = places();
    let filter_options: Vec<DropdownOption<usize>> = std::iter::once(ui("all_files").get())
        .chain(filters.iter().map(|f| f.0.clone()))
        .enumerate()
        .map(|(i, label)| DropdownOption::new(i, label))
        .collect();
    let has_filters = !filters.is_empty() && !matches!(kind, Kind::Folder);

    // The list of entries: three columns, or one with the details under the name.
    let accept_table = accept.clone();
    let make_table = move |compact: bool| -> Element {
        let name_column = table_column(ui("name"), move |e: &Entry| {
            let icon = icon(Icon::svg(if e.is_dir { FOLDER } else { FILE }));
            let title = row((icon, text(e.name.clone()))).style(|s| s.gap(8.0));
            if compact {
                let details = if e.is_dir {
                    modified_text(e.modified)
                } else {
                    format!("{} · {}", human_size(e.size), modified_text(e.modified))
                };
                column((
                    title,
                    text(details)
                        .font_small()
                        .style(|s| s.color(theme().text_muted)),
                ))
                .style(|s| s.gap(2.0))
                .into_any()
            } else {
                title.into_any()
            }
        })
        .sort_by_key(|e: &Entry| (!e.is_dir, NaturalName(e.name.clone())));
        let mut table_view = table(move || rows.get()).column(name_column);
        if !compact {
            table_view = table_view
                .column(
                    table_column(ui("size"), |e: &Entry| {
                        text(if e.is_dir {
                            String::new()
                        } else {
                            human_size(e.size)
                        })
                        .style(|s| s.color(theme().text_muted))
                    })
                    .width(90.0)
                    .sort_by_key(|e: &Entry| e.size),
                )
                .column(
                    table_column(ui("modified"), |e: &Entry| {
                        text(modified_text(e.modified)).style(|s| s.color(theme().text_muted))
                    })
                    .width(150.0)
                    .sort_by_key(|e: &Entry| e.modified),
                );
        } else {
            // Rows big enough for a finger.
            table_view = table_view.row_padding(10.0);
        }
        let mut table_view = table_view.selection(selection);
        if matches!(kind, Kind::Open { multiple: true }) {
            table_view = table_view.multi_selection(many);
        }
        let accept = accept_table.clone();
        table_view
            .tap_activates(compact)
            .on_activate(move |entry: Entry| {
                if entry.is_dir {
                    dir.set(dir.get_untracked().join(entry.name));
                } else if matches!(kind, Kind::Folder) {
                    // Files aren't shown for folders.
                } else if !compact || matches!(kind, Kind::Open { multiple: false }) {
                    // A double click, or a tap when one file is wanted: that's the choice.
                    // (Saving and choosing several files continue with the buttons.)
                    selection.set(Some(entry));
                    accept();
                }
            })
            // The list takes what the folder content and the status line leave.
            .style(|s| s.fill_width().fill_height())
            .flex(1.0)
            .build()
    };

    let focus_id: Rc<Cell<Option<taffy::NodeId>>> = Rc::default();
    let (focus_target, accept_body) = (focus_id.clone(), accept.clone());
    let cancel_body = finish.clone();
    let body = move |compact: bool| -> AnyView {
        let (submit_name, accept_button, cancel) = (
            accept_body.clone(),
            accept_body.clone(),
            cancel_body.clone(),
        );
        let (cancel_name, cancel_path) = (cancel_body.clone(), cancel_body.clone());
        let go = go;
        // Keys (Escape, Enter) go to the picker: the name field has the focus, except when
        // only a folder is chosen. Escape in a text field is the field's to handle.
        let name_field = text_input(name)
            .placeholder(ui("file_name"))
            .on_submit(move |_: String| submit_name())
            .on_cancel(move || cancel_name(Vec::new()))
            .build();
        let accept_field = main_button(accept_label.clone(), false, move || accept_button())
            .disabled(move || !can_accept.get())
            .build();
        // Focus: the name field where a name is typed. On a phone only when saving: elsewhere
        // it would bring up the keyboard before anyone asked for it.
        if focus_target.get().is_none() {
            let wants_name = match kind {
                Kind::Folder => false,
                Kind::Save => true,
                Kind::Open { .. } => !compact,
            };
            focus_target.set(Some(if wants_name {
                name_field.id
            } else {
                accept_field.id
            }));
        }
        // In a row the field takes the free width; stacked it keeps its own height.
        let name_field: AnyView = if compact {
            name_field.into_any()
        } else {
            name_field.flex(1.0).into_any()
        };
        let up = button(icon(Icon::ChevronUp))
            .on_click(move || {
                if let Some(parent) = dir.get_untracked().parent() {
                    dir.set(parent.to_path_buf());
                }
            })
            .label(ui("parent_folder"))
            .tooltip(ui("parent_folder"));
        let path_field = text_input(path_text)
            .placeholder(ui("places_computer"))
            .on_submit(move |typed: String| go(resolve(&dir.get_untracked(), &typed)))
            .on_cancel(move || cancel_path(Vec::new()))
            .flex(1.0);
        let table_view = make_table(compact);
        let status_line = dynamic(status, |message: String| {
            if message.is_empty() {
                empty().into_any()
            } else {
                text(message)
                    .wrap()
                    .style(|s| s.color(theme().text_muted))
                    .into_any()
            }
        });
        let list_column = ui! {
            column(flex: 1.0, align: Align::Start) {
                style { gap: 4.0, fill_height, fill_width },
                table_view,
                status_line,
            }
        };
        let place_buttons = || place_rows(places_list.clone(), dir);
        let filter_field = has_filters.then(|| dropdown(filter, filter_options.clone()));

        if compact {
            // A sheet for small screens: everything stacked, the list in the middle.
            ui! {
                column {
                    style { gap: crate::space(8.0), fill_height },
                    show(move || !short.get(), {
                        let title = title.clone();
                        move || text(title.clone()).font_large().bold()
                    }),
                    row {
                        style { gap: crate::space(6.0) },
                        up,
                        path_field,
                    },
                    show(move || !short.get(), {
                        let chips = places_list.clone();
                        move || {
                            let strip =
                                scroll(row(place_chips(chips.clone(), dir)).style(|s| s.gap(6.0)))
                                    .horizontal()
                                    .build();
                            // A scroll area may shrink to nothing, and the list below takes all
                            // the height it can: the strip keeps the height of its chips.
                            crate::tree::with_tree(|t| {
                                t.set_base(strip.id, |b| b.flex_shrink = 0.0)
                            });
                            strip
                        }
                    }),
                    list_column,
                    name_field,
                    show(move || has_filters && !short.get(), {
                        let options = filter_options.clone();
                        move || dropdown(filter, options.clone())
                    }),
                    show(move || !short.get(), move || checkbox(show_hidden, ui("show_hidden"))),
                    row {
                        style { gap: crate::space(8.0) },
                        spacer(),
                        button(ui("cancel"), on_click: move || cancel(Vec::new())),
                        accept_field,
                    },
                }
            }
            .into_any()
        } else {
            ui! {
                column {
                    style { gap: crate::space(10.0), fill_height },
                    text(title.clone()).font_large().bold(),
                    row {
                        style { gap: crate::space(6.0) },
                        up,
                        path_field,
                    },
                    row(flex: 1.0) {
                        style { gap: crate::space(10.0) },
                        column(align: Align::Start) {
                            style { width: 150.0, gap: 2.0, fill_height },
                            ..place_buttons(),
                        },
                        list_column,
                    },
                    row {
                        style { gap: crate::space(8.0) },
                        text(ui("file_name")),
                        name_field,
                        filter_field,
                    },
                    row {
                        style { gap: crate::space(8.0) },
                        checkbox(show_hidden, ui("show_hidden")),
                        spacer(),
                        button(ui("cancel"), on_click: move || cancel(Vec::new())),
                        accept_field,
                    },
                }
            }
            .into_any()
        }
    };

    // The panel: a fixed size on large windows, the whole window (minus the system bars) on
    // small ones.
    let panel = dynamic(move || compact.get(), move |compact: bool| body(compact));
    let result = ui! {
        column {
            style {
                padding: crate::space(16.0),
                rounded_large,
                background: theme().surface,
                border: (1.0, theme().border),
                shadow: (0.0, 12.0, 32.0, rgba(0, 0, 0, 100)),
                color: theme().text,
            },
            panel,
        }
    }
    .style(move |s| {
        let size = win.size();
        let bars = win.safe_area();
        if compact.get() {
            s.width((size.width - 16.0).max(0.0))
                .height((size.height - bars.top - bars.bottom - 16.0).max(0.0))
                .padding(crate::space(12.0))
        } else {
            s.width(800.0_f64.min(size.width - 32.0).max(0.0)).height(
                540.0_f64
                    .min(size.height - bars.top - bars.bottom - 32.0)
                    .max(0.0),
            )
        }
    })
    .build();
    focus.set(focus_id.get());
    result
}

/// Below this window width the picker is laid out for a phone.
const COMPACT_BELOW: f64 = 640.0;
/// Below this window height (the keyboard is up) the picker drops what isn't essential.
const SHORT_BELOW: f64 = 520.0;

/// The places as a column of wide buttons (large windows).
fn place_rows(places: Vec<(String, PathBuf)>, dir: Signal<PathBuf>) -> Vec<AnyView> {
    places
        .into_iter()
        .map(|(label, path)| {
            let target = path.clone();
            button(row((text(label), spacer())))
                .on_click(move || dir.set(target.clone()))
                .style(move |s| {
                    let t = theme();
                    s.fill_width()
                        .background(rgba(0, 0, 0, 0))
                        .border_color(rgba(0, 0, 0, 0))
                        .when(dir.get() == path, |s| s.background(t.control_active))
                        .when_hovered(|s| s.background(t.control_hover))
                })
                .into_any()
        })
        .collect()
}

/// The places as a row of chips (small windows).
fn place_chips(places: Vec<(String, PathBuf)>, dir: Signal<PathBuf>) -> Vec<AnyView> {
    places
        .into_iter()
        .map(|(label, path)| {
            let target = path.clone();
            button(text(label))
                .on_click(move || dir.set(target.clone()))
                .style(move |s| {
                    let t = theme();
                    s.padding_xy(crate::space(14.0), crate::space(10.0))
                        .background(rgba(0, 0, 0, 0))
                        .border_color(rgba(0, 0, 0, 0))
                        .when(dir.get() == path, |s| s.background(t.control_active))
                        .when_hovered(|s| s.background(t.control_hover))
                })
                .into_any()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::natural_cmp;

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        names.sort_by(|a, b| natural_cmp(a, b));
        names
    }

    #[test]
    fn numbers_count_up() {
        assert_eq!(
            sorted(&["10", "9", "1", "100", "2", "11", "3"]),
            ["1", "2", "3", "9", "10", "11", "100"]
        );
        assert_eq!(
            sorted(&["file10.txt", "file2.txt", "file1.txt", "file20.txt"]),
            ["file1.txt", "file2.txt", "file10.txt", "file20.txt"]
        );
    }

    #[test]
    fn numbers_inside_names_and_several_groups() {
        assert_eq!(
            sorted(&["s2e10", "s2e9", "s10e1", "s1e12"]),
            ["s1e12", "s2e9", "s2e10", "s10e1"]
        );
        assert_eq!(sorted(&["a10b", "a9c", "a9b"]), ["a9b", "a9c", "a10b"]);
    }

    #[test]
    fn letters_ignore_case_and_text_comes_after_a_shorter_prefix() {
        assert_eq!(sorted(&["b", "A", "a1", "C"]), ["A", "a1", "b", "C"]);
        assert_eq!(sorted(&["file", "file1", "fil"]), ["fil", "file", "file1"]);
    }

    #[test]
    fn leading_zeros_do_not_change_the_value_and_the_order_is_total() {
        assert_eq!(
            sorted(&["x10", "x007", "x08", "x7"]),
            ["x007", "x7", "x08", "x10"]
        );
        // Equal ignoring case: still a deterministic order.
        assert_eq!(sorted(&["B", "b"]), sorted(&["b", "B"]));
    }
}
