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

// --- MIS-10: a test per widget family: role, name, value and actions.

fn node_where(
    tree: &accesskit::TreeUpdate,
    f: impl Fn(&accesskit::Node) -> bool,
) -> (accesskit::NodeId, accesskit::Node) {
    tree.nodes
        .iter()
        .find(|(_, n)| f(n))
        .map(|(id, n)| (*id, n.clone()))
        .expect("node")
}

fn act(
    h: &mut Harness,
    node: accesskit::NodeId,
    action: Action,
    data: Option<accesskit::ActionData>,
) {
    h.accessibility_action(ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: node,
        data,
    });
}

#[test]
fn a_slider_has_a_number_a_range_and_steps() {
    let v = signal(0.5);
    let mut h = Harness::new(move || row(labelled(text("Volume"), slider(v, 0.0..=1.0).step(0.1))));
    let (id, n) = node_where(&h.accessibility_tree(), |n| n.role() == Role::Slider);
    assert_eq!(n.label(), Some("Volume"));
    assert_eq!(n.numeric_value(), Some(0.5));
    assert_eq!(
        (n.min_numeric_value(), n.max_numeric_value()),
        (Some(0.0), Some(1.0))
    );
    assert_eq!(n.numeric_value_step(), Some(0.1));
    for a in [
        Action::Increment,
        Action::Decrement,
        Action::SetValue,
        Action::Focus,
    ] {
        assert!(n.supports_action(a), "{a:?}");
    }
    act(&mut h, id, Action::Increment, None);
    assert!((v.get_untracked() - 0.6).abs() < 1e-9);
    act(&mut h, id, Action::Decrement, None);
    act(&mut h, id, Action::Decrement, None);
    assert!((v.get_untracked() - 0.4).abs() < 1e-9);
    act(
        &mut h,
        id,
        Action::SetValue,
        Some(accesskit::ActionData::NumericValue(2.0)),
    );
    assert_eq!(v.get_untracked(), 1.0, "clamped");
    let (_, n) = node_where(&h.accessibility_tree(), |n| n.role() == Role::Slider);
    assert_eq!(n.numeric_value(), Some(1.0), "follows the value");
}

#[test]
fn a_range_slider_and_a_number_input_step_too() {
    let (low, high, seats) = (signal(20.0), signal(80.0), signal(3u32));
    let mut h = Harness::new(move || {
        column((
            range_slider(low, high, 0.0..=100.0).step(5.0),
            row(labelled(text("Seats"), number_input(seats, 1..=5))),
        ))
    });
    let tree = h.accessibility_tree();
    let (range, n) = node_where(&tree, |n| n.role() == Role::Slider);
    assert_eq!(n.numeric_value(), Some(20.0));
    assert_eq!(n.numeric_value_step(), Some(5.0));
    let (spin, n) = node_where(&tree, |n| n.role() == Role::SpinButton);
    assert_eq!(n.numeric_value(), Some(3.0));
    assert_eq!(
        n.label(),
        Some("Seats"),
        "the field takes the widget's name"
    );
    assert_eq!(
        (n.min_numeric_value(), n.max_numeric_value()),
        (Some(1.0), Some(5.0))
    );
    act(&mut h, range, Action::Increment, None);
    assert_eq!(low.get_untracked(), 25.0);
    act(&mut h, spin, Action::Increment, None);
    act(&mut h, spin, Action::Increment, None);
    act(&mut h, spin, Action::Increment, None);
    assert_eq!(seats.get_untracked(), 5, "stops at the maximum");
    act(
        &mut h,
        spin,
        Action::SetValue,
        Some(accesskit::ActionData::NumericValue(2.0)),
    );
    assert_eq!(seats.get_untracked(), 2);
}

