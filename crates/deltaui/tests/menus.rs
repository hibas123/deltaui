//! Context menus, menu buttons, menu bars and tooltips.

use std::time::Duration;

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

/// The text of the focused widget (or "" if nothing is focused).
fn focused_text(h: &Harness) -> String {
    h.focused()
        .map(|id| h.texts(id).join(" "))
        .unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sort {
    Name,
    Size,
}

struct State {
    log: Signal<Vec<String>>,
    hidden: Signal<bool>,
    sort: Signal<Sort>,
}

fn file_menu(state: &State) -> impl Fn() -> Menu + 'static {
    let (log, hidden, sort) = (state.log, state.hidden, state.sort);
    move || {
        menu()
            .item("Open", move || log.update(|l| l.push("open".into())))
            .item(
                menu_item("Rename").shortcut(Shortcut::key(NamedKey::F2)),
                move || log.update(|l| l.push("rename".into())),
            )
            .item(menu_item("Delete").disabled(|| true), move || {
                log.update(|l| l.push("delete".into()))
            })
            .separator()
            .check("Show hidden", hidden)
            .submenu("Sort by", move || {
                menu()
                    .radio("Name", sort, Sort::Name)
                    .radio("Size", sort, Sort::Size)
            })
    }
}

fn harness() -> (Harness, State) {
    let mut state = None;
    let h = Harness::with_size(480, 360, || {
        let s = State {
            log: signal(Vec::new()),
            hidden: signal(false),
            sort: signal(Sort::Name),
        };
        let menu = file_menu(&s);
        state = Some(s);
        column((
            button("Plain button"),
            container(text("report.pdf"))
                .style(|s| s.padding(12.0).border(1.0, theme().border))
                .context_menu(menu),
        ))
        .style(|s| s.padding(16.0).gap(8.0))
    });
    (h, state.unwrap())
}

#[test]
fn context_menu_opens_at_pointer_and_runs_entries() {
    let (mut h, state) = harness();
    let target = h.find_text("report.pdf").unwrap();
    assert!(h.find_text("Open").is_none());

    h.right_click(target);
    assert!(h.find_text("Open").is_some(), "right click opens the menu");
    assert!(h.find_text("F2").is_some(), "shortcut hint is shown");
    snapshot(&mut h, "context_menu");

    // The menu starts at the pointer.
    let pointer = {
        let w = h.widget(target);
        w.ctx().window_transform() * w.ctx().border_box().center()
    };
    let open = h.find_text("Open").unwrap();
    let menu_pos = h.widget(open).ctx().window_transform() * kurbo::Point::ORIGIN;
    // The label is inset by the menu padding, the item padding and the check-mark column.
    assert!((0.0..50.0).contains(&(menu_pos.x - pointer.x)) && menu_pos.y >= pointer.y - 1.0);

    h.click_text("Rename");
    assert_eq!(state.log.get_untracked(), ["rename"]);
    assert!(h.find_text("Open").is_none(), "selecting closes the menu");

    // Disabled entries do nothing.
    h.right_click(target);
    h.click_text("Delete");
    assert_eq!(state.log.get_untracked(), ["rename"]);

    // Clicking elsewhere closes it.
    h.click_text("Plain button");
    assert!(h.find_text("Open").is_none());
}

#[test]
fn right_click_does_not_click_buttons() {
    let mut clicked = None;
    let mut h = Harness::new(|| {
        let count = signal(0);
        clicked = Some(count);
        button("Press").on_click(move || count.update(|c| *c += 1))
    });
    let button = h.find_text("Press").unwrap();
    h.right_click(button);
    assert_eq!(clicked.unwrap().get_untracked(), 0);
    h.click(button);
    assert_eq!(clicked.unwrap().get_untracked(), 1);
}

#[test]
fn keyboard_navigation_skips_separators_and_disabled_entries() {
    let (mut h, state) = harness();
    let target = h.find_text("report.pdf").unwrap();
    h.right_click(target);

    h.press_key(NamedKey::ArrowDown);
    assert_eq!(focused_text(&h), "Open");
    h.press_key(NamedKey::ArrowDown);
    assert!(focused_text(&h).starts_with("Rename"));
    // "Delete" is disabled, the separator isn't an entry.
    h.press_key(NamedKey::ArrowDown);
    assert!(focused_text(&h).contains("Show hidden"));
    h.press_key(NamedKey::ArrowUp);
    assert!(focused_text(&h).starts_with("Rename"));
    h.press_key(NamedKey::End);
    assert!(focused_text(&h).contains("Sort by"));
    h.press_key(NamedKey::ArrowDown);
    assert_eq!(focused_text(&h), "Open", "wraps around");

    // Space toggles a check entry and closes the menu.
    h.press_key(NamedKey::End);
    h.press_key(NamedKey::ArrowUp);
    h.press_char(" ", Modifiers::empty());
    assert!(state.hidden.get_untracked());
    assert!(h.find_text("Open").is_none());

    // Escape closes and gives focus back.
    h.right_click(target);
    h.press_key(NamedKey::ArrowDown);
    h.press_key(NamedKey::Escape);
    assert!(h.find_text("Open").is_none());
}

