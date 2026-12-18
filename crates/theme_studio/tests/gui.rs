//! The editor window, driven headlessly: edits reach the file, and the file's changes reach
//! the window.

use std::path::{Path, PathBuf};
use std::time::Duration;

use deltaui::testing::Harness;
use serde_json::Value;

fn temp_file(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("theme-studio-gui-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("theme.json");
    let _ = std::fs::remove_file(&path);
    path
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_else(|_| "{}".into())).unwrap()
}

fn window(path: &Path) -> Harness {
    let path = path.to_path_buf();
    let mut h = Harness::with_size(1360, 860, move || {
        theme_studio::gui::app(Some(path.clone()))
    });
    h.pump_settled();
    h
}

#[test]
fn the_window_renders() {
    let path = temp_file("render");
    let mut h = window(&path);
    if let Ok(dir) = std::env::var("SNAPSHOT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        h.render().save(format!("{dir}/window.png")).unwrap();
    }
    assert!(h.find_text("Theme Studio").is_some());
    assert!(h.find_text("accent").is_some());
}

#[test]
fn a_color_typed_into_the_picker_is_saved_and_can_be_undone() {
    let path = temp_file("edit");
    let mut h = window(&path);
    h.click_text("accent");
    let hex = h
        .inputs()
        .into_iter()
        .find(|id| h.input_text(*id).starts_with('#'))
        .expect("the picker's hex field");
    h.focus(hex);
    h.press_char("a", deltaui::Modifiers::CONTROL);
    h.type_text("#ff0000");
    h.pump_until(Duration::from_secs(3), |_| {
        read(&path)["colors"]["accent"] == "#ff0000"
    });
    assert_eq!(
        read(&path)["colors"]["accent"],
        "#ff0000",
        "{}",
        read(&path)
    );
    // The window shows the color in its list, too.
    assert!(h.find_text("#ff0000").is_some());

    h.click_text("Undo");
    h.pump_until(Duration::from_secs(3), |_| {
        read(&path).get("colors").is_none()
    });
    assert!(read(&path).get("colors").is_none(), "{}", read(&path));
}

#[test]
fn a_change_in_the_file_shows_in_the_window() {
    let path = temp_file("external");
    let mut h = window(&path);
    std::fs::write(
        &path,
        r##"{ "base": "dark", "colors": { "accent": "#10b981" }, "radius": 11 }"##,
    )
    .unwrap();
    h.pump_until(Duration::from_secs(3), |h| h.find_text("#10b981").is_some());
    assert!(
        h.find_text("#10b981").is_some(),
        "the list shows the new accent"
    );
    // Taken over, and not written back differently once the autosave has run.
    h.pump_settled();
    assert_eq!(read(&path)["radius"], 11);
    assert_eq!(read(&path)["colors"]["accent"], "#10b981");
}

#[test]
fn the_preview_follows_an_edited_background() {
    let path = temp_file("background");
    let mut h = window(&path);
    h.click_text("background");
    let hex = h
        .inputs()
        .into_iter()
        .find(|id| h.input_text(*id).starts_with('#'))
        .expect("the picker's hex field");
    h.focus(hex);
    h.press_char("a", deltaui::Modifiers::CONTROL);
    h.type_text("#ffffff");
    h.pump_until(Duration::from_secs(3), |_| {
        read(&path)["colors"]["background"] == "#ffffff"
    });
    h.pump_settled();
    let image = h.render();
    if let Ok(dir) = std::env::var("SNAPSHOT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        image.save(format!("{dir}/white-background.png")).unwrap();
    }
    // Inside the preview frame, between the cards: the theme's background.
    let corner = image.get_pixel(1340, 140).0;
    assert!(
        corner[0] > 240 && corner[1] > 240,
        "the preview is still dark: {corner:?}"
    );
}
