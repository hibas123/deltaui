//! The accessibility tree and the actions a screen reader sends.

use accesskit::{Action, ActionRequest, Role, TreeId};
use deltaui::prelude::*;
use deltaui::testing::Harness;

#[test]
fn buttons_are_named_and_can_be_clicked() {
    let count = signal(0);
    let mut h = Harness::new(move || {
        column((
            button("Add").on_click(move || count.update(|c| *c += 1)),
            text(move || format!("count {}", count.get())),
            checkbox(signal(true), "Agree"),
        ))
    });
    let tree = h.accessibility_tree();
    let named = |role: Role, name: &str| {
        tree.nodes
            .iter()
            .find(|(_, n)| n.role() == role && n.label() == Some(name))
            .map(|(id, _)| *id)
    };
    let add = named(Role::Button, "Add").expect("button named from its text");
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.role() == Role::Label && n.value() == Some("count 0"))
    );
    assert!(named(Role::CheckBox, "Agree").is_some(), "checkbox");
    assert_eq!(
        tree.tree.as_ref().unwrap().root,
        tree.nodes.last().unwrap().0
    );

    h.accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: add,
        data: None,
    });
    assert!(
        h.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| n.value() == Some("count 1"))
    );
}

#[test]
fn names_come_from_accessible_name_and_labels_and_decoration_is_left_out() {
    let on = signal(false);
    let h = Harness::new(move || {
        column((
            switch(on).accessible_name("Dark mode"),
            row(labelled(text("Volume"), slider(signal(0.5), 0.0..=1.0))),
            text(""),
        ))
    });
    let tree = h.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Dark mode")),
        "switch named"
    );
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.role() == Role::Slider && n.label() == Some("Volume")),
        "slider named by its label"
    );
    assert!(
        !tree
            .nodes
            .iter()
            .any(|(_, n)| n.role() == Role::Label && n.value() == Some("")),
        "no empty texts"
    );
}

/// INC-05: a screen reader's (or automation's) "set value" replaces the text of a field.
#[test]
fn set_value_replaces_the_text_of_a_field() {
    use accesskit::{ActionData, NodeId as AkId};
    for password in [false, true] {
        let mut sig = None;
        let mut h = Harness::with_size(400, 300, || {
            let v = signal("abc".to_string());
            sig = Some(v);
            if password {
                password_input(v).into_any()
            } else {
                text_input(v).into_any()
            }
        });
        let v = sig.unwrap();
        let input = h.inputs()[0];
        h.accessibility_action(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: AkId(u64::from(input)),
            data: Some(ActionData::Value("xyz".into())),
        });
        assert_eq!(v.get_untracked(), "xyz", "password field: {password}");
        // The caret is at the end of the new text.
        h.type_text("!");
        assert_eq!(v.get_untracked(), "xyz!", "password field: {password}");
    }
}
