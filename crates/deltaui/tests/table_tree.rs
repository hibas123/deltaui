//! Tables and trees.

use std::collections::HashSet;

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

fn focused_text(h: &Harness) -> String {
    h.focused()
        .map(|id| h.texts(id).join(" "))
        .unwrap_or_default()
}

fn y_of(h: &Harness, label: &str) -> f64 {
    let id = h
        .find_text(label)
        .unwrap_or_else(|| panic!("{label} not shown"));
    (h.widget(id).ctx().window_transform() * kurbo::Point::ORIGIN).y
}

#[derive(Clone, PartialEq, Debug)]
struct File {
    name: &'static str,
    size: u64,
}

struct TableState {
    selected: Signal<Option<File>>,
    opened: Signal<Vec<&'static str>>,
    deleted: Signal<Vec<&'static str>>,
}

fn files_table(count: usize) -> (Harness, TableState) {
    let mut state = None;
    let h = Harness::with_size(480, 320, || {
        let names: &'static [&'static str] = &["notes.txt", "photo.jpg", "archive.zip", "song.mp3"];
        let files: Vec<File> = (0..count)
            .map(|i| File {
                name: if i < names.len() {
                    names[i]
                } else {
                    Box::leak(format!("file{i:03}.dat").into_boxed_str())
                },
                size: [120, 3_400_000, 52_000, 4_100_000]
                    .get(i)
                    .copied()
                    .unwrap_or(i as u64),
            })
            .collect();
        let s = TableState {
            selected: signal(None),
            opened: signal(Vec::new()),
            deleted: signal(Vec::new()),
        };
        let (opened, deleted) = (s.opened, s.deleted);
        let selected = s.selected;
        state = Some(s);
        table(move || files.clone())
            .column(table_column("Name", |f: &File| text(f.name)).sort_by_key(|f: &File| f.name))
            .column(
                table_column("Size", |f: &File| text(format!("{} B", f.size)))
                    .width(110.0)
                    .sort_by_key(|f: &File| f.size),
            )
            .selection(selected)
            .on_activate(move |f: File| opened.update(|o| o.push(f.name)))
            .row_menu(move |f: File| {
                menu().item("Delete", move || deleted.update(|d| d.push(f.name)))
            })
            .style(|s| s.fill_width().fill_height())
    });
    (h, state.unwrap())
}

#[test]
fn table_sorts_selects_and_activates() {
    let (mut h, state) = files_table(4);
    snapshot(&mut h, "table");
    assert!(
        y_of(&h, "notes.txt") < y_of(&h, "photo.jpg"),
        "data order first"
    );

    h.click_text("Name");
    assert!(y_of(&h, "archive.zip") < y_of(&h, "notes.txt"));
    assert!(y_of(&h, "photo.jpg") < y_of(&h, "song.mp3"));
    h.click_text("Name");
    assert!(
        y_of(&h, "song.mp3") < y_of(&h, "archive.zip"),
        "second click reverses"
    );
    h.click_text("Size");
    assert!(y_of(&h, "notes.txt") < y_of(&h, "archive.zip"));
    assert!(y_of(&h, "photo.jpg") < y_of(&h, "song.mp3"));
    snapshot(&mut h, "table_sorted");

    // Click selects (the selection follows the item when the order changes).
    h.click_text("photo.jpg");
    assert_eq!(state.selected.get_untracked().unwrap().name, "photo.jpg");
    h.click_text("Name");
    assert_eq!(state.selected.get_untracked().unwrap().name, "photo.jpg");

    // Arrow keys move the selection and focus; Enter activates.
    h.click_text("photo.jpg");
    h.press_key(NamedKey::ArrowDown);
    assert_eq!(state.selected.get_untracked().unwrap().name, "song.mp3");
    h.press_key(NamedKey::Home);
    assert_eq!(state.selected.get_untracked().unwrap().name, "archive.zip");
    assert!(focused_text(&h).starts_with("archive.zip"));
    h.press_key(NamedKey::Enter);
    assert_eq!(state.opened.get_untracked(), ["archive.zip"]);

    // Double click activates.
    let notes = h.find_text("notes.txt").unwrap();
    h.double_click(notes);
    assert_eq!(state.opened.get_untracked(), ["archive.zip", "notes.txt"]);

    // Row context menu.
    let song = h.find_text("song.mp3").unwrap();
    h.right_click(song);
    assert_eq!(state.selected.get_untracked().unwrap().name, "song.mp3");
    h.click_text("Delete");
    assert_eq!(state.deleted.get_untracked(), ["song.mp3"]);
}

