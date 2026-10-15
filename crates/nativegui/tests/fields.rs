//! Password field, clipboard API.

use nativegui::prelude::*;
use nativegui::raw::PasswordWidget;
use nativegui::testing::Harness;

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

fn toggle(h: &mut Harness) {
    // The show/hide button is the only one with an icon.
    let icon = h.find_all::<nativegui::raw::IconWidget>()[0];
    h.click(icon);
}

#[test]
fn password_field_edits_masks_and_reveals() {
    let mut state = None;
    let mut h = Harness::with_size(320, 120, || {
        let password = signal(String::new());
        let submitted = signal(String::new());
        state = Some((password, submitted));
        column((password_input(password)
            .placeholder("Password")
            .on_submit(move |p| submitted.set(p)),))
        .style(|s| s.padding(16.0).width(280.0))
    });
    let (password, submitted) = state.unwrap();
    snapshot(&mut h, "password_empty");
    let field = h.find_all::<PasswordWidget>()[0];
    assert!(
        h.find_all::<masonry::widgets::TextInput>().is_empty(),
        "no plain text field"
    );
    h.focus(field);
    h.type_text("secret");
    assert_eq!(password.get_untracked(), "secret");
    snapshot(&mut h, "password_masked");

    // Editing in the middle, backspace and delete at the caret.
    h.press_key(NamedKey::ArrowLeft);
    h.press_key(NamedKey::ArrowLeft);
    h.type_text("XY");
    assert_eq!(password.get_untracked(), "secrXYet");
    h.press_key(NamedKey::Backspace);
    assert_eq!(password.get_untracked(), "secrXet");
    h.press_key(NamedKey::Delete);
    assert_eq!(password.get_untracked(), "secrXt");
    h.press_key(NamedKey::Home);
    h.press_key(NamedKey::Delete);
    assert_eq!(password.get_untracked(), "ecrXt");
    // Select all and type replaces.
    h.press_char("a", Modifiers::CONTROL);
    h.type_text("hunter2");
    assert_eq!(password.get_untracked(), "hunter2");
    // Shift+arrows select; typing replaces the selection.
    h.press_key(NamedKey::End);
    for _ in 0..2 {
        h.press_key_with(NamedKey::ArrowLeft, Modifiers::SHIFT);
    }
    h.type_text("!");
    assert_eq!(password.get_untracked(), "hunte!");

    // Reveal shows a normal text field with the password; hiding brings the dots back.
    toggle(&mut h);
    let inputs = h.find_all::<masonry::widgets::TextInput>();
    assert_eq!(inputs.len(), 1);
    assert_eq!(h.input_text(inputs[0]), "hunte!");
    assert!(h.focused().is_some(), "the revealed field has the focus");
    h.type_text("x");
    assert_eq!(
        password.get_untracked(),
        "hunte!x",
        "typing continues in the revealed field"
    );
    snapshot(&mut h, "password_revealed");
    toggle(&mut h);
    assert!(h.find_all::<masonry::widgets::TextInput>().is_empty());
    h.type_text("y");
    assert_eq!(
        password.get_untracked(),
        "hunte!xy",
        "and back in the hidden one"
    );

    // From outside; Enter submits.
    password.set("pw".into());
    h.pump();
    let field = h.find_all::<PasswordWidget>()[0];
    h.focus(field);
    h.press_key(NamedKey::Enter);
    assert_eq!(submitted.get_untracked(), "pw");
}

#[test]
fn clipboard_round_trip() {
    let mut h = Harness::new(|| text("x"));
    nativegui::clipboard::write_text("copied");
    let result = std::rc::Rc::new(std::cell::RefCell::new(None));
    let r = result.clone();
    spawn_local(async move {
        *r.borrow_mut() = nativegui::clipboard::read_text().await;
    });
    h.pump();
    assert_eq!(result.borrow().as_deref(), Some("copied"));
}

#[test]
fn clicking_inputs_focuses_them() {
    let mut h = Harness::with_size(400, 200, || {
        column((
            password_input(signal(String::new())),
            search_field(signal(String::new())),
            text_input(signal(String::new())),
        ))
        .style(|s| s.padding(16.0).gap(12.0))
    });
    let pw = h.find_all::<nativegui::raw::PasswordWidget>()[0];
    let inputs = h.find_all::<masonry::widgets::TextInput>();
    for id in inputs {
        h.click(id);
        assert!(
            h.focused().is_some(),
            "text input {id:?} takes focus on click"
        );
    }
    h.click(pw);
    assert_eq!(h.focused(), Some(pw), "password");
}

#[test]
fn long_text_scrolls_inside_the_fields() {
    let long = "The quick brown fox jumps over the lazy dog. ".repeat(8);
    let mut h = Harness::with_size(420, 300, || {
        let a = signal(long.clone());
        let b = signal(String::new());
        column((
            text_area(a).style(|s| s.size(300.0, 80.0)),
            text_input(b).style(|s| s.width(160.0)),
            text("below"),
        ))
        .style(|s| s.padding(16.0).gap(12.0))
    });
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render()
        .save(format!("{dir}/text_overflow_before.png"))
        .unwrap();
    // Typing into the single-line field far past its width keeps the caret visible.
    let input = h.find_all::<masonry::widgets::TextInput>()[1];
    h.focus(input);
    h.type_text("a long line of text that is much wider than the field itself");
    h.render()
        .save(format!("{dir}/text_overflow_after.png"))
        .unwrap();
    // Typing at the end of the long text area scrolls it to the caret.
    let area = h.find_all::<masonry::widgets::TextInput>()[0];
    h.focus(area);
    h.press_key_with(NamedKey::End, Modifiers::CONTROL);
    h.type_text(" THE END");
    h.render().save(format!("{dir}/text_area_end.png")).unwrap();
    // Nothing is painted below the text area into the next widgets.
    let below = h.find_text("below").unwrap();
    assert!(h.widget(below).ctx().window_transform().translation().y > 100.0);
}

#[test]
fn text_area_scroll_bar_can_be_dragged() {
    use masonry::widgets::{ScrollBar, TextArea};
    let long = "The quick brown fox jumps over the lazy dog. ".repeat(8);
    let mut h = Harness::with_size(420, 200, || {
        column((text_area(signal(long.clone())).style(|s| s.size(300.0, 80.0)),))
            .style(|s| s.padding(16.0))
    });
    let area = h.find_all::<TextArea<true>>()[0];
    let top = |h: &Harness| h.widget(area).ctx().window_transform().translation().y;
    let start = top(&h);
    // Scroll to the end by typing there: the bar's thumb moves to the bottom.
    let input = h.find_all::<masonry::widgets::TextInput>()[0];
    h.focus(input);
    h.press_key_with(NamedKey::End, Modifiers::CONTROL);
    assert!(top(&h) < start - 20.0, "scrolled down");
    let bar = h
        .find_all::<ScrollBar>()
        .into_iter()
        .find(|id| !h.widget(*id).ctx().is_stashed())
        .expect("the scroll bar is shown");
    let rect = {
        let w = h.widget(bar);
        w.ctx()
            .window_transform()
            .transform_rect_bbox(w.ctx().border_box())
    };
    // Grab the thumb (at the bottom) and drag it to the top.
    h.drag(
        (rect.center().x, rect.y1 - 12.0),
        (rect.center().x, rect.y0 - 20.0),
        8,
    );
    assert!(
        (top(&h) - start).abs() < 2.0,
        "back at the top: {} vs {start}",
        top(&h)
    );
}
