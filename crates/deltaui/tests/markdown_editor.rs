//! The Markdown editor: live preview, commands, links, tasks and suggestions.
#![cfg(all(feature = "testing", feature = "markdown-editor"))]

use std::cell::RefCell;
use std::rc::Rc;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use kurbo::Point;

fn action() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    }
}

struct Setup {
    h: Harness,
    value: Signal<String>,
    handle: MarkdownHandle,
    links: Rc<RefCell<Vec<LinkTarget>>>,
}

fn setup(initial: &str, read_only: bool) -> Setup {
    let value = signal(initial.to_string());
    let handle = MarkdownHandle::new();
    let links: Rc<RefCell<Vec<LinkTarget>>> = Rc::default();
    let (inner, seen) = (handle.clone(), links.clone());
    let h = Harness::with_size(500, 500, move || {
        let e = markdown_editor(value)
            .handle(&inner)
            .on_link(move |l| seen.borrow_mut().push(l))
            .completions(|request| match request {
                CompletionRequest::Link(typed) => ["Garden", "Groceries", "Work"]
                    .into_iter()
                    .filter(|n| n.to_lowercase().starts_with(&typed.to_lowercase()))
                    .map(|n| Completion::new(n).detail("Folder"))
                    .collect(),
                CompletionRequest::Tag(_) => vec![Completion::new("home")],
            });
        let e = if read_only { e.read_only() } else { e };
        e.style(|s| {
            s.fill_width()
                .height(500.0)
                .padding(0.0)
                .border(0.0, Color::TRANSPARENT)
        })
    });
    Setup {
        h,
        value,
        handle,
        links,
    }
}

fn focus(s: &mut Setup) {
    let id = s.h.inputs()[0];
    s.h.focus(id);
    s.h.press_key_with(NamedKey::End, action());
}

#[test]
fn typing_keeps_plain_markdown() {
    let mut s = setup("", false);
    focus(&mut s);
    s.h.type_text("# Title");
    s.h.press_key(NamedKey::Enter);
    s.h.type_text("- [ ] one");
    s.h.press_key(NamedKey::Enter);
    s.h.type_text("two");
    s.h.press_key(NamedKey::Enter);
    s.h.press_key(NamedKey::Enter);
    s.h.type_text("end");
    assert_eq!(s.value.get(), "# Title\n- [ ] one\n- [ ] two\nend");
}

#[test]
fn shortcuts_format_and_undo_in_one_step() {
    let mut s = setup("some word", false);
    focus(&mut s);
    s.h.press_char("b", action());
    assert_eq!(s.value.get(), "some **word**");
    s.h.press_char("z", action());
    assert_eq!(s.value.get(), "some word");
    s.h.press_char("y", action());
    assert_eq!(s.value.get(), "some **word**");
    s.h.press_char("b", action());
    s.h.press_char("l", action());
    assert_eq!(s.value.get(), "- [ ] some word");
    s.h.press_key(NamedKey::Tab);
    assert_eq!(s.value.get(), "    - [ ] some word");
    s.h.press_key_with(NamedKey::Tab, Modifiers::SHIFT);
    assert_eq!(s.value.get(), "- [ ] some word");
}

#[test]
fn the_handle_runs_commands_and_selects() {
    let mut s = setup("a\nb", false);
    s.handle.select(2..3);
    assert_eq!(s.handle.selection(), 2..3);
    s.handle.run(MarkdownCommand::Heading(2));
    s.h.pump();
    assert_eq!(s.value.get(), "a\n## b");
    s.handle.insert("ü");
    assert_eq!(s.value.get(), "a\nü");
    // Offsets that are no places in the text do no harm.
    s.handle.select(3..999);
    assert_eq!(s.handle.selection(), 2..4);
}

#[test]
fn a_click_ticks_a_task_and_follows_a_link() {
    let mut s = setup("- [ ] task\n[[Garden|here]] we go\nplain", false);
    let at = |s: &Setup, line: usize, x: f64| {
        let r = s.h.rect_of(s.h.inputs()[0]);
        let line_height = 19.0;
        Point::new(r.x0 + x, r.y0 + line_height * (line as f64 + 0.5))
    };
    let p = at(&s, 0, 9.0);
    s.h.click_at(p);
    assert_eq!(s.value.get(), "- [x] task\n[[Garden|here]] we go\nplain");
    s.h.click_at(p);
    assert_eq!(s.value.get(), "- [ ] task\n[[Garden|here]] we go\nplain");
    // The markup in front of `here` is hidden: the link starts at the left edge.
    let p = at(&s, 1, 6.0);
    s.h.click_at(p);
    assert_eq!(
        *s.links.borrow(),
        [LinkTarget::Wiki {
            target: "Garden".into(),
            embed: false
        }]
    );
    // While its line is edited, a click sets the caret.
    s.handle.select(30..30);
    s.handle.focus();
    s.h.pump();
    s.h.click_at(at(&s, 1, 20.0));
    assert_eq!(s.links.borrow().len(), 1);
}

