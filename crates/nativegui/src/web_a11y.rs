//! Accessibility on the web: mirrors Masonry's AccessKit tree into hidden DOM elements
//! with ARIA roles and labels, so screen readers can read and operate the canvas app.
//!
//! - Every AccessKit node becomes a `<div>` with `role`/`aria-*` attributes, nested like
//!   the AccessKit tree, inside a visually hidden container.
//! - Keyboard focus stays on the hidden text field; the focused node is announced through
//!   `aria-activedescendant`.
//! - A click on a mirrored element (e.g. a screen reader activating a button) is forwarded
//!   to Masonry as an AccessKit `Click` action.

use std::collections::{HashMap, HashSet};

use masonry::accesskit::{Node, NodeId, Role, Toggled, TreeUpdate};
use wasm_bindgen::JsCast;
use web_sys::{Document, HtmlElement};

const ID_PREFIX: &str = "ng-a11y-";

pub(crate) struct A11yMirror {
    document: Document,
    container: HtmlElement,
    nodes: HashMap<NodeId, (Node, HtmlElement)>,
    root: Option<NodeId>,
}

fn element_id(id: NodeId) -> String {
    format!("{ID_PREFIX}{}", id.0)
}

/// Parses the AccessKit node id from a mirrored element's DOM id.
pub(crate) fn node_id_of(element_id: &str) -> Option<NodeId> {
    element_id
        .strip_prefix(ID_PREFIX)?
        .parse::<u64>()
        .ok()
        .map(NodeId)
}

fn aria_role(role: Role) -> Option<&'static str> {
    Some(match role {
        Role::Button | Role::DisclosureTriangle => "button",
        Role::CheckBox => "checkbox",
        Role::RadioButton => "radio",
        Role::RadioGroup => "radiogroup",
        Role::TextInput | Role::MultilineTextInput | Role::SearchInput => "textbox",
        Role::Slider => "slider",
        Role::SpinButton => "spinbutton",
        Role::ProgressIndicator => "progressbar",
        Role::ComboBox => "combobox",
        Role::Switch => "switch",
        Role::Dialog => "dialog",
        Role::AlertDialog => "alertdialog",
        Role::Alert => "alert",
        Role::Image | Role::Canvas => "img",
        Role::List => "list",
        Role::ListItem => "listitem",
        Role::ListBox => "listbox",
        Role::ListBoxOption => "option",
        Role::Tab => "tab",
        Role::TabList => "tablist",
        Role::TabPanel => "tabpanel",
        Role::Heading => "heading",
        Role::Link => "link",
        Role::Group => "group",
        Role::Menu => "menu",
        Role::MenuItem => "menuitem",
        Role::Tooltip => "tooltip",
        Role::Splitter => "separator",
        Role::Grid => "grid",
        Role::Window => "application",
        _ => return None,
    })
}

impl A11yMirror {
    pub(crate) fn new(document: &Document, parent: &HtmlElement) -> Option<Self> {
        let container: HtmlElement = document.create_element("div").ok()?.unchecked_into();
        // Visually hidden, but readable by assistive technology.
        container
            .set_attribute(
                "style",
                "position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%);\
                 white-space:nowrap;left:0;top:0;",
            )
            .ok()?;
        parent.append_child(&container).ok()?;
        Some(Self {
            document: document.clone(),
            container,
            nodes: HashMap::new(),
            root: None,
        })
    }

    pub(crate) fn container(&self) -> &HtmlElement {
        &self.container
    }

    /// Applies an incremental AccessKit update and returns the DOM id of the focused node.
    pub(crate) fn update(&mut self, update: TreeUpdate) -> String {
        if let Some(tree) = &update.tree {
            self.root = Some(tree.root);
        }
        let changed: Vec<NodeId> = update.nodes.iter().map(|(id, _)| *id).collect();
        for (id, node) in update.nodes {
            let element = match self.nodes.remove(&id) {
                Some((_, element)) => element,
                None => {
                    let element: HtmlElement = self
                        .document
                        .create_element("div")
                        .unwrap()
                        .unchecked_into();
                    element.set_id(&element_id(id));
                    element
                }
            };
            apply_attributes(&element, &node);
            self.nodes.insert(id, (node, element));
        }
        // Re-parent children of every changed node (appendChild moves existing elements).
        for id in &changed {
            let Some((node, element)) = self.nodes.get(id) else {
                continue;
            };
            let children: Vec<NodeId> = node.children().to_vec();
            let element = element.clone();
            for child in children {
                if let Some((_, child_element)) = self.nodes.get(&child) {
                    let _ = element.append_child(child_element);
                }
            }
        }
        if let Some(root) = self.root
            && let Some((_, element)) = self.nodes.get(&root)
            && element.parent_element().is_none()
        {
            let _ = self.container.append_child(element);
        }
        self.remove_unreachable();
        element_id(update.focus)
    }

    /// Drops nodes that are no longer reachable from the root.
    fn remove_unreachable(&mut self) {
        let Some(root) = self.root else { return };
        let mut reachable = HashSet::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if reachable.insert(id)
                && let Some((node, _)) = self.nodes.get(&id)
            {
                stack.extend(node.children().iter().copied());
            }
        }
        self.nodes.retain(|id, (_, element)| {
            let keep = reachable.contains(id);
            if !keep {
                element.remove();
            }
            keep
        });
    }
}

fn apply_attributes(element: &HtmlElement, node: &Node) {
    let set = |name: &str, value: Option<String>| match value {
        Some(value) => {
            let _ = element.set_attribute(name, &value);
        }
        None => {
            let _ = element.remove_attribute(name);
        }
    };
    let role = node.role();
    set("role", aria_role(role).map(str::to_owned));
    let is_text = matches!(role, Role::Label | Role::Paragraph | Role::TextRun);
    let label = node.label().map(str::to_owned);
    let value = node.value().map(str::to_owned);
    if is_text {
        // Plain text: expose it as content so it is read in document order.
        let text = label.or(value.clone()).unwrap_or_default();
        if element.text_content().as_deref() != Some(text.as_str())
            && element.child_element_count() == 0
        {
            element.set_text_content(Some(&text));
        }
        set("aria-label", None);
    } else {
        set("aria-label", label.or_else(|| value.clone()));
    }
    if matches!(
        role,
        Role::TextInput | Role::MultilineTextInput | Role::SearchInput
    ) {
        set("aria-valuetext", value);
        set("aria-placeholder", node.placeholder().map(str::to_owned));
        set(
            "aria-multiline",
            matches!(role, Role::MultilineTextInput).then(|| "true".into()),
        );
    }
    set(
        "aria-checked",
        node.toggled().map(|t| match t {
            Toggled::True => "true".into(),
            Toggled::False => "false".into(),
            Toggled::Mixed => "mixed".into(),
        }),
    );
    set("aria-disabled", node.is_disabled().then(|| "true".into()));
    set("aria-hidden", node.is_hidden().then(|| "true".into()));
    set("aria-expanded", node.is_expanded().map(|e| e.to_string()));
    set("aria-selected", node.is_selected().map(|s| s.to_string()));
    set("aria-valuenow", node.numeric_value().map(|v| v.to_string()));
    set(
        "aria-valuemin",
        node.min_numeric_value().map(|v| v.to_string()),
    );
    set(
        "aria-valuemax",
        node.max_numeric_value().map(|v| v.to_string()),
    );
    set("aria-description", node.description().map(str::to_owned));
    set("aria-modal", (role == Role::Dialog).then(|| "true".into()));
}
