//! Dropdowns on the Inputs page: open, pick, close.

use deltaui::testing::Harness;

#[test]
fn select_opens_and_picks_an_option() {
    let mut h = Harness::with_size(980, 900, gallery::app);
    h.click_text("Inputs");
    assert!(h.find_text("Germany").is_some());
    assert!(h.find_text("Japan").is_none(), "closed");
    h.click_text("Germany");
    assert!(h.find_text("Japan").is_some(), "the list is open");
    h.click_text("Japan");
    h.animate(32);
    assert!(h.find_text("Brazil").is_none(), "closed after picking");
    assert!(h.find_text("Japan").is_some(), "Japan is the value now");
}

#[test]
fn language_select_in_the_sidebar_switches_the_language() {
    let mut h = Harness::with_size(980, 900, gallery::app);
    h.click_text("English");
    assert!(h.find_text("Deutsch").is_some(), "the list is open");
    h.click_text("Deutsch");
    h.animate(32);
    assert!(h.find_text("Zähler").is_some(), "German");
}

#[test]
fn language_select_in_the_drawer_on_a_phone() {
    let mut h = Harness::with_size(400, 800, gallery::app);
    let menu = h.find_label("Menu").expect("the menu button");
    h.click(menu);
    h.animate(300);
    h.click_text("English");
    assert!(h.find_text("Deutsch").is_some(), "the list is open");
    h.click_text("Deutsch");
    h.animate(32);
    assert!(h.find_text("Zähler").is_some(), "German");
}
