//! The built-in file picker, used when the system's file dialog can't be shown.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{FileDialogMode, set_file_dialog_mode};

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("deltaui-picker-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("a.txt"), "a").unwrap();
    std::fs::write(dir.join("b.md"), "b").unwrap();
    std::fs::write(dir.join(".hidden"), "h").unwrap();
    std::fs::write(dir.join("sub").join("c.txt"), "c").unwrap();
    dir
}

type Slot<T> = Rc<RefCell<Option<T>>>;

/// A window with one button that runs `ask` and stores its answer.
fn harness<T: 'static>(
    ask: impl Fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = T>>> + 'static,
) -> (Harness, Slot<T>) {
    let slot: Slot<T> = Rc::default();
    let out = slot.clone();
    let ask = Rc::new(ask);
    let h = Harness::with_size(980, 700, move || {
        let (out, ask) = (out.clone(), ask.clone());
        button("Ask").on_click(move || {
            let (out, ask) = (out.clone(), ask.clone());
            spawn_local(async move {
                let answer = ask().await;
                *out.borrow_mut() = Some(answer);
            });
        })
    });
    (h, slot)
}

fn shown(h: &Harness, label: &str) -> bool {
    h.find_text(label).is_some()
}

fn open_dialog(h: &mut Harness) {
    h.click_text("Ask");
    h.pump_settled();
}

#[test]
fn opens_a_file_by_double_click() {
    let dir = scratch_dir("open");
    let start = dir.clone();
    let (mut h, answer) = harness(move || {
        let start = start.clone();
        Box::pin(async move {
            FileDialog::new()
                .directory(start)
                .builtin()
                .open_file()
                .await
                .and_then(|f| f.path().map(Path::to_path_buf))
        })
    });
    open_dialog(&mut h);
    assert!(shown(&h, "Open file"), "the picker is open");
    for name in ["a.txt", "b.md", "sub"] {
        assert!(shown(&h, name), "{name} is listed");
    }
    assert!(!shown(&h, ".hidden"), "hidden files wait for the switch");

    let a = h.find_text("a.txt").unwrap();
    h.double_click(a);
    h.pump_settled();
    assert_eq!(answer.borrow().clone(), Some(Some(dir.join("a.txt"))));
    assert!(!shown(&h, "Open file"), "the picker closed");
}

#[test]
fn navigates_into_folders_and_picks_with_the_button() {
    let dir = scratch_dir("nav");
    let start = dir.clone();
    let (mut h, answer) = harness(move || {
        let start = start.clone();
        Box::pin(async move {
            FileDialog::new()
                .directory(start)
                .builtin()
                .open_file()
                .await
                .and_then(|f| f.path().map(Path::to_path_buf))
        })
    });
    open_dialog(&mut h);
    let sub = h.find_text("sub").unwrap();
    h.double_click(sub);
    h.pump_settled();
    assert!(shown(&h, "c.txt"), "the folder's content is shown");
    assert!(!shown(&h, "a.txt"));

    h.click_text("c.txt");
    h.click_text("Open");
    h.pump_settled();
    assert_eq!(
        answer.borrow().clone(),
        Some(Some(dir.join("sub").join("c.txt")))
    );
}

#[test]
fn hidden_files_and_filters() {
    let dir = scratch_dir("filter");
    let start = dir.clone();
    let (mut h, _answer) = harness(move || {
        let start = start.clone();
        Box::pin(async move {
            FileDialog::new()
                .directory(start)
                .filter("Markdown", &["md"])
                .builtin()
                .open_file()
                .await
                .is_some()
        })
    });
    open_dialog(&mut h);
    assert!(shown(&h, "a.txt") && shown(&h, "b.md"), "all files first");
    h.click_text("Show hidden files");
    h.pump_settled();
    assert!(shown(&h, ".hidden"));

    // Choose the "Markdown" filter in the dropdown.
    h.click_text("All files");
    h.pump_settled();
    h.click_text("Markdown");
    h.pump_settled();
    assert!(shown(&h, "b.md"));
    assert!(!shown(&h, "a.txt"), "only markdown files and folders");
    assert!(shown(&h, "sub"), "folders stay");
}

#[test]
fn saves_and_asks_before_replacing() {
    let dir = scratch_dir("save");
    let (start, again) = (dir.clone(), dir.clone());
    let (mut h, answer) = harness(move || {
        let start = start.clone();
        Box::pin(async move {
            FileDialog::new()
                .directory(start)
                .file_name("new.txt")
                .builtin()
                .save_file()
                .await
        })
    });
    open_dialog(&mut h);
    assert!(shown(&h, "Save file"));
    h.click_text("Save");
    h.pump_settled();
    assert_eq!(answer.borrow().clone(), Some(Some(dir.join("new.txt"))));

    // An existing name asks first.
    let (mut h, answer) = harness(move || {
        let start = again.clone();
        Box::pin(async move {
            FileDialog::new()
                .directory(start)
                .file_name("a.txt")
                .builtin()
                .save_file()
                .await
        })
    });
    open_dialog(&mut h);
    h.click_text("Save");
    h.pump_settled();
    assert!(answer.borrow().is_none(), "waiting for the answer");
    assert!(shown(&h, "A file with this name already exists."));
    h.click_text("Replace");
    h.pump_settled();
    assert_eq!(answer.borrow().clone(), Some(Some(dir.join("a.txt"))));
}

