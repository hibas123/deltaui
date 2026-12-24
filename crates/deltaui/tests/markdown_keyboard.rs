//! The on-screen keyboard a Markdown editor asks for.
#![cfg(all(feature = "testing", feature = "markdown-editor"))]

use deltaui::ime::keyboard_at_caret;
use deltaui::prelude::*;
use deltaui::testing::Harness;

const PROSE: Option<(Capitalize, bool)> = Some((Capitalize::Sentences, true));
const CODE: Option<(Capitalize, bool)> = Some((Capitalize::None, false));

fn setup(text: &str) -> (Harness, MarkdownHandle) {
    let value = signal(text.to_string());
    let handle = MarkdownHandle::new();
    let inner = handle.clone();
    let mut h = Harness::with_size(400, 300, move || markdown_editor(value).handle(&inner));
    handle.focus();
    h.pump_settled();
    (h, handle)
}

#[test]
fn code_is_neither_capitalized_nor_corrected() {
    let text = "---\ntags: a\n---\nSome text\n```mermaid\ngraph TD\n\n```\nMore `code`";
    let (h, handle) = setup(text);
    let field = h.focused().unwrap();
    for (at, keyboard) in [
        ("tags", CODE),
        ("Some", PROSE),
        ("```mermaid", CODE),
        ("graph", CODE),
        ("\n```\nMore", CODE),
        ("```\nMore", PROSE),
        ("More", PROSE),
    ] {
        let place = text.find(at).unwrap();
        handle.select(place..place);
        assert_eq!(keyboard_at_caret(field), keyboard, "at {at:?}");
    }
}

#[test]
fn typing_a_block_changes_the_keyboard() {
    let (mut h, _) = setup("");
    let field = h.focused().unwrap();
    assert_eq!(keyboard_at_caret(field), PROSE);
    h.type_text("``");
    assert_eq!(keyboard_at_caret(field), PROSE);
    h.type_text("`");
    assert_eq!(keyboard_at_caret(field), CODE);
    h.type_text("rust\nlet a;\n");
    assert_eq!(keyboard_at_caret(field), CODE);
    h.type_text("```");
    assert_eq!(keyboard_at_caret(field), PROSE);
    h.type_text("\n");
    assert_eq!(keyboard_at_caret(field), PROSE);
}