#[test]
fn read_only_text_follows_links_only() {
    let mut s = setup("- [ ] task\nhttps://example.org", true);
    let r = s.h.rect_of(s.h.inputs()[0]);
    s.h.click_at((r.x0 + 9.0, r.y0 + 9.0));
    assert_eq!(s.value.get(), "- [ ] task\nhttps://example.org");
    s.h.click_at((r.x0 + 9.0, r.y0 + 28.0));
    assert_eq!(
        *s.links.borrow(),
        [LinkTarget::Url("https://example.org".into())]
    );
}

#[test]
fn suggestions_complete_links_and_tags() {
    let mut s = setup("", false);
    focus(&mut s);
    s.h.type_text("see [[g");
    s.h.pump();
    assert!(s.h.find_text("Garden").is_some());
    assert!(s.h.find_text("Work").is_none());
    s.h.press_key(NamedKey::ArrowDown);
    s.h.press_key(NamedKey::Enter);
    s.h.pump();
    assert_eq!(s.value.get(), "see [[Groceries]]");
    assert!(s.h.find_text("Garden").is_none(), "closed");
    s.h.type_text(" #h");
    s.h.pump();
    s.h.press_key(NamedKey::Tab);
    assert_eq!(s.value.get(), "see [[Groceries]] #home ");
    // Escape closes them and Enter is a line break again.
    s.h.type_text("[[");
    s.h.pump();
    s.h.press_key(NamedKey::Escape);
    s.h.press_key(NamedKey::Enter);
    assert!(s.value.get().ends_with("[[\n"));
}

#[test]
fn moving_through_formatted_lines_visits_every_line() {
    let text = "# A\n**b** c\n> d\n```rust\nlet x = 1;\n```\n---\n- e";
    let mut s = setup(text, false);
    focus(&mut s);
    s.h.press_key_with(NamedKey::Home, action());
    let line = |s: &Setup| text[..s.handle.selection().start].matches('\n').count();
    for n in 0..8 {
        assert_eq!(line(&s), n);
        s.h.press_key(NamedKey::ArrowDown);
    }
    for n in (0..8).rev() {
        s.h.press_key(NamedKey::ArrowUp);
        assert_eq!(line(&s), n.max(1) - 1);
    }
}

#[test]
fn draws_every_kind_of_line() {
    let text = "---\ntags: [a, b]\n---\n# Project plan\nSome **bold**, *italic*, ~~old~~, ==marked== and `code` text with [[Garden|a link]] and #home/garden.\n\n## Tasks\n- [x] Buy seeds\n- [ ] A longer task that wraps to the next line so that the hanging indent can be seen here\n    - nested item\n1. first\n2. second\n\n> A quote that is\n> two lines long\n\n```rust\nfn main() {\n    let x = \"hi\"; // comment\n}\n```\n---\nThe **caret** is here";
    let mut s = setup(text, false);
    focus(&mut s);
    let shown = s.h.render();
    if let Ok(dir) = std::env::var("MARKDOWN_EDITOR_PNG") {
        shown.save(dir).unwrap();
    }
    assert!(shown.pixels().any(|p| p.0 != shown.get_pixel(0, 0).0));
}

/// An edit in a long document reads and shapes the lines it changed only.
#[test]
fn typing_in_a_long_document_is_quick() {
    let text = "Some **bold** text with a [[link]] and `code`.\n- [ ] item\n".repeat(5000);
    let mut s = setup(&text, false);
    focus(&mut s);
    s.h.type_text("a");
    let start = std::time::Instant::now();
    for _ in 0..20 {
        s.h.type_text("b");
    }
    let each = start.elapsed() / 20;
    deltaui::testing::record_metric(
        "markdown_editor_type_10k_lines",
        each.as_secs_f64() * 1e3,
        "ms",
    );
    println!("{each:?} per key");
    assert!(each.as_millis() < 100, "{each:?} per key");
}

const TABLE: &str = "above\n| Name | Count |\n|:-----|------:|\n| **Beans** | 12 |\n| [[Garden\\|Peas]] | 7 |\nbelow";

