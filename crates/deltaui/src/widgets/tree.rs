//! A tree view: nested items that expand and collapse, virtualized like a list, with
//! selection, keyboard navigation and context menus.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # #[derive(Clone, PartialEq, Eq, Hash, Debug)] struct Entry { name: String, is_dir: bool }
//! # fn list_children(dir: &Entry) -> Vec<Entry> { vec![] }
//! # fn main() { let _ = {
//! # let root_dir = Entry { name: "/".into(), is_dir: true };
//! # let selected = signal(None::<Entry>);
//! # let open = |e: Entry| {};
//! tree(
//!     move || vec![root_dir.clone()],
//!     move |dir: &Entry| list_children(dir),
//!     |entry: &Entry| text(entry.name.clone()),
//! )
//! .has_children(|entry| entry.is_dir)
//! .selection(selected)
//! .on_activate(move |entry| open(entry))
//! # }; }
//! ```

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::hash::Hash;
use std::pin::Pin;
use std::rc::Rc;

use accesskit::Role;
use deltaui_reactive::{Effect, Memo, Owner, Signal, spawn_in};
use kurbo::Point;

use crate::control::dynamic;
use crate::theme::theme;
use crate::view::{AnyView, Element, View, ViewExt};
use crate::widgets::menu::{Menu, MenuAnchor, menu_layer};
use crate::widgets::rows::{MultiSelect, RowNav, action_modifier, nav_target};
use crate::widgets::{
    Icon, InteractAction, InteractFlags, InteractState, NavKey, empty, icon, interact, row, text,
    virtual_list_ctl,
};

/// Indentation per level.
const INDENT: f64 = 16.0;

/// A tree of items: `roots` are the top level, `children` lists an item's children and
/// `label` builds an item's row content. Items identify themselves by value (`Eq + Hash`),
/// e.g. a path or an id. Children are only asked for when an item is expanded.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # use std::path::{Path, PathBuf};
/// # fn list_dir(dir: &Path) -> Vec<PathBuf> { vec![] }
/// # fn main() { let _ = {
/// # let root = PathBuf::from("/");
/// # let selected = signal(None::<PathBuf>);
/// ui! {
///     tree(
///         move || vec![root.clone()],
///         |dir: &PathBuf| list_dir(dir),
///         |path: &PathBuf| text(path.display().to_string()),
///         selection: selected,
///     )
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # use std::path::{Path, PathBuf};
/// # fn list_dir(dir: &Path) -> Vec<PathBuf> { vec![] }
/// # fn main() { let _ = {
/// # let root = PathBuf::from("/");
/// # let selected = signal(None::<PathBuf>);
/// tree(
///     move || vec![root.clone()],
///     |dir: &PathBuf| list_dir(dir),
///     |path: &PathBuf| text(path.display().to_string()),
/// )
/// .selection(selected)
/// # }; }
/// ```
pub fn tree<T, V>(
    roots: impl Fn() -> Vec<T> + 'static,
    children: impl Fn(&T) -> Vec<T> + 'static,
    label: impl Fn(&T) -> V + 'static,
) -> TreeView<T>
where
    T: Clone + Eq + Hash + 'static,
    V: View,
{
    TreeView {
        mods: Default::default(),
        roots: Rc::new(roots),
        children: Rc::new(children),
        label: Rc::new(move |item| label(item).into_any()),
        has_children: None,
        expanded: None,
        selection: None,
        multi: None,
        on_activate: None,
        row_menu: None,
        loader: None,
    }
}

