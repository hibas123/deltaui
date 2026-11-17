//! Accessibility: what a screen reader reads of each widget, live.

use super::*;
use deltaui::NodeRef;
use deltaui::accesskit::{Action, Node};
use deltaui::low_level::accessibility_node;

pub fn accessibility() -> impl View {
    let volume = signal(0.4);
    let seats = signal(2u32);
    let notes = signal(String::from("Two lines:\nmove the caret"));
    let password = signal(String::from("hunter2"));
    let on = signal(true);
    page(
        "Accessibility",
        "Every widget tells screen readers what it is, what it's called, its value and what can \
         be done with it (AccessKit on the desktop and Android, an ARIA mirror on the web). Under \
         each one: what a screen reader gets right now. Try the keyboard, too: Tab moves the \
         focus, arrows change values.",
        column((
            inspected(
                "A slider: a number, its range and its step; screen readers step it.",
                row(labelled(
                    text("Volume"),
                    slider(volume, 0.0..=1.0).step(0.1),
                ))
                .style(|s| s.gap(10.0)),
            ),
            inspected(
                "A number input: like a slider, as a spin button.",
                row(labelled(text("Seats"), number_input(seats, 1..=8))).style(|s| s.gap(10.0)),
            ),
            inspected(
                "A text area: its text, and the caret and selection, which a screen reader can \
                 move.",
                text_area(notes)
                    .accessible_name("Notes")
                    .style(|s| s.width(cap(320.0)).height(64.0)),
            ),
            inspected(
                "A password field: the text stays hidden.",
                password_input(password)
                    .accessible_name("Password")
                    .style(|s| s.width(cap(240.0))),
            ),
            inspected(
                "A switch, named by accessible_name.",
                switch(on).accessible_name("Notifications"),
            ),
            inspected(
                "A progress bar: its fraction, read only.",
                progress(move || Some(volume.get())).style(|s| s.width(cap(240.0))),
            ),
            live_regions(),
        ))
        .style(|s| s.gap(14.0).fill_width()),
    )
}

/// A widget with what a screen reader reads of it.
fn inspected<V: View>(note: &'static str, view: V) -> impl View {
    let target = NodeRef::new();
    let reads = signal(String::new());
    {
        let target = target.clone();
        let read = move || {
            let now = target
                .id()
                .and_then(deepest_named)
                .map(|n| describe(&n))
                .unwrap_or_default();
            reads.set_if_changed(now);
        };
        // Once it is mounted, then on and on: the tree isn't reactive: a look four times a second is plenty for a demo.
        timeout(Duration::ZERO, read.clone());
        interval(Duration::from_millis(250), read);
    }
    card(
        column((
            text(note).wrap().style(|s| s.color(theme().text_muted)),
            row(view.node_ref(&target)),
            text(move || reads.get())
                .wrap()
                .mono()
                .font_small()
                .style(|s| {
                    let t = theme();
                    s.padding_xy(8.0, 6.0)
                        .background(t.control)
                        .rounded()
                        .fill_width()
                }),
        ))
        .style(|s| s.gap(8.0)),
    )
}

/// The first node at or below `id` that is a control (not a container or a label).
fn deepest_named(id: deltaui::NodeId) -> Option<Node> {
    use deltaui::accesskit::Role;
    let node = accessibility_node(id)?;
    let plain = matches!(
        node.role(),
        Role::GenericContainer | Role::Group | Role::Label
    ) && node.label().is_none();
    if !plain {
        return Some(node);
    }
    let children = deltaui::low_level::with_tree(|t| t.children(id).to_vec());
    children.into_iter().find_map(deepest_named)
}

fn describe(n: &Node) -> String {
    let mut parts = vec![format!("{:?}", n.role())];
    if let Some(l) = n.label() {
        parts.push(format!("name “{l}”"));
    }
    if let Some(v) = n.numeric_value() {
        let range = match (n.min_numeric_value(), n.max_numeric_value()) {
            (Some(lo), Some(hi)) => format!(" of {lo}–{hi}"),
            _ => String::new(),
        };
        let step = n
            .numeric_value_step()
            .map(|s| format!(", step {s}"))
            .unwrap_or_default();
        parts.push(format!(
            "value {}{range}{step}",
            (v * 1000.0).round() / 1000.0
        ));
    } else if let Some(v) = n.value() {
        parts.push(format!("value “{}”", v.replace('\n', "⏎")));
    }
    if let Some(t) = n.toggled() {
        parts.push(format!("{t:?}").to_lowercase());
    }
    if n.text_selection().is_some() {
        parts.push("caret".into());
    }
    let actions: Vec<String> = [
        Action::Click,
        Action::Focus,
        Action::Increment,
        Action::Decrement,
        Action::SetValue,
        Action::SetTextSelection,
    ]
    .into_iter()
    .filter(|a| n.supports_action(*a))
    .map(|a| format!("{a:?}"))
    .collect();
    if !actions.is_empty() {
        parts.push(format!("actions: {}", actions.join(", ")));
    }
    parts.join(" · ")
}

/// Toasts and field errors are announced when they appear.
fn live_regions() -> impl View {
    let name = signal(String::new());
    let form = Form::new();
    card(
        column((
            text("Live regions: toasts and the error under a field are read out when they appear, without moving the focus.")
                .wrap()
                .style(|s| s.color(theme().text_muted)),
            field("Name", text_input(name)).validate(&form, move || {
                if name.get().trim().is_empty() {
                    Err("Please enter a name".to_string())
                } else {
                    Ok(())
                }
            }),
            wrap((
                button("Check").on_click(move || {
                    form.submit();
                }),
                button("Toast").on_click(|| deltaui::toast("Saved — a screen reader reads this")),
            ))
            .gap(8.0),
        ))
        .style(|s| s.gap(10.0).width(cap(420.0))),
    )
}