#[test]
fn table_keyboard_scrolls_long_lists() {
    let (mut h, state) = files_table(500);
    h.click_text("notes.txt");
    for _ in 0..30 {
        h.press_key(NamedKey::ArrowDown);
    }
    assert_eq!(state.selected.get_untracked().unwrap().name, "file030.dat");
    let y = y_of(&h, "file030.dat");
    assert!(y > 0.0 && y < 320.0, "focused row scrolled into view: {y}");
    h.press_key(NamedKey::End);
    h.pump();
    assert_eq!(state.selected.get_untracked().unwrap().name, "file499.dat");
    assert!(h.find_text("file499.dat").is_some(), "jumped to the end");
    assert!(focused_text(&h).starts_with("file499.dat"));
    h.press_key(NamedKey::PageUp);
    assert_eq!(state.selected.get_untracked().unwrap().name, "file489.dat");
}

#[test]
fn table_columns_resize() {
    let (mut h, _) = files_table(4);
    let size_header = h.find_text("Size").unwrap();
    let before = h.widget(size_header).ctx().window_transform() * kurbo::Point::ORIGIN;
    // The resize handle is the gap left of the "Size" header (the only draggable part).
    let handle = h.find_cursor(deltaui::Cursor::ResizeH)[0];
    let handle = h.center_of(handle);
    h.drag(handle, handle - kurbo::Vec2::new(60.0, 0.0), 6);
    let after = h.widget(size_header).ctx().window_transform() * kurbo::Point::ORIGIN;
    assert!(
        after.x < before.x - 30.0,
        "Size column grew to the left: {before:?} → {after:?}"
    );
    // Cells follow the header.
    let cell = h.find_text("120 B").unwrap();
    let cell_x = (h.widget(cell).ctx().window_transform() * kurbo::Point::ORIGIN).x;
    assert!((cell_x - after.x).abs() < 2.0);
}

fn children_of(path: &str) -> Vec<String> {
    match path {
        "/" => vec!["/docs".into(), "/music".into(), "/readme.md".into()],
        "/docs" => vec!["/docs/a.txt".into(), "/docs/b.txt".into()],
        "/music" => vec!["/music/rock".into()],
        "/music/rock" => vec!["/music/rock/song.mp3".into()],
        _ => vec![],
    }
}