/// A tree whose children are fetched asynchronously, the first time an item is expanded: `load`
/// returns a future with the item's children. Until it finishes the item shows a "Loading…" row
/// with a spinner; the result is kept, so collapsing and expanding again doesn't fetch again.
/// Items are expandable until their (loaded) children turn out to be empty; give
/// [`has_children`](TreeView::has_children) when you know better beforehand.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Clone, PartialEq, Eq, Hash, Debug)] struct Entry { name: String, is_dir: bool }
/// # mod api { pub async fn list(dir: &super::Entry) -> Vec<super::Entry> { vec![] } }
/// # fn main() { let _ = {
/// # let root = Entry { name: "/".into(), is_dir: true };
/// tree_async(
///     move || vec![root.clone()],
///     |dir: &Entry| { let dir = dir.clone(); async move { api::list(&dir).await } },
///     |entry: &Entry| text(entry.name.clone()),
/// )
/// # }; }
/// ```
///
/// Items expanded from outside (the `expanded` signal) load as well. The fetch is owned by
/// the tree: it is cancelled when the tree goes away.
pub fn tree_async<T, V, F>(
    roots: impl Fn() -> Vec<T> + 'static,
    load: impl Fn(&T) -> F + 'static,
    label: impl Fn(&T) -> V + 'static,
) -> TreeView<T>
where
    T: Clone + Eq + Hash + 'static,
    V: View,
    F: Future<Output = Vec<T>> + 'static,
{
    let mut view = tree(roots, |_: &T| Vec::new(), label);
    view.loader = Some(Rc::new(move |item| Box::pin(load(item))));
    view
}

type Loader<T> = Rc<dyn Fn(&T) -> Pin<Box<dyn Future<Output = Vec<T>>>>>;
type Activate<T> = Rc<RefCell<dyn FnMut(T)>>;
type Children<T> = Rc<dyn Fn(&T) -> Vec<T>>;
type HasChildren<T> = Rc<dyn Fn(&T) -> bool>;

/// A tree; see [`tree`].
pub struct TreeView<T> {
    roots: Rc<dyn Fn() -> Vec<T>>,
    children: Children<T>,
    label: Rc<dyn Fn(&T) -> AnyView>,
    has_children: Option<HasChildren<T>>,
    expanded: Option<Signal<HashSet<T>>>,
    selection: Option<Signal<Option<T>>>,
    multi: Option<Signal<Vec<T>>>,
    on_activate: Option<Activate<T>>,
    row_menu: Option<Rc<dyn Fn(T) -> Menu>>,
    loader: Option<Loader<T>>,
    mods: crate::view::Mods,
}

impl<T: Clone + Eq + Hash + 'static> TreeView<T> {
    /// Whether an item can be expanded, without listing its children (e.g. "is a
    /// directory"). By default, items with a non-empty `children` list can.
    pub fn has_children(mut self, f: impl Fn(&T) -> bool + 'static) -> Self {
        self.has_children = Some(Rc::new(f));
        self
    }

    /// The expanded items (read and write it to expand from outside).
    pub fn expanded(mut self, expanded: Signal<HashSet<T>>) -> Self {
        self.expanded = Some(expanded);
        self
    }

    /// The selected item (set by clicks and arrow keys; can be set from outside).
    /// Lets the user select several items: Ctrl+click toggles, Shift+click and Shift+arrows
    /// select ranges, Ctrl+A selects all visible items.
    pub fn multi_selection(mut self, selected: Signal<Vec<T>>) -> Self {
        self.multi = Some(selected);
        self
    }

    /// The selected item (set by clicks and arrow keys; can be set from outside). With
    /// [`multi_selection`](Self::multi_selection), the item last clicked or moved to.
    pub fn selection(mut self, selected: Signal<Option<T>>) -> Self {
        self.selection = Some(selected);
        self
    }

    /// Called on double click or Enter.
    pub fn on_activate(mut self, f: impl FnMut(T) + 'static) -> Self {
        self.on_activate = Some(Rc::new(RefCell::new(f)));
        self
    }

    /// A context menu for items (right click, long press, Menu key). The item is selected
    /// first.
    pub fn row_menu(mut self, menu: impl Fn(T) -> Menu + 'static) -> Self {
        self.row_menu = Some(Rc::new(menu));
        self
    }
}

/// A visible row of the tree.
#[derive(Clone, PartialEq)]
struct Node<T> {
    item: T,
    depth: usize,
    has_children: bool,
    expanded: bool,
    /// A "Loading…" row under `item`, whose children are being fetched.
    loading: bool,
}

/// What an asynchronous tree knows about an item's children.
#[derive(Clone)]
enum Fetched<T> {
    Loading,
    Ready(Vec<T>),
}