/// The text with the caret as `^`.
fn marked(s: &Setup) -> String {
    let mut text = s.value.get();
    text.insert(s.handle.selection().end, '^');
    text
}

#[test]
fn the_caret_walks_through_a_table() {
    let mut s = setup(TABLE, false);
    focus(&mut s);
    let row = |s: &Setup| {
        marked(s)
            .lines()
            .find(|l| l.contains('^'))
            .unwrap()
            .to_owned()
    };
    s.handle.select(0..0);
    // Down through the head and the rows, past the delimiter row.
    for expected in ["| ^Name |", "| ^**Beans", "| ^[[Garden", "^below"] {
        s.h.press_key(NamedKey::ArrowDown);
        assert!(row(&s).starts_with(expected), "{} in {expected}", row(&s));
    }
    for expected in ["| ^[[Garden", "| ^**Beans", "| ^Name |", "^above"] {
        s.h.press_key(NamedKey::ArrowUp);
        assert!(row(&s).starts_with(expected), "{} in {expected}", row(&s));
    }
    // From cell to cell, not over the pipes between them.
    s.h.press_key(NamedKey::End);
    for expected in ["| ^Name | Count |", "| N^ame | Count |"] {
        s.h.press_key(NamedKey::ArrowRight);
        assert_eq!(row(&s), expected);
    }
    s.h.press_key(NamedKey::End);
    assert_eq!(row(&s), "| Name^ | Count |");
    s.h.press_key(NamedKey::ArrowRight);
    assert_eq!(row(&s), "| Name | ^Count |");
    s.h.press_key(NamedKey::ArrowLeft);
    assert_eq!(row(&s), "| Name^ | Count |");
    s.h.press_key_with(NamedKey::ArrowRight, action());
    s.h.press_key_with(NamedKey::ArrowRight, action());
    assert_eq!(row(&s), "| Name | Count^ |");
    s.h.press_key(NamedKey::ArrowRight);
    assert_eq!(row(&s), "| ^**Beans** | 12 |");
    s.h.press_key(NamedKey::ArrowLeft);
    assert_eq!(row(&s), "| Name | Count^ |");
}

#[test]
fn cells_are_edited_and_keep_their_borders() {
    let mut s = setup("| a | b |\n|---|---|\n| c | d |", false);
    focus(&mut s);
    assert_eq!(marked(&s), "| a | b |\n|---|---|\n| c | d^ |");
    s.h.type_text(" e");
    s.h.press_key(NamedKey::Tab);
    s.h.type_text("x");
    s.h.press_key(NamedKey::Tab);
    s.h.type_text("y");
    s.h.press_key(NamedKey::Enter);
    let table = "| a | b |\n|---|---|\n| c | d e |\n| x | y |\n";
    assert_eq!(marked(&s), format!("{table}| ^ |  |"));
    // Backspace and Delete stay inside the borders.
    s.h.press_key(NamedKey::Tab);
    s.h.type_text("q");
    for _ in 0..2 {
        s.h.press_key(NamedKey::Backspace);
    }
    assert_eq!(marked(&s), format!("{table}| ^ |  |"));
    s.h.press_key(NamedKey::Backspace);
    assert_eq!(marked(&s), format!("{}^ |", &table[..table.len() - 3]));
    s.h.press_key_with(NamedKey::Tab, Modifiers::SHIFT);
    s.h.press_key(NamedKey::Delete);
    assert_eq!(marked(&s), "| a | b |\n|---|---|\n| c | d e |\n| x^ | y |");
    // Over several cells and rows, only what is in them goes.
    let start = s.value.get().find("c |").unwrap();
    let end = s.value.get().find("y |").unwrap() + 1;
    s.handle.select(start..end);
    s.h.type_text("N");
    assert_eq!(marked(&s), "| a | b |\n|---|---|\n| N^ |  |\n|  |  |");
    s.h.press_char("z", action());
    assert_eq!(
        s.value.get(),
        "| a | b |\n|---|---|\n| c | d e |\n| x | y |"
    );
}