#[test]
fn chooses_a_folder() {
    let dir = scratch_dir("folder");
    let start = dir.clone();
    let (mut h, answer) = harness(move || {
        let start = start.clone();
        Box::pin(async move {
            FileDialog::new()
                .directory(start)
                .builtin()
                .pick_folder()
                .await
        })
    });
    open_dialog(&mut h);
    assert!(shown(&h, "Choose a folder"));
    assert!(shown(&h, "sub"));
    assert!(!shown(&h, "a.txt"), "only folders are listed");
    // Nothing selected: the folder being shown is the choice.
    h.click_text("Choose");
    h.pump_settled();
    assert_eq!(answer.borrow().clone(), Some(Some(dir.clone())));

    // A selected folder is the choice instead.
    answer.borrow_mut().take();
    open_dialog(&mut h);
    h.click_text("sub");
    h.click_text("Choose");
    h.pump_settled();
    assert_eq!(answer.borrow().clone(), Some(Some(dir.join("sub"))));
}

#[test]
fn cancel_and_escape_choose_nothing() {
    let dir = scratch_dir("cancel");
    let start = dir.clone();
    let (mut h, answer) = harness(move || {
        let start = start.clone();
        Box::pin(async move {
            FileDialog::new()
                .directory(start)
                .builtin()
                .open_files()
                .await
                .len()
        })
    });
    open_dialog(&mut h);
    h.click_text("Cancel");
    h.pump_settled();
    assert_eq!(answer.borrow().clone(), Some(0));

    answer.borrow_mut().take();
    open_dialog(&mut h);
    h.press_key(deltaui::ui_events::keyboard::NamedKey::Escape);
    h.pump_settled();
    assert_eq!(answer.borrow().clone(), Some(0));
}

#[test]
fn several_files_can_be_chosen() {
    let dir = scratch_dir("several");
    let start = dir.clone();
    let (mut h, answer) = harness(move || {
        let start = start.clone();
        Box::pin(async move {
            FileDialog::new()
                .directory(start)
                .builtin()
                .open_files()
                .await
                .into_iter()
                .filter_map(|f| f.path().map(Path::to_path_buf))
                .collect::<Vec<_>>()
        })
    });
    open_dialog(&mut h);
    h.click_text("a.txt");
    let b = h.find_text("b.md").unwrap();
    h.click_with(b, deltaui::Modifiers::CONTROL);
    h.click_text("Open");
    h.pump_settled();
    let mut picked = answer.borrow().clone().expect("answered");
    picked.sort();
    assert_eq!(picked, [dir.join("a.txt"), dir.join("b.md")]);
}

#[test]
fn the_mode_decides_which_dialog_is_used() {
    let dir = scratch_dir("mode");
    set_file_dialog_mode(FileDialogMode::Builtin);
    let start = dir.clone();
    let (mut h, answer) = harness(move || {
        let start = start.clone();
        // No `.builtin()` here: the mode alone chooses the built-in picker.
        Box::pin(async move {
            FileDialog::new()
                .directory(start)
                .open_file()
                .await
                .is_some()
        })
    });
    open_dialog(&mut h);
    assert!(shown(&h, "Open file"));
    h.click_text("Cancel");
    h.pump_settled();
    assert_eq!(answer.borrow().clone(), Some(false));
    set_file_dialog_mode(FileDialogMode::Auto);
}

#[test]
fn names_are_ordered_the_way_people_count() {
    let dir = scratch_dir("natural");
    for name in [
        "file1", "file2", "file3", "file9", "file10", "file11", "file100",
    ] {
        std::fs::write(dir.join(name), "x").unwrap();
    }
    let start = dir.clone();
    let (mut h, _) = harness(move || {
        let start = start.clone();
        Box::pin(async move {
            FileDialog::new()
                .directory(start)
                .builtin()
                .open_file()
                .await
                .is_some()
        })
    });
    open_dialog(&mut h);
    let y = |h: &Harness, label: &str| {
        let id = h
            .find_text(label)
            .unwrap_or_else(|| panic!("{label} is not shown"));
        (h.widget(id).ctx().window_transform() * deltaui::kurbo::Point::ORIGIN).y
    };
    let counted = [
        "file1", "file2", "file3", "file9", "file10", "file11", "file100",
    ];
    let order = |h: &Harness| {
        let mut shown: Vec<(f64, &str)> = counted
            .iter()
            .filter(|n| h.find_text(n).is_some())
            .map(|n| (y(h, n), *n))
            .collect();
        shown.sort_by(|a, b| a.0.total_cmp(&b.0));
        shown.into_iter().map(|(_, n)| n).collect::<Vec<_>>()
    };
    assert_eq!(order(&h), counted, "the listing counts up");

    // Sorting by the name column does too, in both directions.
    h.click_text("Name");
    h.pump_settled();
    assert_eq!(order(&h), counted);
    h.click_text("Name");
    h.pump_settled();
    let mut backwards = counted.to_vec();
    backwards.reverse();
    assert_eq!(order(&h), backwards);
}

/// A picker whose window closes goes with it: nothing of it runs on in the windows after, and
/// the code awaiting it (written for a component that is gone) doesn't resume.
#[test]
fn closing_the_window_cancels_the_picker() {
    set_file_dialog_mode(FileDialogMode::Builtin);
    let slot = {
        let (mut h, slot) = harness(|| Box::pin(FileDialog::new().open_file()));
        h.click_text("Ask");
        h.pump();
        assert!(slot.borrow().is_none(), "the picker is open");
        slot
    };
    let mut h = Harness::with_size(400, 300, || text("next"));
    set_theme(Theme::dark());
    h.resize(500, 300);
    set_theme(Theme::light());
    h.pump();
    assert!(slot.borrow().is_none(), "no answer");
}