impl<T: Clone + Eq + Hash + 'static> crate::view::Widget for TreeView<T> {
    fn build_node(self) -> Element {
        let (roots, mut children, label) = (self.roots, self.children, self.label);
        let expanded = self.expanded.unwrap_or_else(|| Signal::new(HashSet::new()));
        // Asynchronous children: what was fetched so far, and a fetch for every item that is
        // expanded and unknown.
        let fetched: Signal<HashMap<T, Fetched<T>>> = Signal::new(HashMap::new());
        let is_async = self.loader.is_some();
        if let Some(loader) = self.loader {
            children = Rc::new(move |item| {
                fetched.with(|f| match f.get(item) {
                    Some(Fetched::Ready(kids)) => kids.clone(),
                    _ => Vec::new(),
                })
            });
            let owner = Owner::current();
            Effect::new(move || {
                let open = expanded.get();
                for item in open {
                    if fetched.with_untracked(|f| f.contains_key(&item)) {
                        continue;
                    }
                    fetched.update(|f| f.insert(item.clone(), Fetched::Loading));
                    let fut = loader(&item);
                    let task = async move {
                        let kids = fut.await;
                        fetched.update(|f| f.insert(item, Fetched::Ready(kids)));
                    };
                    match owner {
                        Some(owner) => spawn_in(owner, task),
                        None => deltaui_reactive::spawn_detached(task),
                    };
                }
            });
        }
        let has_children: HasChildren<T> = match (self.has_children, is_async) {
            (Some(f), _) => f,
            // Unknown until fetched; then it is whether there is anything.
            (None, true) => Rc::new(move |item| {
                fetched.with(|f| match f.get(item) {
                    Some(Fetched::Ready(kids)) => !kids.is_empty(),
                    _ => true,
                })
            }),
            (None, false) => {
                let children = children.clone();
                Rc::new(move |item| !children(item).is_empty())
            }
        };
        let selection = self.selection.unwrap_or_else(|| Signal::new(None));
        let multi = self.multi.map(MultiSelect::new);

        // The visible rows: a depth-first walk through the expanded items.
        let flat = {
            let has_children = has_children.clone();
            Memo::new(move || {
                fn walk<T: Clone + Eq + Hash>(
                    items: Vec<T>,
                    depth: usize,
                    children: &dyn Fn(&T) -> Vec<T>,
                    has_children: &dyn Fn(&T) -> bool,
                    loading: &dyn Fn(&T) -> bool,
                    expanded: &HashSet<T>,
                    out: &mut Vec<Node<T>>,
                ) {
                    for item in items {
                        let can_expand = has_children(&item);
                        let is_expanded = can_expand && expanded.contains(&item);
                        out.push(Node {
                            item: item.clone(),
                            depth,
                            has_children: can_expand,
                            expanded: is_expanded,
                            loading: false,
                        });
                        if is_expanded && loading(&item) {
                            out.push(Node {
                                item: item.clone(),
                                depth: depth + 1,
                                has_children: false,
                                expanded: false,
                                loading: true,
                            });
                        } else if is_expanded {
                            walk(
                                children(&item),
                                depth + 1,
                                children,
                                has_children,
                                loading,
                                expanded,
                                out,
                            );
                        }
                    }
                }
                let mut out = Vec::new();
                let loading = |item: &T| {
                    is_async && fetched.with(|f| matches!(f.get(item), Some(Fetched::Loading)))
                };
                expanded.with(|expanded| {
                    walk(
                        roots(),
                        0,
                        &*children,
                        &*has_children,
                        &loading,
                        expanded,
                        &mut out,
                    )
                });
                out
            })
        };
        let set_expanded = move |item: &T, open: bool| {
            if expanded.with_untracked(|e| e.contains(item)) != open {
                expanded.update(|e| {
                    if open {
                        e.insert(item.clone());
                    } else {
                        e.remove(item);
                    }
                });
            }
        };

        let nav = Rc::new(RowNav::default());
        let menu_item: Rc<RefCell<Option<T>>> = Rc::default();
        let menu_open = Signal::new(false);
        let menu_anchor = Rc::new(Cell::new(MenuAnchor::Point(Point::ORIGIN)));
        let menu_focus_first = Rc::new(Cell::new(false));
        if let Some(row_menu) = self.row_menu.clone() {
            let item = menu_item.clone();
            menu_layer(
                menu_open,
                menu_anchor.clone(),
                Rc::new(move || match item.borrow().clone() {
                    Some(item) => row_menu(item),
                    None => crate::widgets::menu::menu(),
                }),
                None,
                menu_focus_first.clone(),
            );
        }
        let has_menu = self.row_menu.is_some();
        let on_activate = self.on_activate;
        let nav_rows = nav.clone();

        let (list, list_ctl) = virtual_list_ctl(
            move || flat.with(|v| v.len()),
            move |index| {
                let label = label.clone();
                let node_at = move || flat.with(|v| v.get(index).cloned());
                let content = dynamic(node_at, move |node: Option<Node<T>>| {
                    let Some(node) = node else {
                        return empty().into_any();
                    };
                    if node.loading {
                        return row((
                            empty().style(move |s| s.width(node.depth as f64 * INDENT + 20.0)),
                            crate::widgets::spinner().style(|s| s.width(14.0).height(14.0)),
                            text("Loading…")
                                .font_small()
                                .style(|s| s.color(theme().text_muted)),
                        ))
                        .style(|s| s.gap(8.0).fill_width())
                        .into_any();
                    }
                    let (can_expand, is_expanded) = (node.has_children, node.expanded);
                    let toggle_item = node.item.clone();
                    let chevron = icon(move || match (can_expand, is_expanded) {
                        (true, true) => Icon::ChevronDown,
                        (true, false) => Icon::ChevronRight,
                        _ => Icon::None,
                    })
                    .style(|s| s.color(theme().text_muted))
                    .on_tap(move |_| {
                        if can_expand {
                            set_expanded(&toggle_item, !is_expanded);
                        }
                    });
                    row((
                        empty().style(move |s| s.width(node.depth as f64 * INDENT)),
                        chevron,
                        label(&node.item).flex(1.0),
                    ))
                    .style(|s| s.gap(4.0).fill_width())
                    .into_any()
                })
                .build();

                let is_selected = move || {
                    let item =
                        flat.with(|v| v.get(index).filter(|n| !n.loading).map(|n| n.item.clone()));
                    match (&item, multi) {
                        (Some(item), Some(multi)) => multi.contains(item),
                        _ => item.is_some() && selection.with(|s| *s == item),
                    }
                };
                let nav_rows = nav_rows.clone();
                let (nav, on_activate, menu_item, menu_anchor, menu_focus_first) = (
                    nav_rows.clone(),
                    on_activate.clone(),
                    menu_item.clone(),
                    menu_anchor.clone(),
                    menu_focus_first.clone(),
                );
                let items = move || {
                    flat.with_untracked(|v| v.iter().map(|n| n.item.clone()).collect::<Vec<_>>())
                };
                let nav_multi = nav.clone();
                let go_to = move |target: usize| {
                    if let Some(node) = flat.with_untracked(|v| v.get(target).cloned()) {
                        if let Some(multi) = multi {
                            multi.only(&node.item, target);
                        }
                        selection.set(Some(node.item));
                        nav.focus(target);
                    }
                };
                // The pointer is over a child of the row, never over the row itself, so the
                // `hovered` style variant doesn't apply: follow the pointer in the subtree.
                let hovered = Signal::new(false);
                let element = interact(
                    content,
                    Role::TreeItem,
                    InteractFlags {
                        focusable: true,
                        activate: true,
                        nav_keys: true,
                        context_menu: has_menu,
                        modifiers: multi.is_some(),
                        watch: true,
                        ..Default::default()
                    },
                    InteractState {
                        selected: Some(false),
                        ..Default::default()
                    },
                    move |action| {
                        if let InteractAction::Hover(over) = action {
                            hovered.set(*over);
                            return;
                        }
                        let Some(node) = node_at().filter(|n| !n.loading) else {
                            return;
                        };
                        // Multi-selection: the modifier variants, mapped onto the plain ones.
                        let (action, modifiers) = match action {
                            InteractAction::ActivateWith(count, m) => {
                                (InteractAction::Activate(*count), Some(*m))
                            }
                            InteractAction::NavWith(key, m) => {
                                (InteractAction::Nav(*key), Some(*m))
                            }
                            other => (other.clone(), None),
                        };
                        if let (Some(multi), Some(m)) = (multi, modifiers) {
                            match &action {
                                InteractAction::Activate(1) => {
                                    multi.click(&items(), index, m);
                                    selection.set(Some(node.item.clone()));
                                    return;
                                }
                                InteractAction::Activate(0) if action_modifier(m) => {
                                    multi.toggle(&node.item);
                                    return;
                                }
                                InteractAction::Activate(_) => {
                                    if !multi.selected.with_untracked(|s| s.contains(&node.item)) {
                                        multi.only(&node.item, index);
                                    }
                                }
                                InteractAction::Nav(key)
                                    if !matches!(key, NavKey::Left | NavKey::Right)
                                        && (m.shift() || action_modifier(m)) =>
                                {
                                    let all = items();
                                    if let Some(target) = nav_target(*key, index, all.len()) {
                                        multi.moved(&all, index, target, m);
                                        selection.set(all.get(target).cloned());
                                        nav_multi.focus(target);
                                    }
                                    return;
                                }
                                _ => {}
                            }
                        }
                        match &action {
                            InteractAction::SelectAll => {
                                if let Some(multi) = multi {
                                    multi.all(&items());
                                }
                            }
                            InteractAction::Activate(count) => {
                                selection.set(Some(node.item.clone()));
                                if *count == 2 && node.has_children {
                                    set_expanded(&node.item, !node.expanded);
                                }
                                if *count != 1
                                    && let Some(f) = &on_activate
                                {
                                    (f.borrow_mut())(node.item);
                                } else if *count == 0 && node.has_children {
                                    set_expanded(&node.item, !node.expanded);
                                }
                            }
                            InteractAction::Nav(NavKey::Right) => {
                                if node.has_children && !node.expanded {
                                    set_expanded(&node.item, true);
                                } else if node.expanded {
                                    go_to(index + 1);
                                }
                            }
                            InteractAction::Nav(NavKey::Left) => {
                                if node.expanded {
                                    set_expanded(&node.item, false);
                                } else if node.depth > 0 {
                                    let parent = flat.with_untracked(|v| {
                                        v[..index].iter().rposition(|n| n.depth < node.depth)
                                    });
                                    if let Some(parent) = parent {
                                        go_to(parent);
                                    }
                                }
                            }
                            InteractAction::Nav(key) => {
                                let len = flat.with_untracked(|v| v.len());
                                if let Some(target) = nav_target(*key, index, len) {
                                    go_to(target);
                                }
                            }
                            InteractAction::ContextMenu { at, keyboard } => {
                                if let Some(multi) = multi
                                    && !multi.selected.with_untracked(|s| s.contains(&node.item))
                                {
                                    multi.only(&node.item, index);
                                }
                                selection.set(Some(node.item.clone()));
                                *menu_item.borrow_mut() = Some(node.item);
                                menu_anchor.set(MenuAnchor::Point(*at));
                                menu_focus_first.set(*keyboard);
                                menu_open.set(false);
                                menu_open.set(true);
                            }
                            _ => {}
                        }
                    },
                );
                element.style(move |s| {
                    let t = theme();
                    let (over, selected) = (hovered.get(), is_selected());
                    s.fill_width()
                        .padding_xy(6.0, 3.0)
                        .rounded_small()
                        .when(over && !selected, |s| s.background(t.control_hover))
                        .when(selected, |s| {
                            s.background(t.accent.with_alpha(if over { 0.4 } else { 0.28 }))
                        })
                })
            },
            None,
        );
        nav.set_ctl(list_ctl);
        interact(
            list,
            Role::Tree,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        )
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[T: Clone + Eq + Hash + 'static] TreeView<T>);