#[test]
fn a_table_is_made_by_typing_or_a_command() {
    let mut s = setup("", false);
    focus(&mut s);
    s.h.type_text("| a | b |");
    s.h.press_key(NamedKey::Enter);
    s.h.type_text("|---|---|");
    s.h.press_key(NamedKey::Enter);
    s.h.type_text("1");
    s.h.press_key(NamedKey::Enter);
    s.h.press_key(NamedKey::Enter);
    s.h.type_text("end");
    assert_eq!(marked(&s), "| a | b |\n|---|---|\n| 1 |  |\n\nend^");
    assert!(!s.handle.in_table());
    s.handle.run(MarkdownCommand::Table(TableCommand::Insert));
    s.h.pump();
    assert!(s.handle.in_table());
    s.h.type_text("Head");
    s.handle.run(MarkdownCommand::Table(TableCommand::Align(
        TableAlign::Right,
    )));
    s.h.pump();
    assert!(marked(&s).ends_with("end\n\n| Head^ |     |\n| ---: | --- |\n|      |     |"));
}

#[test]
fn clicks_land_in_the_cell_under_them() {
    let mut s = setup("| a | b |\n|---|---|\n| c |  |", false);
    s.h.pump();
    let r = s.h.rect_of(s.h.inputs()[0]);
    // The second column of the last row, which is empty.
    s.h.click_at((r.x0 + 55.0, r.y0 + 45.0));
    assert_eq!(marked(&s), "| a | b |\n|---|---|\n| c | ^ |");
}

#[test]
fn draws_tables() {
    let text = format!(
        "# Tables\n{TABLE}\n\n| Plant | What to do with it | When |\n|---|---|:-:|\n| Tomato | Water every day, but not on the leaves; tie up the new shoots and pinch out the side ones | `June` |\n| Leek | ==Earth up== twice, see https://example.org/a/very/long/address/that/does/not/fit | |"
    );
    let mut s = setup(&text, false);
    focus(&mut s);
    let shown = s.h.render();
    if let Ok(path) = std::env::var("MARKDOWN_TABLE_PNG") {
        shown.save(path).unwrap();
    }
    assert!(shown.pixels().any(|p| p.0 != shown.get_pixel(0, 0).0));
}

/// Whatever is pressed, clicked or run in and around tables: the editor goes on, and undoing
/// everything brings the text back.
#[test]
fn odd_input_in_tables_does_no_harm() {
    use MarkdownCommand as C;
    use TableCommand as T;
    let texts = [
        TABLE,
        "| ä | 🎉 |\n|-|-|\n|| x\\|y | z\n|",
        "a|b\n-|-\n\n```\n| a |\n|---|\n```\n| a |\n|---|",
        "| a |\n|---|\n| b |\n|---|\n> | q |",
    ];
    let keys = [
        NamedKey::ArrowLeft,
        NamedKey::ArrowRight,
        NamedKey::ArrowUp,
        NamedKey::ArrowDown,
        NamedKey::Home,
        NamedKey::End,
        NamedKey::PageDown,
        NamedKey::PageUp,
        NamedKey::Tab,
        NamedKey::Enter,
        NamedKey::Backspace,
        NamedKey::Delete,
    ];
    let mods = [
        Modifiers::empty(),
        Modifiers::empty(),
        Modifiers::SHIFT,
        action(),
        action() | Modifiers::SHIFT,
    ];
    let commands = [
        T::Insert,
        T::RowAbove,
        T::RowBelow,
        T::DeleteRow,
        T::ColumnLeft,
        T::ColumnRight,
        T::DeleteColumn,
        T::Align(TableAlign::Center),
    ];
    let mut seed = 7_u32;
    let mut random = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % n
    };
    for text in texts {
        for _ in 0..6 {
            let mut s = setup(text, false);
            focus(&mut s);
            for _ in 0..150 {
                match random(10) {
                    0..=5 => {
                        s.h.press_key_with(keys[random(keys.len())], mods[random(mods.len())])
                    }
                    6 => s.h.type_text(["|", "é", " ", "x y", "\\", "-"][random(6)]),
                    7 => {
                        let r = s.h.rect_of(s.h.inputs()[0]);
                        let at = (random(200) as f64, random(160) as f64);
                        s.h.click_at((r.x0 + at.0, r.y0 + at.1));
                    }
                    8 => s.handle.run(C::Table(commands[random(commands.len())])),
                    _ => s
                        .handle
                        .insert(["| a | b |\n|---|---|\n", "\n", "p\nq"][random(3)]),
                }
                let sel = s.handle.selection();
                assert!(s.value.get().get(sel).is_some());
            }
            s.h.render();
            for _ in 0..200 {
                s.h.press_char("z", action());
            }
            assert_eq!(s.value.get(), text);
        }
    }
}

const FRUIT: &str = "above\n\n| a | b |\n|---|---|\n| c | d |\n\nbelow";

