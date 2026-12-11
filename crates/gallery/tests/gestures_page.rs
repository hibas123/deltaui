//! The "Gestures & drop" page, end to end.

use deltaui::kurbo::{Point, Vec2};
use deltaui::persist::persisted;
use deltaui::testing::Harness;

fn center(h: &Harness, label: &str) -> Point {
    let id = h.find_text(label).unwrap_or_else(|| panic!("no {label:?}"));
    let w = h.widget(id);
    w.ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box())
        .center()
}

fn task_order(h: &Harness) -> Vec<String> {
    let mut tasks: Vec<(f64, String)> = ["Design", "Build", "Test", "Ship", "Celebrate"]
        .iter()
        .filter_map(|t| h.find_text(t).map(|_| (center(h, t).y, t.to_string())))
        .collect();
    tasks.sort_by(|a, b| a.0.total_cmp(&b.0));
    tasks.into_iter().map(|(_, t)| t).collect()
}

/// The page is chosen through the saved state: its sidebar entry is below the fold.
fn open_page() -> Harness {
    persisted("page", String::new()).set("gestures".to_string());
    let mut h = Harness::with_size(980, 760, gallery::app);
    h.pump();
    h
}

#[test]
fn panning_clips_the_dot_at_the_board_edge() {
    let mut h = open_page();
    let board = h
        .canvases()
        .into_iter()
        .map(|id| {
            let widget = h.widget(id);
            let ctx = widget.ctx();
            ctx.window_transform().transform_rect_bbox(ctx.border_box())
        })
        .find(|rect| rect.height() == 220.0)
        .expect("gesture board");
    let center = board.center();
    let x_inside = (board.x1 - 4.0) as u32;
    let x_outside = (board.x1 + 4.0) as u32;
    let y = center.y as u32;
    let before = h.render();
    let accent = before.get_pixel(center.x as u32, y);

    h.touch_down(0, center);
    for step in 1..=12 {
        h.touch_move(
            0,
            center.lerp(Point::new(board.x1, center.y), f64::from(step) / 12.0),
        );
    }
    h.touch_up(0, (board.x1, center.y));
    let after = h.render();
    assert_eq!(after.get_pixel(x_inside, y), accent, "the dot moved");
    assert_eq!(
        after.get_pixel(x_outside, y),
        before.get_pixel(x_outside, y)
    );
}

#[test]
fn dropping_on_the_last_item_moves_behind_it() {
    let mut h = open_page();
    // Down onto the last item: the dragged one takes its place, so it ends up last.
    h.drag(center(&h, "Design"), center(&h, "Celebrate"), 12);
    assert_eq!(
        task_order(&h),
        ["Build", "Test", "Ship", "Celebrate", "Design"]
    );
    // From the end up onto the first one: in front of it.
    h.drag(center(&h, "Design"), center(&h, "Build"), 12);
    assert_eq!(
        task_order(&h),
        ["Design", "Build", "Test", "Ship", "Celebrate"]
    );
    // Down onto a middle item: behind it.
    h.drag(center(&h, "Design"), center(&h, "Test"), 12);
    assert_eq!(
        task_order(&h),
        ["Build", "Test", "Design", "Ship", "Celebrate"]
    );
}

#[test]
fn reorder_delete_and_drop_files() {
    let mut h = open_page();
    assert_eq!(
        task_order(&h),
        ["Design", "Build", "Test", "Ship", "Celebrate"]
    );

    // Drag "Ship" onto "Build": it moves in front of it.
    h.drag(center(&h, "Ship"), center(&h, "Build"), 12);
    assert_eq!(
        task_order(&h),
        ["Design", "Ship", "Build", "Test", "Celebrate"]
    );

    // Drag "Test" into the trash.
    h.drag(center(&h, "Test"), center(&h, "Drop here to delete"), 12);
    assert_eq!(task_order(&h), ["Design", "Ship", "Build", "Celebrate"]);

    // Files dropped on the window are listed with their size.
    let path = std::env::temp_dir().join(format!("gallery-drop-{}.txt", std::process::id()));
    std::fs::write(&path, "12345").unwrap();
    h.hover_files(true);
    assert!(h.find_text("Release to drop").is_some());
    h.drop_files([&path]);
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    let expected = format!("{name} (5 bytes)");
    h.pump_until(std::time::Duration::from_secs(2), |h| {
        h.find_text(&expected).is_some()
    });
    std::fs::remove_file(path).ok();

    // Panning the board doesn't break anything and the page stays interactive.
    let board = center(&h, "Gestures & drop") + Vec2::new(200.0, 150.0);
    h.drag(board, board + Vec2::new(60.0, 30.0), 6);
    h.mouse_move(board);
    h.scroll_wheel_with(0.0, 120.0, deltaui::ui_events::keyboard::Modifiers::CONTROL);
    h.render();
}