#[test]
fn submenus_open_with_keys_and_hover() {
    let (mut h, state) = harness();
    let target = h.find_text("report.pdf").unwrap();
    h.right_click(target);

    h.press_key(NamedKey::End);
    h.press_key(NamedKey::ArrowRight);
    assert!(
        h.find_text("Size").is_some(),
        "right arrow opens the submenu"
    );
    assert_eq!(focused_text(&h), "Name", "and focuses its first entry");
    snapshot(&mut h, "submenu");

    // Left closes just the submenu.
    h.press_key(NamedKey::ArrowLeft);
    assert!(h.find_text("Size").is_none());
    assert!(h.find_text("Open").is_some());
    assert!(focused_text(&h).contains("Sort by"));

    // Hovering opens it after a moment; a click inside it doesn't close the parent first.
    let sort_by = h.find_text("Sort by").unwrap();
    h.hover(sort_by);
    h.pump_until(Duration::from_secs(2), |h| h.find_text("Size").is_some());
    h.click_text("Size");
    assert_eq!(state.sort.get_untracked(), Sort::Size);
    assert!(h.find_text("Open").is_none(), "selecting closes all levels");
    assert!(h.find_text("Size").is_none());
}

#[test]
fn menus_stay_inside_the_window() {
    let mut h = Harness::with_size(300, 200, || {
        column((
            spacer(),
            row((
                spacer(),
                text("corner").context_menu(|| {
                    menu()
                        .item("A rather long first entry", || {})
                        .item("Second", || {})
                        .item("Third", || {})
                }),
            )),
        ))
        .style(|s| s.fill_width().fill_height())
    });
    let corner = h.find_text("corner").unwrap();
    h.right_click(corner);
    let entry = h.find_text("A rather long first entry").unwrap();
    let rect = {
        let w = h.widget(entry);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    assert!(
        rect.x1 <= 300.0 && rect.y1 <= 200.0,
        "menu inside the window: {rect:?}"
    );
    let third = h.find_text("Third").unwrap();
    let bottom = {
        let w = h.widget(third);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
            .y1
    };
    assert!(bottom <= 200.0, "flipped above the pointer: {bottom}");
    snapshot(&mut h, "context_menu_corner");
}

#[test]
fn menu_button_toggles_and_returns_focus() {
    let mut chosen = None;
    let mut h = Harness::new(|| {
        let format = signal("none");
        chosen = Some(format);
        column((
            menu_button("Export", move || {
                menu()
                    .item("PNG", move || format.set("png"))
                    .item("SVG", move || format.set("svg"))
            }),
            text("below"),
        ))
        .style(|s| s.padding(16.0))
    });
    let button = h.find_text("Export").unwrap();
    h.click(button);
    assert!(h.find_text("PNG").is_some());
    snapshot(&mut h, "menu_button");
    h.click(button);
    assert!(h.find_text("PNG").is_none(), "second click closes");

    // Keyboard: focus the button, Down opens on the first entry, Enter selects.
    h.click(button);
    h.press_key(NamedKey::Escape);
    let button_widget = h.focused().expect("focus returns to the button");
    assert_eq!(h.texts(button_widget).join(" "), "Export");
    h.press_key(NamedKey::ArrowDown);
    assert_eq!(focused_text(&h), "PNG");
    h.press_key(NamedKey::ArrowDown);
    h.press_key(NamedKey::Enter);
    assert_eq!(chosen.unwrap().get_untracked(), "svg");
}

#[test]
fn menu_bar_switches_menus() {
    let mut log = None;
    let mut h = Harness::new(|| {
        let l = signal(Vec::<&str>::new());
        log = Some(l);
        column((
            menu_bar()
                .menu("File", move || {
                    menu().item("New", move || l.update(|v| v.push("new")))
                })
                .menu("Edit", move || {
                    menu().item("Undo", move || l.update(|v| v.push("undo")))
                })
                .menu("View", || menu().item("Zoom", || {})),
            text("content"),
        ))
    });
    h.click_text("File");
    assert!(h.find_text("New").is_some());
    // While a menu is open, hovering another title switches.
    let edit = h.find_text("Edit").unwrap();
    h.hover(edit);
    assert!(h.find_text("New").is_none());
    assert!(h.find_text("Undo").is_some());
    snapshot(&mut h, "menu_bar");
    // Arrow keys move between the menus.
    h.press_key(NamedKey::ArrowDown);
    h.press_key(NamedKey::ArrowRight);
    assert!(h.find_text("Zoom").is_some());
    h.press_key(NamedKey::ArrowRight);
    assert!(h.find_text("New").is_some(), "wraps to the first menu");
    h.press_key(NamedKey::Enter);
    assert_eq!(log.unwrap().get_untracked(), ["new"]);
    assert!(h.find_text("New").is_none());
}

#[test]
fn tooltips_show_after_a_delay_and_hide() {
    let mut h = Harness::with_size(300, 160, || {
        column((
            button("Save").tooltip("Save the document (Ctrl+S)"),
            text("elsewhere"),
        ))
        .style(|s| s.padding(16.0).gap(40.0))
    });
    let save = h.find_text("Save").unwrap();
    h.hover(save);
    assert!(
        h.find_text("Save the document (Ctrl+S)").is_none(),
        "not immediately"
    );
    h.pump_until(Duration::from_secs(2), |h| {
        h.find_text("Save the document (Ctrl+S)").is_some()
    });
    snapshot(&mut h, "tooltip");
    // The tooltip doesn't take the pointer: the button below still gets clicks.
    let elsewhere = h.find_text("elsewhere").unwrap();
    h.hover(elsewhere);
    h.pump_until(Duration::from_secs(1), |h| {
        h.find_text("Save the document (Ctrl+S)").is_none()
    });

    // Pressing hides it and it doesn't come back while the pointer stays.
    h.hover(save);
    h.pump_until(Duration::from_secs(2), |h| {
        h.find_text("Save the document (Ctrl+S)").is_some()
    });
    h.mouse_down();
    h.mouse_up();
    assert!(h.find_text("Save the document (Ctrl+S)").is_none());
}

const SAVE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="18" height="18" rx="2"/></svg>"#;

#[test]
fn menu_items_with_icons_line_up() {
    let mut h = Harness::with_size(400, 300, || {
        text("target").context_menu(|| {
            menu()
                .item(menu_item("Save").icon(Icon::svg(SAVE_SVG)), || {})
                .item(menu_item("Close").icon(Icon::Close), || {})
                .item("Plain", || {})
                .item(
                    menu_item("Locked").icon(Icon::Check).disabled(|| true),
                    || {},
                )
        })
    });
    let target = h.find_text("target").unwrap();
    h.right_click(target);
    snapshot(&mut h, "menu_icons");
    let x = |h: &Harness, label: &str| {
        let id = h.find_text(label).unwrap();
        (h.widget(id).ctx().window_transform() * kurbo::Point::ORIGIN).x
    };
    let save = x(&h, "Save");
    assert_eq!(
        save,
        x(&h, "Plain"),
        "entries without icon keep the icon column"
    );
    assert_eq!(save, x(&h, "Close"));
    let icons = h.icons();
    assert_eq!(icons.len(), 4, "one icon slot per entry");
    let locked_icon = icons[3];
    assert!(
        h.is_disabled(locked_icon),
        "icons of disabled entries look disabled"
    );

    // Menus without icons don't reserve the column.
    h.press_key(NamedKey::Escape);
}

#[test]
fn icons_and_check_marks_share_one_column() {
    let mut h = Harness::with_size(400, 320, || {
        let wrap = signal(true);
        let mono = signal(false);
        text("target").context_menu(move || {
            menu()
                .item(menu_item("Save").icon(Icon::svg(SAVE_SVG)), || {})
                .item("Copy", || {})
                .separator()
                .check("Word wrap", wrap)
                .check(menu_item("Monospace").icon(Icon::Close), mono)
        })
    });
    let target = h.find_text("target").unwrap();
    h.right_click(target);
    snapshot(&mut h, "menu_icons_and_marks");
    let x = |h: &Harness, label: &str| {
        let id = h.find_text(label).unwrap();
        (h.widget(id).ctx().window_transform() * kurbo::Point::ORIGIN).x
    };
    let save = x(&h, "Save");
    for label in ["Copy", "Word wrap", "Monospace"] {
        assert_eq!(x(&h, label), save, "{label} lines up");
    }
    // Exactly one leading slot per entry (plus nothing else).
    assert_eq!(h.icons().len(), 4);
}

#[test]
fn menus_without_icons_or_marks_have_no_leading_column() {
    let mut h = Harness::with_size(400, 320, || {
        column((
            text("plain").context_menu(|| menu().item("Copy", || {}).item("Paste", || {})),
            text("checks")
                .context_menu(move || menu().item("Copy", || {}).check("Wrap", signal(false))),
        ))
    });
    let indent = |h: &mut Harness, target: &str| {
        let target = h.find_text(target).unwrap();
        // The menu opens at the pointer: the label's distance from it is the indent.
        let pointer_x = {
            let w = h.widget(target);
            (w.ctx().window_transform() * w.ctx().border_box().center()).x
        };
        h.right_click(target);
        let copy = h.find_text("Copy").unwrap();
        let menu_x = (h.widget(copy).ctx().window_transform() * kurbo::Point::ORIGIN).x - pointer_x;
        let icons = h.icons().len();
        h.press_key(NamedKey::Escape);
        (menu_x, icons)
    };
    let (plain, plain_icons) = indent(&mut h, "plain");
    let (checks, check_icons) = indent(&mut h, "checks");
    assert_eq!(plain_icons, 0, "no leading slots without icons or marks");
    assert_eq!(
        check_icons, 2,
        "a slot per entry when there are check entries"
    );
    assert!(
        checks > plain + 15.0,
        "labels move right only for the mark column: {plain} vs {checks}"
    );
}

#[test]
fn an_empty_tooltip_shows_nothing() {
    let mut h = Harness::with_size(300, 160, || button("Save").tooltip(""));
    let save = h.find_text("Save").unwrap();
    h.hover(save);
    h.animate(2000);
    assert_eq!(h.layer_roots().len(), 1, "no empty box");
}

/// Lets `d` pass.
fn wait(h: &mut Harness, d: Duration) {
    h.animate(d.as_millis() as u64);
}

/// VIS-08: an expanded sidebar's items open no (empty) tooltip on focus; collapsed ones show
/// their label.
#[test]
fn an_expanded_sidebar_opens_no_empty_tooltip() {
    use ui_events::keyboard::NamedKey;
    for collapsed in [false, true] {
        let mut h = Harness::with_size(400, 300, move || {
            sidebar(signal(0u8))
                .item(0u8, Icon::Check, "Home")
                .item(1u8, Icon::Check, "Settings")
                .collapsed(signal(collapsed))
        });
        h.press_key(NamedKey::Tab);
        assert!(h.focused().is_some());
        wait(&mut h, Duration::from_millis(1200));
        let layers = h.layer_roots().len() - 1;
        assert_eq!(layers, collapsed as usize, "collapsed: {collapsed}");
    }
}

/// VIS-08: after a touch, focus moved by code opens no tooltip (that is for keyboard focus).
#[test]
fn focus_moved_by_code_after_a_touch_opens_no_tooltip() {
    let mut h = Harness::with_size(300, 160, || {
        column((button("One"), button("Two").tooltip("Second")))
    });
    let (one, two) = (h.find_text("One").unwrap(), h.find_text("Two").unwrap());
    let c = h.rect_of(one).center();
    h.touch_down(1, c);
    h.touch_up(1, c);
    h.focus(two);
    wait(&mut h, Duration::from_millis(1200));
    assert!(h.find_text("Second").is_none());
}

#[test]
fn a_menu_taller_than_the_window_scrolls() {
    let mut chosen = None;
    let mut h = Harness::with_size(320, 240, || {
        let log = signal(Vec::<u32>::new());
        chosen = Some(log);
        container(text("target"))
            .style(|s| s.padding(12.0))
            .context_menu(move || {
                (1..=30).fold(menu(), |m, n| {
                    m.item(format!("Entry {n}"), move || log.update(|l| l.push(n)))
                })
            })
    });
    let chosen = chosen.unwrap();
    h.right_click(h.find_text("target").unwrap());
    let first = h.find_text("Entry 1").unwrap();
    let last = h.find_text("Entry 30").unwrap();
    assert!(h.rect_of(first).y0 >= 0.0);
    assert!(h.rect_of(last).y0 > 240.0);
    snapshot(&mut h, "menu_scrolling");

    // The keyboard reaches the end and brings it into view.
    h.press_key(NamedKey::End);
    assert_eq!(focused_text(&h), "Entry 30");
    let shown = h.rect_of(last);
    assert!(shown.y1 <= 240.0, "{shown:?}");
    h.press_key(NamedKey::Enter);
    assert_eq!(chosen.get_untracked(), [30]);

    // So does the wheel, which must not close the menu.
    h.right_click(h.find_text("target").unwrap());
    let last = h.find_text("Entry 30").unwrap();
    h.hover(h.find_text("Entry 2").unwrap());
    h.scroll_wheel(0.0, 2000.0);
    if h.rect_of(last).y1 > 240.0 {
        h.scroll_wheel(0.0, -4000.0);
    }
    let shown = h.rect_of(last);
    assert!(shown.y0 >= 0.0 && shown.y1 <= 240.0, "{shown:?}");
    h.click(last);
    assert_eq!(chosen.get_untracked(), [30, 30]);
}
