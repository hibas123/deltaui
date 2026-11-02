//! App-wide keyboard shortcuts.

use next_core::prelude::*;
use next_core::testing::Harness;

#[test]
fn shortcuts_fire_unless_a_widget_handles_the_key() {
    let mut s = None;
    let mut h = Harness::new(|| {
        let saved = signal(0);
        let escaped = signal(0);
        let letter = signal(0);
        let draft = signal(String::new());
        s = Some((saved, escaped, letter, draft));
        on_shortcut(Shortcut::cmd_or_ctrl("s"), move || {
            saved.update(|n| *n += 1)
        });
        on_shortcut(Shortcut::key(NamedKey::Escape), move || {
            escaped.update(|n| *n += 1)
        });
        on_shortcut(Shortcut::key("k"), move || letter.update(|n| *n += 1));
        column((text_input(draft), button("Focus me")))
    });
    let (saved, escaped, letter, draft) = s.unwrap();
    let primary = if cfg!(target_os = "macos") {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    };

    // Nothing focused: keys go to the root.
    h.press_char("s", primary);
    h.press_key(NamedKey::Escape);
    h.press_char("k", Modifiers::empty());
    assert_eq!(
        (
            saved.get_untracked(),
            escaped.get_untracked(),
            letter.get_untracked()
        ),
        (1, 1, 1)
    );

    // A focused button doesn't handle Ctrl+S, so it bubbles up.
    h.click_text("Focus me");
    h.press_char("S", primary);
    assert_eq!(saved.get_untracked(), 2);

    // While typing, plain letters go into the text field, not to shortcuts.
    h.run_script("input:0;type:kayak");
    assert_eq!(draft.get_untracked(), "kayak");
    assert_eq!(letter.get_untracked(), 1);
}

#[test]
fn shortcuts_are_removed_with_their_component() {
    let mut s = None;
    let mut h = Harness::new(|| {
        let enabled = signal(true);
        let hits = signal(0);
        s = Some((enabled, hits));
        show(
            move || enabled.get(),
            move || {
                on_shortcut(Shortcut::key("x"), move || hits.update(|n| *n += 1));
                text("shortcut active")
            },
        )
    });
    let (enabled, hits) = s.unwrap();
    h.press_char("x", Modifiers::empty());
    enabled.set(false);
    h.pump();
    h.press_char("x", Modifiers::empty());
    assert_eq!(hits.get_untracked(), 1);
}
