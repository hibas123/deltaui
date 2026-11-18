//! The built-in file picker in small windows (phones).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "deltaui-picker-narrow-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Projects")).unwrap();
    std::fs::create_dir_all(dir.join("Photos")).unwrap();
    std::fs::write(dir.join("notes-from-the-long-meeting-last-week.txt"), "a").unwrap();
    std::fs::write(dir.join("report.md"), "b").unwrap();
    std::fs::write(dir.join("Projects").join("inner.txt"), "c").unwrap();
    dir
}

type Slot = Rc<RefCell<Option<Vec<PathBuf>>>>;

#[derive(Clone, Copy)]
enum Ask {
    OneFile,
    Files,
    Save,
}

fn open_picker(width: u32, height: u32, dir: PathBuf, ask: Ask) -> (Harness, Slot) {
    let slot: Slot = Rc::default();
    let out = slot.clone();
    let mut h = Harness::with_size(width, height, move || {
        let (out, dir) = (out.clone(), dir.clone());
        button("Ask").on_click(move || {
            let (out, dir) = (out.clone(), dir.clone());
            spawn_local(async move {
                let dialog = FileDialog::new()
                    .directory(dir)
                    .builtin()
                    .filter("Text", &["txt", "md"]);
                let paths: Vec<PathBuf> = match ask {
                    Ask::Save => dialog
                        .file_name("new.txt")
                        .save_file()
                        .await
                        .into_iter()
                        .collect(),
                    Ask::Files => dialog
                        .open_files()
                        .await
                        .into_iter()
                        .filter_map(|f| f.path().map(|p| p.to_path_buf()))
                        .collect(),
                    Ask::OneFile => dialog
                        .open_file()
                        .await
                        .and_then(|f| f.path().map(|p| p.to_path_buf()))
                        .into_iter()
                        .collect(),
                };
                *out.borrow_mut() = Some(paths);
            });
        })
    });
    h.click_text("Ask");
    h.pump();
    h.pump_until(std::time::Duration::from_secs(3), |h| {
        h.find_text("report.md").is_some()
    });
    (h, slot)
}

fn rect_of(h: &Harness, id: deltaui::NodeId) -> kurbo::Rect {
    let widget = h.widget(id);
    let ctx = widget.ctx();
    ctx.window_transform().transform_rect_bbox(ctx.border_box())
}

/// Taps the widget showing `label` with a finger.
fn tap(h: &mut Harness, label: &str) {
    let id = h
        .find_text(label)
        .unwrap_or_else(|| panic!("{label:?} not shown"));
    let at = rect_of(h, id).center();
    h.touch_down(0, at);
    h.touch_up(0, at);
    h.pump();
}

fn shown(h: &Harness, label: &str) -> bool {
    h.find_text(label).is_some()
}

#[test]
fn everything_fits_a_phone_window() {
    let (mut h, _) = open_picker(360, 780, scratch_dir("fits"), Ask::OneFile);
    h.render();
    for label in [
        "Open file",
        "Home",
        "Projects",
        "report.md",
        "Show hidden files",
        "Cancel",
        "Open",
    ] {
        let id = h
            .find_text(label)
            .unwrap_or_else(|| panic!("{label:?} not shown"));
        let r = rect_of(&h, id);
        assert!(
            r.x0 >= 0.0 && r.x1 <= 360.0 && r.y0 >= 0.0 && r.y1 <= 780.0,
            "{label:?} is outside the window: {r:?}"
        );
    }
    // The name field (its hint is drawn inside the field, not a text of its own).
    for id in h.inputs() {
        let r = rect_of(&h, id);
        assert!(
            r.x0 >= 0.0 && r.x1 <= 360.0,
            "a text field is outside the window: {r:?}"
        );
    }
    assert!(!h.inputs().is_empty());
    // The wide layout's columns are folded into the rows.
    assert!(!shown(&h, "Size") && !shown(&h, "Modified"));
}

#[test]
fn tapping_a_folder_opens_it_and_tapping_a_file_chooses_it() {
    let dir = scratch_dir("tap");
    let (mut h, answer) = open_picker(360, 780, dir.clone(), Ask::OneFile);
    tap(&mut h, "Projects");
    h.pump_until(std::time::Duration::from_secs(3), |h| shown(h, "inner.txt"));
    assert!(!shown(&h, "report.md"), "inside the folder now");

    tap(&mut h, "inner.txt");
    h.pump();
    assert_eq!(
        answer.borrow().clone(),
        Some(vec![dir.join("Projects").join("inner.txt")])
    );
    assert!(!shown(&h, "Open file"), "the picker closed");
}

