//! Inputs take a `Binding<T>`: a signal, a lens into a larger value, or a getter and a setter
//! (API-05).

use deltaui::prelude::*;
use deltaui::testing::Harness;

#[derive(Clone, PartialEq)]
struct Item {
    name: String,
    done: bool,
}

#[test]
fn inputs_edit_a_field_of_a_struct() {
    let item = signal(Item {
        name: "milk".into(),
        done: false,
    });
    let mut h = Harness::with_size(300, 200, move || {
        column((
            text_input(item.lens(|i| i.name.clone(), |i, v| i.name = v)),
            checkbox(item.lens(|i| i.done, |i, v| i.done = v), "Done"),
        ))
    });
    h.pump_settled();
    let field = h.inputs()[0];
    h.focus(field);
    h.type_text("!");
    assert_eq!(item.with_untracked(|i| i.name.clone()), "milk!");

    let done = h.find_text("Done").unwrap();
    h.click(done);
    assert!(item.with_untracked(|i| i.done));

    // Changes from elsewhere show in the inputs.
    item.update(|i| i.name = "bread".into());
    h.pump_settled();
    assert_eq!(h.input_text(field), "bread");
}

#[test]
fn a_number_edited_as_text() {
    let count = signal(3_i32);
    let mut h = Harness::with_size(300, 100, move || {
        text_input(Binding::new(
            move || count.get().to_string(),
            move |t: String| {
                if let Ok(n) = t.trim().parse() {
                    count.set(n)
                }
            },
        ))
    });
    h.pump_settled();
    let field = h.inputs()[0];
    h.focus(field);
    h.type_text("4");
    assert_eq!(count.get_untracked(), 34);
}
