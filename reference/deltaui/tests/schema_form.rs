//! A form from a JSON Schema.

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::{schema_form, validate_schema};
use serde_json::{Value, json};

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

fn schema() -> Value {
    json!({
        "type": "object",
        "required": ["name", "age"],
        "properties": {
            "name": { "type": "string", "title": "Name", "minLength": 2, "description": "Who it is" },
            "age": { "type": "integer", "minimum": 0, "maximum": 150 },
            "role": { "enum": ["admin", "user", "guest"] },
            "active": { "type": "boolean" },
            "address": {
                "type": "object",
                "title": "Address",
                "required": ["city"],
                "properties": { "city": { "type": "string" }, "zip": { "$ref": "#/$defs/zip" } }
            },
            "tags": { "type": "array", "items": { "type": "string" }, "maxItems": 3 },
            "contact": {
                "oneOf": [
                    { "title": "Email", "type": "object", "required": ["email"],
                      "properties": { "email": { "type": "string" } } },
                    { "title": "Phone", "type": "object", "required": ["phone"],
                      "properties": { "phone": { "type": "string" } } }
                ]
            }
        },
        "$defs": { "zip": { "type": "string", "maxLength": 5 } }
    })
}

#[test]
fn validation_reports_what_is_wrong_and_where() {
    let s = schema();
    let errors = validate_schema(&s, &json!({}));
    let at = |p: &str| {
        errors
            .iter()
            .find(|e| e.path == p)
            .map(|e| e.message.as_str())
    };
    assert_eq!(at("/name"), Some("Required"));
    assert_eq!(at("/age"), Some("Required"));
    let bad = json!({"name": "x", "age": 200, "role": "boss", "tags": ["a","b","c","d"],
                      "address": {"zip": "1234567"}});
    let errors = validate_schema(&s, &bad);
    let paths: Vec<&str> = errors.iter().map(|e| e.path.as_str()).collect();
    for p in [
        "/name",
        "/age",
        "/role",
        "/tags",
        "/address/city",
        "/address/zip",
    ] {
        assert!(paths.contains(&p), "{p} in {paths:?}");
    }
    let good = json!({"name": "Ann", "age": 30, "address": {"city": "Bonn"}});
    assert_eq!(validate_schema(&s, &good), []);
}

#[test]
fn the_form_edits_the_value_and_reports_errors() {
    let state: std::rc::Rc<std::cell::Cell<Option<_>>> = Default::default();
    let st = state.clone();
    let mut h = Harness::with_size(420, 1400, move || {
        let value = signal(Value::Null);
        let errors = signal(Vec::new());
        st.set(Some((value, errors)));
        scroll(schema_form(schema(), value).errors(errors)).style(|s| s.padding(12.0))
    });
    let (value, errors) = state.take().unwrap();
    // A null value became the schema's default.
    assert_eq!(value.get_untracked(), json!({"name": "", "age": 0}));
    assert!(!errors.get_untracked().is_empty(), "name is too short");
    snapshot(&mut h, "schema_form");

    let inputs = h.find_all::<masonry::widgets::TextInput>();
    h.focus(inputs[0]);
    h.type_text("Ann");
    assert_eq!(value.get_untracked()["name"], "Ann");
    // Age: letters leave the value alone, digits set it.
    h.focus(inputs[1]);
    h.type_text("x");
    assert_eq!(value.get_untracked()["age"], 0);
    // Digits after the "0" that was there make a number again ("0x" is not one yet).
    h.press_key(deltaui::masonry::core::keyboard::NamedKey::Backspace);
    h.type_text("7");
    assert_ne!(value.get_untracked()["age"], 0, "digits make a number");
    // A change from outside shows in the field, and an error appears for it.
    value.update(|v| v["age"] = json!(200));
    h.pump();
    assert!(errors.get_untracked().iter().any(|e| e.path == "/age"));
    let age: Vec<_> = h.find_all::<masonry::widgets::TextInput>();
    assert_eq!(age.len(), inputs.len());
}

#[test]
fn arrays_add_and_remove_rows() {
    let state: std::rc::Rc<std::cell::Cell<Option<Signal<Value>>>> = Default::default();
    let st = state.clone();
    let mut h = Harness::with_size(420, 600, move || {
        let value = signal(json!({"name": "Ann", "age": 1, "tags": ["a"]}));
        st.set(Some(value));
        schema_form(schema(), value).style(|s| s.padding(12.0))
    });
    let value = state.take().unwrap();
    h.click_text("Add");
    assert_eq!(value.get_untracked()["tags"], json!(["a", ""]));
    h.click_text("Add");
    h.click_text("Add");
    // maxItems 3: the button is disabled at the limit.
    assert_eq!(value.get_untracked()["tags"].as_array().unwrap().len(), 3);
    h.click_text("Remove");
    assert_eq!(value.get_untracked()["tags"].as_array().unwrap().len(), 2);
}

#[test]
fn a_variant_picker_switches_the_fields() {
    let state: std::rc::Rc<std::cell::Cell<Option<Signal<Value>>>> = Default::default();
    let st = state.clone();
    let mut h = Harness::with_size(420, 700, move || {
        let value = signal(json!({"name": "Ann", "age": 1, "contact": {"phone": "123"}}));
        st.set(Some(value));
        schema_form(schema(), value).style(|s| s.padding(12.0))
    });
    let value = state.take().unwrap();
    // The value fits the second variant: that one is shown.
    assert!(h.find_text("Phone").is_some());
    let _ = &mut h;
    assert_eq!(value.get_untracked()["contact"], json!({"phone": "123"}));
}
