//! Accessibility on the web: mirrors the AccessKit tree into hidden DOM elements
//! with ARIA roles and labels, so screen readers can read and operate the canvas app.
//!
//! - Every AccessKit node becomes a `<div>` with `role`/`aria-*` attributes, nested like
//!   the AccessKit tree, inside a visually hidden container.
//! - Keyboard focus stays on the hidden text field; the focused node is announced through
//!   `aria-activedescendant`.
//! - A click on a mirrored element (e.g. a screen reader activating a button) is forwarded
//!   to the app as an AccessKit `Click` action.

use std::collections::{HashMap, HashSet};

use accesskit::{Node, NodeId, Role, Toggled, TreeUpdate};
use wasm_bindgen::JsCast;
use web_sys::{Document, HtmlElement};

const ID_PREFIX: &str = "ng-a11y-";
const ENABLE_ID: &str = "ng-a11y-enable";

pub(crate) struct A11yMirror {
    document: Document,
    container: HtmlElement,
    nodes: HashMap<NodeId, Mirrored>,
    root: Option<NodeId>,
}

/// One mirrored node: its element plus what was last written to the DOM, so updates only
/// touch what changed (the tree update re-sends nodes often, e.g. for every scroll frame).
struct Mirrored {
    element: HtmlElement,
    attrs: Attrs,
    children: Vec<NodeId>,
}

/// The DOM-relevant part of an AccessKit node.
#[derive(Default, PartialEq)]
struct Attrs {
    attributes: Vec<(&'static str, Option<String>)>,
    text: Option<String>,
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
        Role::MenuBar => "menubar",
        Role::MenuItem => "menuitem",
        Role::MenuItemCheckBox => "menuitemcheckbox",
        Role::MenuItemRadio => "menuitemradio",
        Role::Table => "table",
        Role::Row => "row",
        Role::Cell => "cell",
        Role::ColumnHeader => "columnheader",
        Role::Tree => "tree",
        Role::TreeItem => "treeitem",
        Role::Status => "status",
        Role::Log => "log",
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
        // Browsers don't reveal whether assistive technology is running, so the (costly) mirror
        // stays off until something asks for it: a screen reader or keyboard user reaching this
        // button. It sits first in the container, so it is the first thing they meet.
        let enable: HtmlElement = document.create_element("button").ok()?.unchecked_into();
        enable.set_id(ENABLE_ID);
        enable.set_text_content(Some("Enable accessibility"));
        container.append_child(&enable).ok()?;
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

    /// Whether `element_id` is the placeholder button that switches the mirror on.
    pub(crate) fn is_enable_button(element_id: &str) -> bool {
        element_id == ENABLE_ID
    }

    /// Drops the placeholder button once the mirror is live.
    pub(crate) fn remove_enable_button(&self) {
        if let Some(button) = self.document.get_element_by_id(ENABLE_ID) {
            button.remove();
        }
    }

    /// Applies an incremental AccessKit update and returns the DOM id of the focused node.
    pub(crate) fn update(&mut self, update: TreeUpdate) -> String {
        if let Some(tree) = &update.tree {
            self.root = Some(tree.root);
        }
        let mut structure_changed = false;
        let mut reorder = Vec::new();
        for (id, node) in update.nodes {
            let attrs = attrs_of(&node);
            let children = node.children().to_vec();
            match self.nodes.get_mut(&id) {
                Some(mirrored) => {
                    if mirrored.attrs != attrs {
                        apply_attrs(&mirrored.element, &mirrored.attrs, &attrs);
                        mirrored.attrs = attrs;
                    }
                    if mirrored.children != children {
                        let old = std::mem::replace(&mut mirrored.children, children);
                        reorder.push((id, old));
                    }
                }
                None => {
                    let Ok(element) = self.document.create_element("div") else {
                        tracing::warn!("failed to create accessibility mirror element");
                        continue;
                    };
                    let element: HtmlElement = element.unchecked_into();
                    element.set_id(&element_id(id));
                    apply_attrs(&element, &Attrs::default(), &attrs);
                    self.nodes.insert(
                        id,
                        Mirrored {
                            element,
                            attrs,
                            children,
                        },
                    );
                    reorder.push((id, Vec::new()));
                }
            }
        }
        // Put children in place, moving only those that aren't already where they belong.
        for (id, old) in reorder {
            structure_changed = true;
            let Some(parent) = self.nodes.get(&id) else {
                continue;
            };
            let element: &web_sys::Element = parent.element.as_ref();
            // Detach children that are gone, so the ones that stay keep their positions
            // (e.g. rows scrolling out of a virtual list). Only if they still sit in this
            // parent: one that moved elsewhere may already have been re-attached there.
            let wanted: HashSet<NodeId> = parent.children.iter().copied().collect();
            for gone in old.iter().filter(|c| !wanted.contains(c)) {
                if let Some(child) = self.nodes.get(gone)
                    && child.element.parent_element().as_ref() == Some(element)
                {
                    child.element.remove();
                }
            }
            // Walk the live children once instead of indexing into `children` (each
            // `children().item(i)` allocates a fresh HTMLCollection wrapper).
            let mut cursor = element.first_element_child();
            for child in &parent.children {
                let Some(child) = self.nodes.get(child) else {
                    continue;
                };
                let child: &web_sys::Element = child.element.as_ref();
                if cursor.as_ref() == Some(child) {
                    cursor = child.next_element_sibling();
                } else {
                    let _ = element.insert_before(child, cursor.as_ref().map(|c| c.as_ref()));
                }
            }
        }
        if let Some(root) = self.root
            && let Some(mirrored) = self.nodes.get(&root)
            && mirrored.element.parent_element().is_none()
        {
            let _ = self.container.append_child(&mirrored.element);
        }
        if structure_changed {
            self.remove_unreachable();
        }
        element_id(update.focus)
    }

    /// Drops nodes that are no longer reachable from the root.
    fn remove_unreachable(&mut self) {
        let Some(root) = self.root else { return };
        let mut reachable = HashSet::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if reachable.insert(id)
                && let Some(mirrored) = self.nodes.get(&id)
            {
                stack.extend(mirrored.children.iter().copied());
            }
        }
        self.nodes.retain(|id, mirrored| {
            let keep = reachable.contains(id);
            if !keep {
                mirrored.element.remove();
            }
            keep
        });
    }
}

