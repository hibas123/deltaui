//! Table & tree.

use super::*;

#[derive(Clone, PartialEq, Debug)]
struct FileRow {
    name: String,
    kind: &'static str,
    size: u64,
}

fn human_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1 << 20) as f64),
        b if b >= 1 << 10 => format!("{:.1} KB", b as f64 / (1 << 10) as f64),
        b => format!("{b} B"),
    }
}

fn folder_children(path: &str) -> Vec<String> {
    let depth = path.matches('/').count();
    if depth >= 4 || path.ends_with(".txt") {
        return Vec::new();
    }
    let mut out: Vec<String> = (1..=3).map(|i| format!("{path}/folder {i}")).collect();
    out.extend((1..=2).map(|i| format!("{path}/file {i}.txt")));
    out
}

pub fn table_tree() -> impl View {
    // The fixed columns shrink on a phone, so the name keeps some room.
    let phone = use_window().size().width < crate::NARROW;
    let (kind_width, size_width) = if phone { (70.0, 65.0) } else { (110.0, 100.0) };
    let kinds = ["Document", "Image", "Archive", "Audio"];
    let files: Vec<FileRow> = (0..2000)
        .map(|i| FileRow {
            name: format!("file {i:04}.{}", ["md", "png", "zip", "ogg"][i % 4]),
            kind: kinds[i % 4],
            size: (i as u64 * 7919) % 5_000_000,
        })
        .collect();
    let files = signal(files);
    let selected = signal(None::<FileRow>);
    let selected_many = signal(Vec::<FileRow>::new());
    let selected_path = signal(None::<String>);
    let selected_paths = signal(Vec::<String>::new());
    ui! {
        page("Table & tree",
            "2000 virtualized rows: sort, resize, keyboard, double-click, right-click. Ctrl+click toggles, Shift+click and Shift+arrows select ranges, Ctrl+A selects all.") {
            column {
                style { gap: 12.0 },
            wrap(gap: 16.0) {
                card(style: { padding: 8.0 }) {
                    table(move || files.get(),
                        column: table_column("Name", |f: &FileRow| text(f.name.clone()).clip())
                            .sort_by_key(|f: &FileRow| f.name.clone()),
                        column: table_column("Kind", |f: &FileRow| text(f.kind).clip())
                            .width(kind_width)
                            .sort_by_key(|f: &FileRow| f.kind),
                        column: table_column("Size", |f: &FileRow| text(human_size(f.size)))
                            .width(size_width)
                            .sort_by_key(|f: &FileRow| f.size),
                        selection: selected,
                        multi_selection: selected_many,
                        on_activate: |f: FileRow| toast(format!("Opened {}", f.name)),
                        row_menu: move |f: FileRow| {
                            let name = f.name.clone();
                            menu()
                                .item("Open", move || toast(format!("Opened {name}")))
                                .item("Delete", move || {
                                    files.update(|all| all.retain(|x| *x != f));
                                    toast(Toast::new(format!("Deleted {}", f.name)))
                                })
                        },
                        style: { height: 380.0, width: cap(540.0) },
                    )
                },
                card(style: { padding: 8.0 }) {
                    tree(
                        || vec!["Home".to_string(), "Projects".to_string()],
                        |path: &String| folder_children(path),
                        |path: &String| {
                            let name = path.rsplit('/').next().unwrap_or(path).to_string();
                            let is_file = name.ends_with(".txt");
                            ui! { text(name, style: { when(is_file) { color: theme().text_muted } }) }
                        },
                        has_children: |path: &String| !path.ends_with(".txt"),
                        selection: selected_path,
                        multi_selection: selected_paths,
                        on_activate: |path: String| toast(format!("Opened {path}")),
                        style: { height: 380.0, width: cap(260.0) },
                    )
                },
            },
            text("{selected_many.get().len()} files and {selected_paths.get().len()} tree items selected",
                style: { color: theme().text_muted },
            ),
            }
        }
    }
}
