//! Files dropped from the OS.

use nativegui::prelude::*;
use nativegui::testing::Harness;

#[test]
fn dropped_files_reach_the_window_handlers() {
    let dir = std::env::temp_dir().join(format!("nativegui-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("notes.txt");
    let b = dir.join("data.bin");
    std::fs::write(&a, "hello from a file").unwrap();
    std::fs::write(&b, [1u8, 2, 3]).unwrap();

    let mut s = None;
    let mut h = Harness::new(|| {
        let names = signal(Vec::<String>::new());
        let first_text = signal(String::new());
        let win = use_window();
        s = Some((names, first_text, win));
        on_file_drop(move |files| {
            names.set(files.iter().map(|f| f.name().to_string()).collect());
            let first = files[0].clone();
            spawn_local(async move {
                first_text.set(first.read_text().await.unwrap_or_default());
            });
        });
        text(move || {
            if win.is_file_hovering() {
                "drop now!"
            } else {
                "drag files here"
            }
        })
    });
    let (names, first_text, win) = s.unwrap();

    h.hover_files(true);
    assert!(win.is_file_hovering());
    assert!(h.find_text("drop now!").is_some());

    h.drop_files([&a, &b]);
    assert!(!win.is_file_hovering());
    assert_eq!(names.get_untracked(), ["notes.txt", "data.bin"]);
    h.pump_until(std::time::Duration::from_secs(2), |_| {
        !first_text.get_untracked().is_empty()
    });
    assert_eq!(first_text.get_untracked(), "hello from a file");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn drops_go_to_the_window_they_happened_in() {
    let mut s = None;
    let mut h = Harness::new(|| {
        let main_drops = signal(0);
        let tool_drops = signal(0);
        s = Some((main_drops, tool_drops));
        on_file_drop(move |_| main_drops.update(|n| *n += 1));
        let open = signal(true);
        window(open, WindowOptions::new("Tool"), move || {
            on_file_drop(move |_| tool_drops.update(|n| *n += 1));
            text("tool")
        })
    });
    let (main_drops, tool_drops) = s.unwrap();
    h.switch_to_window("Tool");
    h.drop_files(["/tmp/x.txt"]);
    assert_eq!(
        (main_drops.get_untracked(), tool_drops.get_untracked()),
        (0, 1)
    );
    h.switch_to_window("main");
    h.drop_files(["/tmp/y.txt"]);
    assert_eq!(
        (main_drops.get_untracked(), tool_drops.get_untracked()),
        (1, 1)
    );
}
