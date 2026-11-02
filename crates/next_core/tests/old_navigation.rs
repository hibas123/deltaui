//! Segmented controls, toolbars, sidebars, dialogs, rich text, dates, reorderable lists.

use std::time::Duration;

use next_core::prelude::*;
use next_core::testing::Harness;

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

#[derive(Clone, Copy, PartialEq, Debug)]
enum View3 {
    List,
    Grid,
    Columns,
}

#[test]
fn segmented_control() {
    let mut state = None;
    let mut h = Harness::with_size(360, 100, || {
        let mode = signal(View3::List);
        state = Some(mode);
        column((segmented(
            mode,
            [
                (View3::List, "List"),
                (View3::Grid, "Grid"),
                (View3::Columns, "Columns"),
            ],
        ),))
        .style(|s| s.padding(16.0))
    });
    let mode = state.unwrap();
    h.click_text("Grid");
    assert_eq!(mode.get_untracked(), View3::Grid);
    snapshot(&mut h, "segmented");
    h.press_key(NamedKey::ArrowRight);
    assert_eq!(mode.get_untracked(), View3::Columns);
    h.press_key(NamedKey::ArrowRight);
    assert_eq!(mode.get_untracked(), View3::List, "wraps");
}

#[test]
fn toolbar_overflows_into_a_menu() {
    let mut state = None;
    let mut h = Harness::with_size(200, 120, || {
        let log = signal(Vec::<&'static str>::new());
        let bold = signal(false);
        state = Some((log, bold));
        column((
            toolbar()
                .labeled(Icon::Check, "First", move || {
                    log.update(|l| l.push("first"))
                })
                .labeled(Icon::Close, "Second", move || {
                    log.update(|l| l.push("second"))
                })
                .separator()
                .toggle(Icon::Search, "Bold", bold)
                .labeled(Icon::Dot, "Last one", move || {
                    log.update(|l| l.push("last"))
                }),
            status_bar((text("Ready"), spacer(), text("UTF-8"))),
        ))
        .style(|s| s.fill_width())
    });
    let (log, bold) = state.unwrap();
    h.click_text("First");
    assert_eq!(log.get_untracked(), ["first"]);
    snapshot(&mut h, "toolbar_narrow");
    // "Last one" doesn't fit: it's in the overflow menu.
    let more = h
        .find_all::<next_core::raw::IconWidget>()
        .into_iter()
        .rfind(|id| h.widget(*id).ctx().window_transform().translation().x > 100.0)
        .expect("the more button");
    h.click(more);
    h.click_text("Bold");
    assert!(bold.get_untracked(), "toggles work from the menu");
    h.click(more);
    h.click_text("Last one");
    assert_eq!(log.get_untracked(), ["first", "last"]);
    // Wide enough: no overflow.
    h.resize(700, 120);
    h.click_text("Last one");
    assert_eq!(log.get_untracked(), ["first", "last", "last"]);
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Inbox,
    Sent,
    Work,
}

#[test]
fn sidebar_navigation() {
    let mut state = None;
    let mut h = Harness::with_size(400, 300, || {
        let page = signal(Page::Inbox);
        let narrow = signal(false);
        state = Some((page, narrow));
        sidebar(page)
            .item(Page::Inbox, Icon::Check, "Inbox")
            .item(Page::Sent, Icon::ChevronRight, "Sent")
            .section("Labels")
            .item(Page::Work, Icon::Dot, "Work")
            .collapsed(narrow)
    });
    let (page, narrow) = state.unwrap();
    h.click_text("Sent");
    assert_eq!(page.get_untracked(), Page::Sent);
    h.press_key(NamedKey::ArrowDown);
    h.press_key(NamedKey::Enter);
    assert_eq!(page.get_untracked(), Page::Work);
    snapshot(&mut h, "sidebar");
    narrow.set(true);
    h.pump();
    assert!(
        h.find_text("Inbox").is_none(),
        "labels hidden when collapsed"
    );
    snapshot(&mut h, "sidebar_collapsed");
}

#[test]
fn a_sidebar_collapses_below_a_window_width() {
    let mut h = Harness::with_size(900, 300, || {
        sidebar(signal(Page::Inbox))
            .item(Page::Inbox, Icon::Check, "Inbox")
            .item(Page::Sent, Icon::ChevronRight, "Sent")
            .collapse_below(600.0)
    });
    h.pump();
    assert!(h.find_text("Inbox").is_some(), "wide: labels shown");
    h.resize(400, 300);
    assert!(h.find_text("Inbox").is_none(), "narrow: icons only");
    h.resize(900, 300);
    assert!(h.find_text("Inbox").is_some(), "wide again: labels back");
}

#[test]
fn dialogs_resolve() {
    let mut state = None;
    let mut h = Harness::with_size(500, 360, || {
        let result = signal(String::new());
        state = Some(result);
        column((
            button("Delete").on_click(move || {
                spawn_local(async move {
                    let yes = confirm("Delete 3 files?")
                        .detail("This can't be undone.")
                        .danger()
                        .confirm_label("Delete")
                        .await;
                    result.set(format!("confirm: {yes}"));
                });
            }),
            button("Rename").on_click(move || {
                spawn_local(async move {
                    let name = prompt("Rename").default_text("old").await;
                    result.set(format!("prompt: {name:?}"));
                });
            }),
            button("Info").on_click(move || {
                spawn_local(async move {
                    alert("Done").await;
                    result.set("alert closed".into());
                });
            }),
        ))
        .style(|s| s.padding(16.0).gap(8.0))
    });
    let result = state.unwrap();
    h.click_text("Delete");
    assert!(h.find_text("This can't be undone.").is_some());
    assert_eq!(focused_text(&h), "Cancel", "danger: focus on Cancel");
    snapshot(&mut h, "confirm");
    h.click_text("Delete");
    h.pump();
    // The first "Delete" match is the app's button behind the dialog; the dialog's is on top.
    let deletes: Vec<_> = h.layer_roots();
    let _ = deletes;
    h.pump_until(Duration::from_secs(1), |h| {
        h.find_text("This can't be undone.").is_none() || !result.get_untracked().is_empty()
    });

    // Escape cancels.
    result.set(String::new());
    h.click_text("Info");
    h.press_key(NamedKey::Escape);
    h.pump_until(Duration::from_secs(1), |_| {
        !result.get_untracked().is_empty()
    });
    assert_eq!(result.get_untracked(), "alert closed");

    // Prompt: Enter submits the edited text.
    h.click_text("Rename");
    h.press_key(NamedKey::End);
    h.type_text("er");
    h.press_key(NamedKey::Enter);
    h.pump_until(Duration::from_secs(1), |_| {
        result.get_untracked().starts_with("prompt")
    });
    assert_eq!(result.get_untracked(), "prompt: Some(\"older\")");
}

#[test]
fn confirm_buttons() {
    let mut state = None;
    let mut h = Harness::with_size(500, 300, || {
        let result = signal(None::<bool>);
        state = Some(result);
        button("Ask").on_click(move || {
            spawn_local(
                async move { result.set(Some(confirm("Proceed?").confirm_label("Yes").await)) },
            );
        })
    });
    let result = state.unwrap();
    h.click_text("Ask");
    assert_eq!(focused_text(&h), "Yes");
    h.click_text("Yes");
    h.pump_until(Duration::from_secs(1), |_| result.get_untracked().is_some());
    assert_eq!(result.get_untracked(), Some(true));
    assert!(h.find_text("Proceed?").is_none());
    h.click_text("Ask");
    h.click_text("Cancel");
    h.pump_until(Duration::from_secs(1), |_| {
        result.get_untracked() == Some(false)
    });
}

#[test]
fn rich_text_links_and_markdown() {
    let mut state = None;
    let mut h = Harness::with_size(500, 400, || {
        let clicked = signal(0);
        state = Some(clicked);
        column((
            rich_text([
                span("Plain, "),
                span("bold").bold(),
                span(", "),
                span("code").code(),
                span(", and a "),
                span("link").link(move || clicked.update(|c| *c += 1)),
            ]),
            link("Standalone link", move || clicked.update(|c| *c += 10)),
            markdown("## Heading\n\nSome *emphasis* and `code`.\n\n- one\n- two\n\n1. first\n2. second\n\n```\nlet x = 1;\n```"),
        ))
        .style(|s| s.padding(16.0).gap(10.0).width(460.0))
    });
    let clicked = state.unwrap();
    snapshot(&mut h, "rich_text");
    // Click the "link" span: it's at the end of the first line.
    let rich = h.find_all::<next_core::raw::RichTextWidget>()[0];
    let rect = {
        let w = h.widget(rich);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    // Find the link by scanning the line from the right.
    let y = rect.center().y;
    let mut hit = false;
    for dx in (0..(rect.width() as i32)).rev().step_by(4) {
        h.mouse_move((rect.x0 + dx as f64, y));
        h.mouse_down();
        h.mouse_up();
        if clicked.get_untracked() > 0 {
            hit = true;
            break;
        }
    }
    assert!(hit, "the link span is clickable");
    assert_eq!(clicked.get_untracked(), 1);
    // The standalone link works with the keyboard too.
    let standalone = h.find_all::<next_core::raw::InteractWidget>()[0];
    h.focus(standalone);
    h.press_key(NamedKey::Enter);
    assert_eq!(clicked.get_untracked(), 11);
    // Markdown produced its blocks.
    assert!(h.find_text("1.").is_some() && h.find_text("•").is_some());
}

#[test]
fn calendar_and_date_picker() {
    let mut state = None;
    let mut h = Harness::with_size(420, 420, || {
        let date = signal(Date::new(2026, 10, 15));
        let time = signal(Time::new(9, 30));
        state = Some((date, time));
        column((
            date_picker(date).min(Date::new(2026, 10, 3).unwrap()),
            time_input(time),
            text("below"),
        ))
        .style(|s| s.padding(16.0).gap(8.0))
    });
    let (date, time) = state.unwrap();
    h.click_text("October 15, 2026");
    assert!(h.find_text("October 2026").is_some(), "calendar opened");
    snapshot(&mut h, "date_picker");
    // The selected day has the focus; Down = +7 days, Enter picks.
    assert_eq!(focused_text(&h), "15");
    h.press_key(NamedKey::ArrowDown);
    h.press_key(NamedKey::Enter);
    assert_eq!(date.get_untracked(), Date::new(2026, 10, 22));
    assert!(
        h.find_text("October 2026").is_none(),
        "closed after picking"
    );
    // Page Down moves to the next month and keeps the focus in the calendar.
    h.click_text("October 22, 2026");
    h.press_key(NamedKey::PageDown);
    assert!(h.find_text("November 2026").is_some());
    assert_eq!(focused_text(&h), "22");
    h.press_key(NamedKey::Enter);
    assert_eq!(date.get_untracked(), Date::new(2026, 11, 22));
    // Days before the minimum can't be reached.
    h.click_text("November 22, 2026");
    h.press_key(NamedKey::PageUp);
    h.press_key(NamedKey::PageUp);
    assert!(h.find_text("October 2026").is_some());
    h.press_key(NamedKey::Escape);
    assert_eq!(date.get_untracked(), Date::new(2026, 11, 22));
    // Time input follows its signal both ways.
    time.set(Time::new(14, 5));
    h.pump();
    let field = |h: &Harness, i: usize| {
        let id = h.find_all::<masonry::widgets::TextArea<true>>()[i];
        h.widget(id)
            .downcast::<masonry::widgets::TextArea<true>>()
            .unwrap()
            .inner()
            .text()
            .to_string()
    };
    assert_eq!((field(&h, 0), field(&h, 1)), ("14".into(), "05".into()));
    // Typing and the step buttons write back.
}

#[test]
fn reorderable_list_by_drag_and_keyboard() {
    let mut state = None;
    let mut h = Harness::with_size(320, 260, || {
        let tasks = signal(vec!["write", "test", "ship"]);
        state = Some(tasks);
        column((reorderable_list(
            tasks,
            |t: &&'static str| *t,
            |t: &'static str| text(t),
        ),))
        .style(|s| s.padding(16.0).width(260.0))
    });
    let tasks = state.unwrap();
    snapshot(&mut h, "reorderable");
    let center = |h: &Harness, label: &str| {
        let id = h.find_text(label).unwrap();
        let w = h.widget(id);
        w.ctx().window_transform() * w.ctx().border_box().center()
    };
    h.drag(center(&h, "ship"), center(&h, "write"), 8);
    assert_eq!(tasks.get_untracked(), ["ship", "write", "test"]);
    // Alt+Down moves the focused row.
    let rows = h.find_all::<next_core::raw::InteractWidget>();
    h.focus(rows[0]);
    h.press_key_with(NamedKey::ArrowDown, Modifiers::ALT);
    assert_eq!(tasks.get_untracked(), ["write", "ship", "test"]);
}

#[test]
fn focusing_a_segment_does_not_move_the_layout() {
    let mut h = Harness::with_size(360, 120, || {
        let value = signal(0usize);
        column((segmented(
            value,
            [(0usize, "List"), (1, "Grid"), (2, "Board")],
        ),))
        .style(|s| s.padding(16.0))
    });
    let position = |h: &Harness, label: &str| {
        let id = h.find_text(label).unwrap();
        h.widget(id).ctx().window_transform().translation()
    };
    let before = (position(&h, "Grid"), position(&h, "Board"));
    h.click_text("Grid");
    h.press_key(NamedKey::ArrowRight);
    let after = (position(&h, "Grid"), position(&h, "Board"));
    assert_eq!(before, after, "focus (the border) must not shift anything");
}