/// An editor with [`FRUIT`] and the caret `off` bytes after the start of `find`.
fn at(find: &str, off: usize) -> Setup {
    let mut s = setup(FRUIT, false);
    focus(&mut s);
    let i = FRUIT.find(find).unwrap() + off;
    s.handle.select(i..i);
    s.h.pump();
    s
}

#[test]
fn a_typed_pipe_stays_in_its_cell() {
    let mut s = at("c |", 1);
    s.h.type_text("|e");
    assert_eq!(s.value.get(), FRUIT.replace("| c |", "| c\\|e |"));
    // The caret is behind what was typed.
    s.h.type_text("f");
    assert_eq!(s.value.get(), FRUIT.replace("| c |", "| c\\|ef |"));
}

#[test]
fn a_row_written_by_hand_keeps_its_pipes() {
    let mut s = setup("| a | b |\n|---|---|\n", false);
    focus(&mut s);
    s.h.type_text("| c | d |");
    assert_eq!(s.value.get(), "| a | b |\n|---|---|\n| c | d |");
}

#[test]
fn backspace_and_delete_do_not_pull_text_into_a_table() {
    // From the text below: the empty line between stays, only the caret moves.
    let mut s = at("below", 0);
    s.h.press_key(NamedKey::Backspace);
    assert_eq!(s.value.get(), FRUIT);
    s.h.type_text("!");
    assert_eq!(s.value.get(), FRUIT.replace("d |", "d! |"));
    // Delete at the end of the last cell, and on the empty line.
    let mut s = at("d |", 1);
    s.h.press_key(NamedKey::Delete);
    assert_eq!(s.value.get(), FRUIT);
    let blank = FRUIT.find("\n\nbelow").unwrap() + 1;
    s.handle.select(blank..blank);
    s.h.press_key(NamedKey::Delete);
    assert_eq!(s.value.get(), FRUIT);
    // Text above and the table's head.
    let mut s = at("above", 5);
    s.h.press_key(NamedKey::Delete);
    s.h.press_key(NamedKey::Delete);
    assert_eq!(s.value.get(), FRUIT.replacen("\n\n", "\n", 1));
}

#[test]
fn an_empty_line_below_a_table_can_go() {
    let mut s = setup("| a |\n|---|\n| c |\n", false);
    focus(&mut s);
    s.h.press_key(NamedKey::Backspace);
    s.h.type_text("d");
    assert_eq!(s.value.get(), "| a |\n|---|\n| cd |");
}

#[test]
fn line_commands_leave_tables_alone() {
    use MarkdownCommand as C;
    let s = at("c |", 0);
    for command in [
        C::Heading(2),
        C::BulletList,
        C::NumberedList,
        C::TaskList,
        C::Quote,
        C::CodeBlock,
        C::ToggleTask,
        C::Indent,
    ] {
        s.handle.run(command);
        assert_eq!(s.value.get(), FRUIT, "{command:?}");
    }
    s.handle.run(C::Bold);
    assert_ne!(s.value.get(), FRUIT);
}

#[test]
fn arrow_down_leaves_a_table_at_the_end() {
    let table = "| a | b |\n|---|---|\n| c | d |";
    let mut s = setup(table, false);
    focus(&mut s);
    s.h.press_key(NamedKey::ArrowDown);
    s.h.type_text("after");
    assert_eq!(s.value.get(), format!("{table}\n\nafter"));
}

#[test]
fn a_pasted_picture_goes_to_the_app() {
    let value = signal(String::from("Hello"));
    let seen: Rc<RefCell<Vec<(u32, u32)>>> = Rc::default();
    let inner = seen.clone();
    let mut h = Harness::with_size(500, 500, move || {
        markdown_editor(value)
            .autofocus()
            .on_paste_image(move |i| inner.borrow_mut().push((i.width, i.height)))
    });
    let paste = |h: &mut Harness| {
        h.press_char("v", action());
        h.pump();
    };
    deltaui::clipboard::write_image(
        deltaui::clipboard::ClipboardImage::new(2, 1, vec![0; 8]).unwrap(),
    );
    paste(&mut h);
    assert_eq!(*seen.borrow(), [(2, 1)]);
    assert_eq!(value.get_untracked(), "Hello");

    // Text goes first: what is copied from documents often comes with a picture of itself.
    deltaui::clipboard::write_text(" world");
    paste(&mut h);
    assert_eq!(seen.borrow().len(), 1);
    assert_eq!(value.get_untracked(), "Hello world");
}