#[test]
fn several_files_are_toggled_by_tapping() {
    let dir = scratch_dir("many");
    let (mut h, answer) = open_picker(360, 780, dir.clone(), Ask::Files);
    tap(&mut h, "report.md");
    tap(&mut h, "notes-from-the-long-meeting-last-week.txt");
    assert!(answer.borrow().is_none(), "nothing chosen until the button");
    tap(&mut h, "Open");
    h.pump();
    let mut chosen = answer.borrow().clone().expect("answered");
    chosen.sort();
    assert_eq!(
        chosen,
        vec![
            dir.join("notes-from-the-long-meeting-last-week.txt"),
            dir.join("report.md")
        ]
    );

    // Tapping a chosen file again unchooses it.
    let (mut h, answer) = open_picker(360, 780, dir.clone(), Ask::Files);
    tap(&mut h, "report.md");
    tap(&mut h, "report.md");
    tap(&mut h, "notes-from-the-long-meeting-last-week.txt");
    tap(&mut h, "Open");
    h.pump();
    assert_eq!(
        answer.borrow().clone(),
        Some(vec![dir.join("notes-from-the-long-meeting-last-week.txt")])
    );
}

#[test]
fn saving_fills_the_name_and_waits_for_the_button() {
    let dir = scratch_dir("save");
    let (mut h, answer) = open_picker(360, 780, dir.clone(), Ask::Save);
    // Tapping an existing file only suggests its name.
    tap(&mut h, "report.md");
    assert!(answer.borrow().is_none());
    tap(&mut h, "Save");
    h.pump();
    // That name exists: the picker asks before replacing it.
    assert!(shown(&h, "Replace"), "asks before replacing");
}

#[test]
fn the_layout_follows_the_window_and_keeps_the_state() {
    let dir = scratch_dir("resize");
    let (mut h, answer) = open_picker(980, 700, dir.clone(), Ask::OneFile);
    assert!(
        shown(&h, "Size") && shown(&h, "Modified"),
        "wide: all columns"
    );
    // Into a folder, then the window gets narrow (a rotation, a split screen).
    let folder = h.find_text("Projects").unwrap();
    h.double_click(folder);
    h.pump_until(std::time::Duration::from_secs(3), |h| shown(h, "inner.txt"));

    h.resize(360, 780);
    h.pump();
    assert!(shown(&h, "inner.txt"), "still in the folder");
    assert!(!shown(&h, "Size"), "narrow: one column");
    tap(&mut h, "inner.txt");
    h.pump();
    assert_eq!(
        answer.borrow().clone(),
        Some(vec![dir.join("Projects").join("inner.txt")])
    );
}

#[test]
fn a_short_window_gives_the_list_the_space() {
    // A phone with the keyboard up: ~350px of height.
    let (mut h, _) = open_picker(360, 350, scratch_dir("short"), Ask::OneFile);
    assert!(shown(&h, "report.md"), "the list keeps some rows");
    assert!(!shown(&h, "Home"), "no room for the places");
    assert!(!shown(&h, "Show hidden files"));

    // More room again: they come back, and the name field is still the same one.
    let field = h.inputs();
    h.resize(360, 780);
    h.pump();
    assert!(shown(&h, "Home") && shown(&h, "Show hidden files"));
    assert_eq!(h.inputs(), field, "not rebuilt");
}

/// The row of places keeps the height of its chips above the list.
#[test]
fn the_places_keep_their_height() {
    // A long list: it takes all the height it can get.
    let dir = scratch_dir("places");
    for i in 0..60 {
        std::fs::write(dir.join(format!("zz-{i:02}.txt")), "x").unwrap();
    }
    let (mut h, _) = open_picker(360, 780, dir, Ask::OneFile);
    h.render();
    let home = rect_of(&h, h.find_text("Home").expect("Home is shown"));
    let strip = h
        .scrollers()
        .into_iter()
        .map(|s| h.rect_of(s))
        .filter(|r| r.height() < 120.0 && r.x0 <= home.x0 && r.x1 >= home.x1)
        .min_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("the strip of places");
    assert!(
        strip.y0 <= home.y0 && strip.y1 >= home.y1,
        "the strip {strip:?} cuts \"Home\" {home:?}"
    );
}