fn name_of(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

#[test]
fn tree_expands_navigates_and_activates() {
    let mut state = None;
    let mut h = Harness::with_size(360, 320, || {
        let expanded = signal(HashSet::new());
        let selected = signal(None::<String>);
        let opened = signal(Vec::<String>::new());
        state = Some((expanded, selected, opened));
        tree(
            || children_of("/"),
            |p: &String| children_of(p),
            |p: &String| text(name_of(p)),
        )
        .expanded(expanded)
        .selection(selected)
        .on_activate(move |p: String| opened.update(|o| o.push(p)))
        .style(|s| s.fill_width().fill_height())
    });
    let (expanded, selected, opened) = state.unwrap();
    assert!(h.find_text("docs").is_some());
    assert!(h.find_text("a.txt").is_none(), "collapsed at first");

    // The chevron toggles.
    let docs = h.find_text("docs").unwrap();
    let docs_row = {
        let w = h.widget(docs);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    h.mouse_move(kurbo::Point::new(docs_row.x0 - 12.0, docs_row.center().y));
    h.mouse_down();
    h.mouse_up();
    assert!(h.find_text("a.txt").is_some());
    assert!(
        y_of(&h, "a.txt") < y_of(&h, "music"),
        "children right below"
    );
    snapshot(&mut h, "tree");

    // Keyboard: select docs, Right moves into it, Left goes back to the parent.
    h.click_text("docs");
    h.press_key(NamedKey::ArrowRight);
    assert_eq!(selected.get_untracked().as_deref(), Some("/docs/a.txt"));
    h.press_key(NamedKey::ArrowLeft);
    assert_eq!(selected.get_untracked().as_deref(), Some("/docs"));
    h.press_key(NamedKey::ArrowLeft);
    assert!(h.find_text("a.txt").is_none(), "Left collapses");
    h.press_key(NamedKey::ArrowDown);
    assert_eq!(selected.get_untracked().as_deref(), Some("/music"));
    h.press_key(NamedKey::ArrowRight);
    h.press_key(NamedKey::ArrowRight);
    h.press_key(NamedKey::ArrowRight);
    h.press_key(NamedKey::ArrowRight);
    assert_eq!(
        selected.get_untracked().as_deref(),
        Some("/music/rock/song.mp3")
    );
    assert!(expanded.get_untracked().contains("/music/rock"));
    assert!(focused_text(&h).contains("song.mp3"));

    // Enter on a leaf activates it.
    h.press_key(NamedKey::Enter);
    assert_eq!(opened.get_untracked(), ["/music/rock/song.mp3"]);

    // Double click on a folder toggles it.
    let music = h.find_text("music").unwrap();
    h.double_click(music);
    assert!(!expanded.get_untracked().contains("/music"));
    assert!(h.find_text("rock").is_none());
}

#[test]
fn long_tables_have_a_draggable_scrollbar() {
    let (mut h, _) = files_table(500);
    let list = h
        .scrollers()
        .into_iter()
        .find(|id| h.scroll_max(*id).1 > 1000.0)
        .expect("a long scroll area");
    let rect = {
        let w = h.widget(list);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    snapshot(&mut h, "table_scrollbar");
    // The thumb starts at the top of the right edge; drag it to the bottom.
    let x = rect.x1 - 5.0;
    h.drag((x, rect.y0 + 8.0), (x, rect.y1 + 40.0), 10);
    h.pump();
    assert!(h.find_text("file499.dat").is_some(), "dragged to the end");
    assert!(h.find_text("notes.txt").is_none());
    snapshot(&mut h, "table_scrollbar_end");
    // Clicking the track above the thumb pages up.
    let before = y_of(&h, "file499.dat");
    h.mouse_move((x, rect.y0 + 10.0));
    h.mouse_down();
    h.mouse_up();
    h.pump();
    let moved = h
        .find_text("file499.dat")
        .map_or(f64::MAX, |_| y_of(&h, "file499.dat"));
    assert!(moved > before + 100.0 || moved == f64::MAX, "paged up");
}

#[test]
fn table_multi_selection() {
    let mut state = None;
    let mut h = Harness::with_size(400, 320, || {
        let rows: Vec<&'static str> = vec!["a", "b", "c", "d", "e", "f"];
        let selected = signal(Vec::<&'static str>::new());
        state = Some(selected);
        table(move || rows.clone())
            .column(table_column("Name", |r: &&'static str| text(*r)))
            .multi_selection(selected)
            .style(|s| s.fill_width().fill_height())
    });
    let selected = state.unwrap();
    let cell = |h: &Harness, name: &str| h.find_text(name).unwrap();
    h.click(cell(&h, "b"));
    assert_eq!(selected.get_untracked(), ["b"]);
    h.click_with(cell(&h, "d"), Modifiers::CONTROL);
    assert_eq!(selected.get_untracked(), ["b", "d"], "ctrl+click adds");
    h.click_with(cell(&h, "b"), Modifiers::CONTROL);
    assert_eq!(selected.get_untracked(), ["d"], "ctrl+click toggles off");
    // The last ctrl+clicked row is the anchor (also when it was deselected), as in
    // file managers.
    h.click_with(cell(&h, "f"), Modifiers::SHIFT);
    assert_eq!(
        selected.get_untracked(),
        ["b", "c", "d", "e", "f"],
        "shift+click: range"
    );
    h.click(cell(&h, "d"));
    h.click_with(cell(&h, "f"), Modifiers::SHIFT);
    assert_eq!(selected.get_untracked(), ["d", "e", "f"]);
    snapshot(&mut h, "table_multi");
    // Keyboard: Shift+Up shrinks/extends from the anchor, plain arrows select one.
    h.press_key_with(NamedKey::ArrowUp, Modifiers::SHIFT);
    assert_eq!(selected.get_untracked(), ["d", "e"]);
    h.press_key(NamedKey::ArrowUp);
    assert_eq!(selected.get_untracked(), ["d"]);
    h.press_char("a", Modifiers::CONTROL);
    assert_eq!(selected.get_untracked().len(), 6, "ctrl+a");
}

#[test]
fn tree_multi_selection() {
    let mut state = None;
    let mut h = Harness::with_size(360, 320, || {
        let selected = signal(Vec::<String>::new());
        let expanded = signal(HashSet::from(["/docs".to_string()]));
        state = Some(selected);
        tree(
            || children_of("/"),
            |p: &String| children_of(p),
            |p: &String| text(name_of(p)),
        )
        .expanded(expanded)
        .multi_selection(selected)
        .style(|s| s.fill_width().fill_height())
    });
    let selected = state.unwrap();
    let a = h.find_text("a.txt").unwrap();
    h.click(a);
    let music = h.find_text("music").unwrap();
    h.click_with(music, Modifiers::SHIFT);
    assert_eq!(
        selected.get_untracked(),
        ["/docs/a.txt", "/docs/b.txt", "/music"]
    );
    let docs = h.find_text("docs").unwrap();
    h.click_with(docs, Modifiers::CONTROL);
    assert_eq!(selected.get_untracked().len(), 4);
    // Left/Right still expand and collapse.
    h.click(docs);
    h.press_key(NamedKey::ArrowLeft);
    assert!(h.find_text("a.txt").is_none());
    assert_eq!(selected.get_untracked(), ["/docs"]);
}

#[test]
fn table_rows_highlight_on_hover_also_when_selected() {
    use deltaui::properties::Background;
    let (mut h, _state) = files_table(4);
    let row_of = |h: &Harness, label: &str| {
        h.interactives()
            .into_iter()
            .find(|id| h.texts(*id).iter().any(|t| t == label) && h.texts(*id).len() == 2)
            .unwrap_or_else(|| panic!("no row for {label}"))
    };
    let color = |h: &Harness, id| match h.property::<Background>(id) {
        Background::Color(c) => c.to_rgba8(),
        other => panic!("{other:?}"),
    };
    let row = row_of(&h, "photo.jpg");
    let idle = color(&h, row);
    h.hover(row);
    let hovered = color(&h, row);
    assert_ne!(idle, hovered, "an unselected row changes on hover");

    h.click_text("photo.jpg");
    h.mouse_move((0.0, 0.0));
    let selected = color(&h, row);
    h.hover(row);
    let selected_hovered = color(&h, row);
    assert_ne!(selected, hovered);
    assert_ne!(
        selected, selected_hovered,
        "a selected row changes on hover too"
    );
}

#[test]
fn column_resize_handle_shows_a_resize_cursor() {
    use deltaui::Cursor;
    let (mut h, _state) = files_table(4);
    // The handle sits at the right edge of the "Name" column, in the header.
    let header = h.find_text("Name").unwrap();
    let rect = {
        let w = h.widget(header);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    h.mouse_move((5.0, 200.0));
    assert_eq!(h.cursor(), Cursor::Default);
    // Scan the header row for the handle.
    let mut seen = false;
    let mut x = rect.x0;
    while x < 480.0 {
        h.mouse_move((x, rect.center().y));
        if h.cursor() == Cursor::ResizeH {
            seen = true;
            break;
        }
        x += 1.0;
    }
    assert!(seen, "no resize cursor over the header");
}

#[test]
fn wheel_over_a_table_scrolls_the_table_before_the_page() {
    let mut h = Harness::with_size(480, 400, || {
        let rows: Vec<File> = (0..100)
            .map(|i| File {
                name: Box::leak(format!("row{i:03}").into_boxed_str()),
                size: i,
            })
            .collect();
        scroll(ui! {
            column {
                text("page top"),
                table(move || rows.clone())
                    .column(table_column("Name", |f: &File| text(f.name)))
                    .style(|s| s.fill_width().height(200.0)),
                spacer().style(|s| s.height(600.0)),
                text("page bottom"),
            }
        })
    });
    let top = y_of(&h, "page top");
    let first = y_of(&h, "row000");
    let id = h.find_text("row001").unwrap();
    h.hover(id);

    h.scroll_wheel(0.0, 60.0);
    assert!(
        y_of(&h, "row000") < first - 1.0,
        "the table scrolled under the pointer"
    );
    assert_eq!(y_of(&h, "page top"), top, "the page stayed where it was");
}

#[test]
fn scrollbar_thumb_follows_the_wheel() {
    let (mut h, _) = files_table(500);
    let list = h
        .scrollers()
        .into_iter()
        .find(|id| h.scroll_max(*id).1 > 1000.0)
        .expect("a long scroll area");
    let rect = {
        let w = h.widget(list);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    h.mouse_move((rect.x0 + 40.0, rect.y0 + 60.0));
    // Where the thumb is drawn: the first bright pixel in its column (rows' hover highlight
    // is darker).
    let thumb_top = |h: &mut Harness| {
        let image = h.render();
        let x = (rect.x1 - 4.0) as u32;
        (rect.y0 as u32..rect.y1 as u32).find(|&y| image.get_pixel(x, y).0[0] >= 60)
    };
    let first_y = y_of(&h, "notes.txt");
    let before = thumb_top(&mut h).expect("a thumb");
    // A few wheel steps, not enough to cross a row: no new rows are needed, only the thumb moves.
    for _ in 0..12 {
        h.scroll_wheel(0.0, 2.0);
    }
    assert!(y_of(&h, "notes.txt") < first_y - 1.0, "the rows scrolled");
    // 24 px of 500 rows (14000 px) is a fraction of a pixel of thumb travel: scroll far enough.
    for _ in 0..200 {
        h.scroll_wheel(0.0, 20.0);
    }
    let after = thumb_top(&mut h).expect("a thumb");
    assert!(
        after > before,
        "the thumb moved down with the wheel ({before} -> {after})"
    );
}

#[test]
fn an_async_tree_loads_children_on_first_expansion_and_shows_a_loading_row() {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;
    let loads = Rc::new(Cell::new(0));
    let l = loads.clone();
    let state: Rc<Cell<Option<Signal<HashSet<String>>>>> = Rc::default();
    let s = state.clone();
    let mut h = Harness::with_size(360, 320, move || {
        let expanded = signal(HashSet::new());
        s.set(Some(expanded));
        let l = l.clone();
        tree_async(
            || vec!["/".to_string()],
            move |p: &String| {
                l.set(l.get() + 1);
                let p = p.clone();
                async move {
                    sleep(Duration::from_millis(40)).await;
                    if p == "/" {
                        vec!["/a".to_string(), "/b".to_string()]
                    } else {
                        Vec::new()
                    }
                }
            },
            |p: &String| text(name_of(p)),
        )
        .expanded(expanded)
        .style(|s| s.fill_width().fill_height())
    });
    let expanded = state.take().unwrap();
    assert_eq!(loads.get(), 0, "nothing is fetched while collapsed");
    expanded.update(|e| {
        e.insert("/".to_string());
    });
    h.pump();
    assert_eq!(loads.get(), 1);
    assert!(
        h.find_text("Loading…").is_some(),
        "a row says it is loading"
    );
    assert!(h.find_text("a").is_none());
    h.pump_until(Duration::from_secs(2), |h| h.find_text("a").is_some());
    assert!(h.find_text("a").is_some() && h.find_text("b").is_some());
    assert!(h.find_text("Loading…").is_none());
    // Collapsing and expanding again uses what was fetched.
    expanded.update(|e| {
        e.clear();
    });
    h.pump();
    expanded.update(|e| {
        e.insert("/".to_string());
    });
    h.pump();
    assert!(h.find_text("a").is_some());
    assert_eq!(loads.get(), 1);
}

/// The cells of a flexible column line up in every row and in the header, whatever the rows
/// hold: every row is a flex row of its own, so the shares must not come from the content.
#[test]
fn flexible_columns_line_up_across_rows() {
    #[derive(Clone, PartialEq)]
    struct Row {
        name: &'static str,
        code: &'static str,
        kind: &'static str,
        place: &'static str,
    }
    let rows = vec![
        Row {
            name: "Short",
            code: "C-1",
            kind: "A",
            place: "Here",
        },
        Row {
            name: "A very long name that is far wider than its share of the table, by a lot",
            code: "C-2",
            kind: "B",
            place: "There",
        },
        Row {
            name: "Mid",
            code: "C-3",
            kind: "A type with a long description that does not fit its column either",
            place: "Elsewhere",
        },
    ];
    for width in [1200, 900, 700] {
        let rows = rows.clone();
        let mut h = Harness::with_size(width, 800, move || {
            table(move || rows.clone())
                .column(
                    table_column("Name", |r: &Row| {
                        // An avatar that can't shrink, next to the text.
                        row((
                            container(empty()).style(|s| s.size(24.0, 24.0)),
                            text(r.name),
                        ))
                    })
                    .flex(2.0),
                )
                .column(table_column("Code", |r: &Row| text(r.code)).width(110.0))
                .column(table_column("Type", |r: &Row| text(r.kind)).flex(1.0))
                .column(table_column("Location", |r: &Row| text(r.place)).flex(1.0))
                .style(|s| s.fill_width().fill_height())
        });
        h.pump_settled();
        let x = |label: &str| h.rect_of(h.find_text(label).expect(label)).x0;
        let codes = [x("C-1"), x("C-2"), x("C-3")];
        assert!(
            codes.iter().all(|c| (c - codes[0]).abs() < 0.5),
            "Code column at {width}px: {codes:?}"
        );
        assert!((x("Code") - codes[0]).abs() < 0.5, "header at {width}px");
        let places = [x("Here"), x("There"), x("Elsewhere")];
        assert!(
            places.iter().all(|c| (c - places[0]).abs() < 0.5),
            "Location column at {width}px: {places:?}"
        );
        assert!(
            (x("Location") - places[0]).abs() < 0.5,
            "header at {width}px"
        );
    }
}
