//! The terminal widget: lines, submitting commands, palette defaults.

use deltaui::prelude::*;
use deltaui::testing::Harness;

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