fn attrs_of(node: &Node) -> Attrs {
    let role = node.role();
    let mut attributes: Vec<(&'static str, Option<String>)> = Vec::with_capacity(16);
    attributes.push(("role", aria_role(role).map(str::to_owned)));
    // A field's lines (for native caret tracking) would repeat its value here.
    let is_text = matches!(role, Role::Label | Role::Paragraph);
    let label = node.label().map(str::to_owned);
    let value = node.value().map(str::to_owned);
    let mut text = None;
    if is_text {
        // Plain text: exposed as content so it is read in document order.
        text = Some(label.or(value.clone()).unwrap_or_default());
        attributes.push(("aria-label", None));
    } else {
        attributes.push(("aria-label", label.or_else(|| value.clone())));
    }
    let is_input = matches!(
        role,
        Role::TextInput | Role::MultilineTextInput | Role::SearchInput
    );
    attributes.push(("aria-valuetext", if is_input { value } else { None }));
    attributes.push((
        "aria-placeholder",
        if is_input {
            node.placeholder().map(str::to_owned)
        } else {
            None
        },
    ));
    attributes.push((
        "aria-multiline",
        (role == Role::MultilineTextInput).then(|| "true".into()),
    ));
    attributes.push((
        "aria-checked",
        node.toggled().map(|t| match t {
            Toggled::True => "true".into(),
            Toggled::False => "false".into(),
            Toggled::Mixed => "mixed".into(),
        }),
    ));
    attributes.push(("aria-disabled", node.is_disabled().then(|| "true".into())));
    attributes.push((
        "aria-hidden",
        (node.is_hidden() || role == Role::TextRun).then(|| "true".into()),
    ));

    attributes.push(("aria-expanded", node.is_expanded().map(|e| e.to_string())));
    attributes.push(("aria-selected", node.is_selected().map(|s| s.to_string())));
    attributes.push(("aria-valuenow", node.numeric_value().map(|v| v.to_string())));
    attributes.push((
        "aria-valuemin",
        node.min_numeric_value().map(|v| v.to_string()),
    ));
    attributes.push((
        "aria-valuemax",
        node.max_numeric_value().map(|v| v.to_string()),
    ));
    attributes.push(("aria-description", node.description().map(str::to_owned)));
    attributes.push(("aria-level", node.level().map(|l| l.to_string())));
    attributes.push((
        "aria-live",
        node.live().map(|live| match live {
            accesskit::Live::Off => "off".into(),
            accesskit::Live::Polite => "polite".into(),
            accesskit::Live::Assertive => "assertive".into(),
        }),
    ));
    attributes.push(("aria-haspopup", node.has_popup().map(|_| "menu".into())));
    attributes.push(("aria-modal", (role == Role::Dialog).then(|| "true".into())));
    Attrs { attributes, text }
}

/// Writes only the attributes (and text) that differ between `old` and `new`.
fn apply_attrs(element: &HtmlElement, old: &Attrs, new: &Attrs) {
    for (i, (name, value)) in new.attributes.iter().enumerate() {
        let previous = old.attributes.get(i).map(|(_, v)| v);
        if previous == Some(value) || (previous.is_none() && value.is_none()) {
            continue;
        }
        match value {
            Some(value) => {
                let _ = element.set_attribute(name, value);
            }
            None => {
                let _ = element.remove_attribute(name);
            }
        }
    }
    if new.text != old.text
        && let Some(text) = &new.text
        && element.child_element_count() == 0
    {
        element.set_text_content(Some(text));
    }
}
