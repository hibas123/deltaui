//! The "Languages" page and the sidebar's language picker.

use nativegui::testing::Harness;

#[test]
fn switching_the_language_translates_the_gallery() {
    nativegui::i18n::set_locale("en");
    let mut h = Harness::with_size(980, 800, gallery::app);
    h.click_text("Languages");
    assert!(h.find_text("Hello, Ada!").is_some());
    assert!(h.find_text("You have 1 file.").is_some());

    // The sidebar's dropdown shows the language names.
    h.click_text("English");
    h.click_text("Deutsch");
    assert_eq!(nativegui::i18n::locale(), "de");
    assert!(h.find_text("Hallo, Ada!").is_some());
    assert!(
        h.find_text("Sprachen").is_some(),
        "page title and sidebar entry"
    );
    assert!(h.find_text("Zähler").is_some());
    if let Ok(dir) = std::env::var("SNAPSHOT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        h.render().save(format!("{dir}/languages_de.png")).unwrap();
    }
    nativegui::i18n::set_locale("en");
}
