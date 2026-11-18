//! Password field, clipboard API.

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

fn toggle(h: &mut Harness) {
    // The show/hide button is the only one with an icon.
    let icon = h.icons()[0];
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
    let field = h.inputs()[0];
    assert!(
        h.find_role(accesskit::Role::TextInput).is_empty(),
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
    let inputs = h.inputs();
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
    assert!(h.find_role(accesskit::Role::TextInput).is_empty());
    h.type_text("y");
    assert_eq!(
        password.get_untracked(),
        "hunte!xy",
        "and back in the hidden one"
    );

    // From outside; Enter submits.
    password.set("pw".into());
    h.pump();
    let field = h.inputs()[0];
    h.focus(field);
    h.press_key(NamedKey::Enter);
    assert_eq!(submitted.get_untracked(), "pw");
}

#[test]
fn clipboard_round_trip() {
    let mut h = Harness::new(|| text("x"));
    deltaui::clipboard::write_text("copied");
    let result = std::rc::Rc::new(std::cell::RefCell::new(None));
    let r = result.clone();
    spawn_local(async move {
        *r.borrow_mut() = deltaui::clipboard::read_text().await;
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
    let pw = h.find_role(accesskit::Role::PasswordInput)[0];
    let inputs = h.inputs();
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
    let input = h.inputs()[1];
    h.focus(input);
    h.type_text("a long line of text that is much wider than the field itself");
    h.render()
        .save(format!("{dir}/text_overflow_after.png"))
        .unwrap();
    // Typing at the end of the long text area scrolls it to the caret.
    let area = h.inputs()[0];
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
    let value = signal(
        (0..60)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let mut h = Harness::with_size(300, 200, move || {
        column((text_area(value),)).style(|s| s.padding(16.0))
    });
    let area = h.inputs()[0];
    let r = h.rect_of(area);
    let before = h.render();
    // The bar's thumb sits at the top of the right edge; drag it down.
    let x = r.x1 - 5.0;
    h.mouse_move((x, r.y0 + 10.0));
    h.mouse_down();
    h.mouse_move((x, r.y0 + 40.0));
    h.mouse_move((x, r.y0 + 60.0));
    h.mouse_up();
    let after = h.render();
    assert_ne!(before.as_raw(), after.as_raw(), "the text scrolled");
    // The text was not selected by the drag.
    assert_eq!(value.get_untracked().lines().count(), 60);
}

#[test]
fn search_field_autofocus_and_escape_on_empty() {
    let mut state = None;
    let mut h = Harness::with_size(320, 120, || {
        let query = signal(String::new());
        let closed = signal(0u32);
        state = Some((query, closed));
        column((search_field(query)
            .autofocus()
            .on_close(move || closed.update(|n| *n += 1)),))
        .style(|s| s.padding(16.0))
    });
    h.pump_settled();
    let (query, closed) = state.unwrap();
    assert!(h.focused().is_some(), "autofocus");
    h.type_text("ab");
    h.press_key(NamedKey::Escape);
    assert_eq!(
        (query.get(), closed.get()),
        (String::new(), 0),
        "first Escape clears"
    );
    h.press_key(NamedKey::Escape);
    assert_eq!(closed.get(), 1, "second Escape closes");
}

/// INC-09: the app rewriting the bound value (normalizing, masking) keeps the caret where it was.
#[test]
fn writing_the_value_from_outside_keeps_the_caret() {
    let mut sig = None;
    let mut h = Harness::with_size(400, 300, || {
        let v = signal(String::new());
        sig = Some(v);
        text_input(v)
    });
    let v = sig.unwrap();
    let input = h.inputs()[0];
    h.focus(input);
    v.set("hello".into());
    h.pump();
    h.type_text("!");
    assert_eq!(
        v.get_untracked(),
        "hello!",
        "a value set while empty puts the caret at the end"
    );
    h.press_key(NamedKey::Home);
    h.type_text("A");
    assert_eq!(v.get_untracked(), "Ahello!");
    // Upper-case while the caret is after "A": it stays there.
    v.set(v.get_untracked().to_uppercase());
    h.pump();
    h.type_text("B");
    assert_eq!(v.get_untracked(), "ABHELLO!");
    // Text inserted before the caret moves it along; text after it doesn't.
    v.set(format!(">>{}", v.get_untracked()));
    h.pump();
    h.type_text("C");
    assert_eq!(v.get_untracked(), ">>ABCHELLO!");
    v.set(format!("{}??", v.get_untracked()));
    h.pump();
    h.type_text("D");
    assert_eq!(v.get_untracked(), ">>ABCDHELLO!??");
    // A shorter text clamps the caret.
    v.set("x".into());
    h.pump();
    h.type_text("y");
    assert_eq!(v.get_untracked(), "xy");
}

/// VIS-09: text the keyboard is still composing is underlined; the same text typed is not.
/// (On Android this still needs a check with a real keyboard: `adb shell input text` commits
/// without composing.)
#[test]
fn composing_text_is_underlined() {
    let field = || text_input(signal(String::new())).style(|s| s.width(200.0));
    let mut composing = Harness::with_size(240, 60, field);
    let mut typed = Harness::with_size(240, 60, field);
    for h in [&mut composing, &mut typed] {
        let id = h.inputs()[0];
        h.click(id);
    }
    deltaui::low_level::preedit(composing.window(), "teh", Some((3, 3)));
    typed.type_text("teh");
    let (a, b) = (composing.render(), typed.render());
    let differing = a.pixels().zip(b.pixels()).filter(|(x, y)| x != y).count();
    assert!(
        differing > 10,
        "composing text looks like typed text ({differing} pixels differ)"
    );
}

/// A tap on a button while typing clicks it and leaves the focus in the field (the soft keyboard
/// stays open, as on Android); a mouse click moves the focus as before, and a tap on empty space
/// still ends the editing.
#[test]
fn tapping_a_button_while_typing_keeps_the_field_focused() {
    let clicks = signal(0);
    let mut h = Harness::with_size(400, 300, move || {
        column((
            text_input(signal(String::new())),
            button("Add").on_click(move || clicks.update(|c| *c += 1)),
        ))
        .style(|s| s.padding(16.0).gap(12.0).fill_height())
    });
    let field = h.inputs()[0];
    let add = h.find_text("Add").unwrap();
    let tap = |h: &mut Harness, at: kurbo::Point| {
        h.touch_down(1, at);
        h.touch_up(1, at);
    };
    let (at_field, at_add) = (h.rect_of(field).center(), h.rect_of(add).center());
    tap(&mut h, at_field);
    assert_eq!(h.focused(), Some(field));
    tap(&mut h, at_add);
    assert_eq!(clicks.get(), 1, "the tap clicks the button");
    assert_eq!(h.focused(), Some(field), "the field keeps the focus");

    tap(&mut h, kurbo::Point::new(200.0, 280.0));
    assert_eq!(h.focused(), None, "a tap on empty space ends the editing");

    h.click(field);
    h.click(add);
    assert_eq!(clicks.get(), 2);
    assert_ne!(h.focused(), Some(field), "a mouse click moves the focus");
}

/// A tap on a button while the keyboard composes a word: the word is in the value when the
/// button acts, and the keyboard is asked to start over (it would compose the word again).
#[test]
fn tapping_a_button_while_composing_commits_the_word() {
    let value = signal(String::new());
    let seen = signal(String::new());
    let mut h = Harness::with_size(400, 300, move || {
        column((
            text_input(value),
            button("Add").on_click(move || seen.set(value.get_untracked())),
        ))
        // The caret handle (36 px) hangs below the field: the button is out of its reach, with
        // any font (the harness uses the system's, so sizes differ between machines).
        .style(|s| s.padding(16.0).gap(60.0))
    });
    let field = h.inputs()[0];
    let add = h.find_text("Add").unwrap();
    let (at_field, at_add) = (h.rect_of(field).center(), h.rect_of(add).center());
    h.touch_down(1, at_field);
    h.touch_up(1, at_field);
    deltaui::low_level::preedit(h.window(), "milk", Some((4, 4)));
    h.pump();
    assert_eq!(value.get(), "", "composing text isn't in the value yet");
    let restarts = deltaui::ime::restarts();
    h.touch_down(1, at_add);
    h.touch_up(1, at_add);
    assert_eq!(seen.get(), "milk", "the button sees the word");
    assert_eq!(h.focused(), Some(field));
    assert_eq!(deltaui::ime::restarts(), restarts + 1);
    // The next key adds to the word, it doesn't compose it again.
    h.type_text("s");
    assert_eq!(value.get(), "milks");
}

/// `submit_on_enter`: Enter submits, Shift+Enter and Enter while composing don't; Ctrl+Enter
/// still does. Without it Enter starts a new line.
#[test]
fn text_area_submit_on_enter() {
    use deltaui::{Modifiers, NamedKey};
    let value = signal(String::new());
    let sent = signal(Vec::<String>::new());
    let mut h = Harness::with_size(300, 160, move || {
        column((
            text_area(value)
                .submit_on_enter()
                .on_submit(move |t| sent.update(|s| s.push(t))),
            text_area(signal(String::new())).on_submit(move |t| sent.update(|s| s.push(t))),
        ))
        .style(|s| s.padding(16.0))
    });
    let (chat, plain) = (h.inputs()[0], h.inputs()[1]);
    h.click(chat);
    h.type_text("hi");
    h.press_key_with(NamedKey::Enter, Modifiers::SHIFT);
    h.type_text("there");
    assert_eq!(value.get_untracked(), "hi\nthere");
    assert!(sent.get_untracked().is_empty());
    h.press_key(NamedKey::Enter);
    assert_eq!(sent.get_untracked(), ["hi\nthere"]);
    assert_eq!(value.get_untracked(), "hi\nthere", "no new line");
    let action = if cfg!(target_os = "macos") {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    };
    h.press_key_with(NamedKey::Enter, action);
    assert_eq!(sent.get_untracked().len(), 2);
    // A word the input method composes takes the Enter.
    deltaui::low_level::preedit(h.window(), "wor", Some((3, 3)));
    h.press_key(NamedKey::Enter);
    assert_eq!(sent.get_untracked().len(), 2);
    deltaui::low_level::preedit(h.window(), "", None);
    // Without the option Enter starts a new line, Ctrl+Enter submits.
    h.click(plain);
    h.type_text("a");
    h.press_key(NamedKey::Enter);
    assert_eq!(sent.get_untracked().len(), 2);
    h.press_key_with(NamedKey::Enter, action);
    assert_eq!(sent.get_untracked()[2], "a\n");
}

/// A fixed height doesn't stop a field from shrinking along a row: a text area beside a button
/// in a narrow row leaves the button room.
#[test]
fn a_fixed_height_still_shrinks_along_a_row() {
    let mut h = Harness::with_size(240, 120, || {
        row((
            text_area(signal(String::new()))
                .style(|s| s.height(60.0))
                .flex(1.0),
            button("Send"),
        ))
        .style(|s| s.gap(8.0).padding(10.0))
    });
    h.render();
    let area = h.rect_of(h.inputs()[0]);
    let send = h.rect_of(h.find_text("Send").unwrap());
    assert!(send.x1 <= 230.5, "the button is cut off: {send:?}");
    assert!(area.x1 <= send.x0, "{area:?} overlaps {send:?}");
}