#[test]
fn a_progress_bar_reads_its_fraction() {
    let h = Harness::new(|| progress(Some(0.25)));
    let (_, n) = node_where(&h.accessibility_tree(), |n| {
        n.role() == Role::ProgressIndicator
    });
    assert_eq!(n.numeric_value(), Some(0.25));
    assert_eq!(n.max_numeric_value(), Some(1.0));
    assert!(!n.supports_action(Action::Increment), "read only");
}

#[test]
fn a_text_field_has_its_text_caret_and_selection() {
    use accesskit::{ActionData, TextPosition, TextSelection};
    let v = signal("hello\nworld".to_string());
    let mut h = Harness::with_size(400, 300, move || text_area(v).accessible_name("Notes"));
    let field = h.inputs()[0];
    h.click(field);
    let tree = h.accessibility_tree();
    let (id, n) = node_where(&tree, |n| n.role() == Role::MultilineTextInput);
    assert_eq!(n.label(), Some("Notes"));
    assert_eq!(n.value(), Some("hello\nworld"));
    assert!(n.supports_action(Action::SetTextSelection));
    assert!(n.supports_action(Action::SetValue));
    // One run per line, in order.
    let runs: Vec<_> = n
        .children()
        .iter()
        .filter_map(|c| tree.nodes.iter().find(|(i, _)| i == c))
        .filter(|(_, r)| r.role() == Role::TextRun)
        .map(|(i, r)| (*i, r.value().unwrap().to_string()))
        .collect();
    assert_eq!(
        runs.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        ["hello\n", "world"]
    );
    // The selection points into the runs; a screen reader moves it.
    let sel = n.text_selection().expect("selection");
    assert!(runs.iter().any(|r| r.0 == sel.focus.node));
    let at = |run: usize, character_index: usize| TextPosition {
        node: runs[run].0,
        character_index,
    };
    act(
        &mut h,
        id,
        Action::SetTextSelection,
        Some(ActionData::SetTextSelection(TextSelection {
            anchor: at(1, 0),
            focus: at(1, 3),
        })),
    );
    let (_, n) = node_where(&h.accessibility_tree(), |n| {
        n.role() == Role::MultilineTextInput
    });
    assert_eq!(n.text_selection().unwrap().focus, at(1, 3));
    // Typing replaces the selected "wor".
    h.type_text("W");
    assert_eq!(v.get_untracked(), "hello\nWld");
}

#[test]
fn a_password_field_shows_no_text() {
    let v = signal("secret".to_string());
    let h = Harness::with_size(400, 300, move || password_input(v));
    let tree = h.accessibility_tree();
    let (_, n) = node_where(&tree, |n| n.role() == Role::PasswordInput);
    assert!(!n.value().unwrap_or_default().contains("secret"));
    assert!(
        !tree
            .nodes
            .iter()
            .any(|(_, n)| n.value().is_some_and(|v| v.contains("secret"))),
        "not in a run either"
    );
}

#[test]
fn toasts_and_field_errors_are_announced() {
    use accesskit::Live;
    let name = signal(String::new());
    let mut h = Harness::with_size(400, 400, move || {
        let form = Form::new();
        let f = form;
        column((
            field("Name", text_input(name)).validate(&form, move || {
                if name.get().is_empty() {
                    Err("Required".to_string())
                } else {
                    Ok(())
                }
            }),
            button("Save").on_click(move || {
                f.submit();
                deltaui::toast("Saved");
            }),
        ))
    });
    h.click_text("Save");
    let tree = h.accessibility_tree();
    let live = |text: &str| {
        tree.nodes
            .iter()
            .any(|(_, n)| n.live() == Some(Live::Polite) && n.value() == Some(text))
            || tree.nodes.iter().any(|(_, n)| {
                n.live() == Some(Live::Polite)
                    && n.children().iter().any(|c| {
                        tree.nodes
                            .iter()
                            .any(|(i, m)| i == c && format!("{m:?}").contains(text))
                    })
            })
    };
    assert!(live("Required"), "field error");
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.role() == Role::Status && n.live() == Some(Live::Polite)),
        "toast region"
    );
}
