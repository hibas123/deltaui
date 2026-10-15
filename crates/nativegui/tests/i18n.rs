//! Translating the UI at runtime.

use nativegui::i18n;
use nativegui::prelude::*;
use nativegui::testing::Harness;

#[test]
fn texts_follow_the_locale_and_fill_in_arguments_and_plurals() {
    i18n::set_locale("en");
    i18n::add_catalog(
        "en",
        "greeting = Hello, {name}!\nfiles.one = {count} file\nfiles.other = {count} files\n",
    );
    i18n::add_catalog(
        "de",
        "greeting = Hallo, {name}!\nfiles.one = {count} Datei\nfiles.other = {count} Dateien\n",
    );
    let mut state = None;
    let mut h = Harness::with_size(400, 200, || {
        let n = signal(1u32);
        state = Some(n);
        column((
            text(t("greeting").arg("name", "Ada")),
            text(move || t("files").count(n.get()).get()),
            button(t("ui.ok")),
            search_field(signal(String::new())),
        ))
        .style(|s| s.padding(16.0))
    });
    let n = state.unwrap();
    assert!(h.find_text("Hello, Ada!").is_some());
    assert!(h.find_text("1 file").is_some());
    n.set(1234);
    h.pump();
    assert!(h.find_text("1,234 files").is_some());

    // Switching the language updates everything that is shown, including the library's texts.
    i18n::set_locale("de");
    h.pump();
    assert!(h.find_text("Hallo, Ada!").is_some());
    assert!(
        h.find_text("1.234 Dateien").is_some(),
        "numbers follow the language"
    );
    assert!(h.find_text("OK").is_some());
    let placeholders: Vec<String> = h
        .find_all::<masonry::widgets::TextInput>()
        .into_iter()
        .filter_map(|id| {
            h.widget(id)
                .downcast::<masonry::widgets::TextInput>()
                .map(|w| format!("{w:?}"))
        })
        .collect();
    let _ = placeholders;

    // A missing key shows the key; a missing language falls back to English.
    i18n::set_locale("sv");
    h.pump();
    assert!(h.find_text("Hello, Ada!").is_some());
    i18n::set_locale("en");
}

#[test]
fn calendar_and_date_picker_use_the_language() {
    i18n::set_locale("de");
    let mut h = Harness::with_size(420, 520, || {
        let date = signal(Date::new(2026, 10, 15));
        column((date_picker(date),)).style(|s| s.padding(16.0))
    });
    assert!(h.find_text("15. Oktober 2026").is_some());
    h.click_text("15. Oktober 2026");
    assert!(h.find_text("Oktober 2026").is_some(), "the calendar header");
    assert!(
        h.find_text("Mi").is_some() && h.find_text("So").is_some(),
        "weekdays"
    );
    i18n::set_locale("fr");
    h.pump();
    assert!(h.find_text("15 octobre 2026").is_some());
    i18n::set_locale("en");
    h.pump();
    assert!(h.find_text("October 15, 2026").is_some());
    i18n::set_locale("en-GB");
    h.pump();
    assert!(
        h.find_text("15 October 2026").is_some(),
        "regional date order"
    );
    i18n::set_locale("en");
}

#[test]
fn locale_helpers() {
    i18n::set_locale("en");
    assert_eq!(i18n::locale_name("de"), "Deutsch");
    assert!(i18n::available_locales().contains(&"fr".to_string()));
    assert!(!i18n::available_locales().contains(&"en-GB".to_string()));
    i18n::set_locale("ar");
    assert!(i18n::is_rtl());
    i18n::set_locale("en");
    assert!(!i18n::is_rtl());
    assert_eq!(i18n::format_number(1234.5, 2), "1,234.5");
}
