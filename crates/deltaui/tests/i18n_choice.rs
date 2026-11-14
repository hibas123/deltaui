//! `i18n::init_with_user_choice`.

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn the_choice_switches_and_is_remembered() {
    let mut choice = None;
    let mut h = Harness::with_size(300, 100, || {
        let c = i18n::init_with_user_choice(
            &[("en", "hello = Hello"), ("de", "hello = Hallo")],
            "test.language",
        );
        choice = Some(c);
        text(t("hello"))
    });
    let choice = choice.unwrap();
    // `auto` follows the system, whatever it is: one of the two catalogs is shown.
    assert!(h.find_text("Hello").is_some() || h.find_text("Hallo").is_some());
    choice.set("de".into());
    h.pump();
    assert!(h.find_text("Hallo").is_some());
    choice.set("en".into());
    h.pump();
    assert!(h.find_text("Hello").is_some());
}
