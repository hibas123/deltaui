//! MIS-14: the key/value editor and money formatting.

use deltaui::key_value_editor;
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn rows_are_edited_added_and_removed() {
    let rows = signal(pairs(&[("Host", "example.org")]));
    let mut h = Harness::with_size(500, 400, move || {
        key_value_editor(rows)
            .headers("Name", "Value")
            .key_placeholder("Name")
    });
    assert!(h.find_text("Name").is_some(), "header");
    let inputs = h.inputs();
    assert_eq!(inputs.len(), 2);
    // Typing into the value lands in the signal, and the field stays the same node.
    h.click(inputs[1]);
    h.press_key(NamedKey::End);
    h.type_text(".com");
    assert_eq!(rows.get_untracked(), pairs(&[("Host", "example.org.com")]));
    assert_eq!(h.inputs()[1], inputs[1], "not rebuilt");
    assert_eq!(h.focused(), Some(inputs[1]), "focus kept");
    // Add a row, fill its key.
    h.click_text("Add");
    assert_eq!(rows.get_untracked().len(), 2);
    let key = h.inputs()[2];
    h.click(key);
    h.type_text("Port");
    assert_eq!(rows.get_untracked()[1], ("Port".to_string(), String::new()));
    // Remove the first.
    let remove = h.find_label("Remove").unwrap();
    h.click(remove);
    assert_eq!(rows.get_untracked(), pairs(&[("Port", "")]));
    assert_eq!(h.inputs().len(), 2);
}

#[test]
fn rows_set_from_outside_are_shown() {
    let rows = signal(pairs(&[("a", "1")]));
    let mut h = Harness::with_size(500, 400, move || key_value_editor(rows));
    rows.set(pairs(&[("b", "2"), ("c", "3")]));
    h.pump();
    assert_eq!(h.inputs().len(), 4);
    assert_eq!(h.input_text(h.inputs()[2]), "c");
}

#[test]
fn keys_from_a_list_keep_an_unknown_one() {
    let rows = signal(pairs(&[("OID 1.2.3", "x")]));
    let mut h = Harness::with_size(500, 400, move || {
        key_value_editor(rows).keys(&["DNS", "IP"])
    });
    assert!(
        h.find_text("OID 1.2.3").is_some(),
        "the row's own key is shown"
    );
    h.click_text("Add");
    assert_eq!(
        rows.get_untracked()[1].0,
        "DNS",
        "a new row starts with the first key"
    );
}
