//! The terminal widget: lines, submitting commands, palette defaults.

use next_core::prelude::*;
use next_core::testing::Harness;

#[test]
fn shows_lines_and_submits_commands() {
    let lines = signal(vec![
        TerminalLine::input("ls"),
        TerminalLine::output("a.txt"),
    ]);
    let submitted = signal(Vec::<String>::new());
    let mut h = Harness::new(move || {
        terminal(move || lines.get())
            .title("bash")
            .on_submit(move |c| submitted.update(|s| s.push(c)))
    });
    h.run_script("input:0;type:echo hi;enter");
    assert_eq!(submitted.get_untracked(), vec!["echo hi".to_string()]);
    // A blank command is not submitted.
    h.run_script("enter");
    assert_eq!(submitted.get_untracked().len(), 1);
}

#[test]
fn palette_falls_back_to_the_theme_and_cybercore_is_green() {
    let dark = Theme::dark().terminal_palette();
    assert_eq!(dark.border, Theme::dark().border);
    assert_eq!(dark.prompt, Theme::dark().accent);
    let cyber = Theme::cybercore().terminal_palette();
    assert_ne!(cyber.border, Theme::cybercore().border);
    assert_eq!(cyber.error, Theme::cybercore().danger);
}

#[test]
fn a_capped_log_shows_its_new_lines() {
    let lines = signal(vec![
        TerminalLine::output("one"),
        TerminalLine::output("two"),
    ]);
    let mut h = Harness::new(move || terminal(move || lines.get()));
    // A log that keeps its last two lines: the oldest goes, a new one comes.
    lines.update(|l| {
        l.remove(0);
        l.push(TerminalLine::output("three"));
    });
    h.pump();
    assert!(h.find_text("one").is_none());
    assert!(h.find_text("two").is_some());
    assert!(h.find_text("three").is_some());
    // Changed text in place shows too, and repeated lines each get their own row.
    lines.set(vec![
        TerminalLine::output("same"),
        TerminalLine::output("same"),
    ]);
    h.pump();
    let root = h.layer_roots()[0];
    assert_eq!(h.texts(root).iter().filter(|t| *t == "same").count(), 2);
}
