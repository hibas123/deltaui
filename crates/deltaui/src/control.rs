use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;

use deltaui_reactive::{Effect, Memo, Owner};
use taffy::prelude::*;

use crate::tree::*;
use crate::view::{AnyView, Child, Element, View, ViewExt, bind};

/// Creates a child owner of `parent` (or a root owner if there is none).
pub(crate) fn child_owner(parent: Option<Owner>) -> Owner {
    match parent {
        Some(parent) if !parent.is_disabled_owner() => parent.with(Owner::new),
        _ => Owner::new_root(),
    }
}

trait OwnerExt {
    fn is_disabled_owner(&self) -> bool;
}
impl OwnerExt for Owner {
    fn is_disabled_owner(&self) -> bool {
        self.is_disposed()
    }
}

// --- MARK: Fragments

/// A view without a node of its own: what it shows (zero or more nodes) sits in its parent
/// right after a hidden anchor node. Rows and columns take it as it is; anything else gets
/// a wrapper.
#[doc(hidden)]
pub struct Fragment {
    pub(crate) anchor: NodeId,
    pub(crate) initial: Vec<Element>,
    /// Set when the fragment got a wrapper: the node to keep in step with the first child.
    pub(crate) wrapper: Rc<Cell<Option<NodeId>>>,
}

/// Copies what a wrapper needs of its (first) child so the wrapper is transparent in layout.
pub(crate) fn mirror(wrapper: NodeId, child: NodeId) {
    with_tree(|t| {
        if !t.exists(wrapper) || !t.exists(child) {
            return;
        }
        t.node_mut(wrapper).mirrored = true;
        let spec = t.spec_of(child).clone();
        // Where the parent put the wrapper (a grid cell, a stack's alignment) is not the
        // child's to take back when the content is rebuilt.
        t.set_spec(wrapper, |s| {
            let (cell, align) = (s.cell, s.align);
            *s = spec;
            s.cell = cell.or(s.cell);
            s.align = s.align.or(align);
        });
        let st = t.style_of(child);
        let (w, h) = (st.width, st.height);
        let mut ws = t.style_of(wrapper).clone();
        // A size the caller gave the wrapper (a fixed or relative one: `mirror` itself only ever
        // writes `Stretch`) wins over the child's.
        let own =
            |d: Option<crate::layout::Dim>| d.filter(|d| !matches!(d, crate::layout::Dim::Stretch));
        let stretch = |d: Option<crate::layout::Dim>| {
            matches!(d, Some(crate::layout::Dim::Stretch)).then_some(crate::layout::Dim::Stretch)
        };
        ws.width = own(ws.width).or(stretch(w));
        ws.height = own(ws.height).or(stretch(h));
        t.set_style(wrapper, ws);
        // A switcher showing this wrapper has to take on the new wishes as well.
        if let Some(parent) = t.parent(wrapper)
            && t.switched.contains(&(parent, wrapper))
        {
            copy_wishes(t, parent, wrapper);
        }
    });
}

/// Gives a switcher's `root` the layout wishes of `active`, the child it shows, and remembers
/// the child so a later change of its wishes (a `dynamic` that now shows something else)
/// reaches the root.
pub(crate) fn follow(root: NodeId, active: NodeId) {
    with_tree(|t| {
        if t.exists(root) && t.exists(active) {
            let mut switched = std::mem::take(&mut t.switched);
            switched.retain(|(r, c)| *r != root && t.exists(*r) && t.exists(*c));
            switched.push((root, active));
            t.switched = switched;
            copy_wishes(t, root, active);
        }
    });
}

fn copy_wishes(t: &mut crate::tree::Tree, root: NodeId, active: NodeId) {
    let spec = t.spec_of(active).clone();
    let st = t.style_of(active);
    let (w, h) = (st.width, st.height);
    t.set_spec(root, |s| *s = spec);
    let mut rs = t.style_of(root).clone();
    rs.width = w;
    rs.height = h;
    t.set_style(root, rs);
}

impl Fragment {
    pub(crate) fn new(initial: Vec<Element>) -> Self {
        let anchor = with_tree(|t| {
            let id = t.new_box(taffy::Style {
                display: Display::None,
                ..Default::default()
            });
            t.set_displayed(id, false);
            id
        });
        Self {
            anchor,
            initial,
            wrapper: Rc::default(),
        }
    }

    /// The wrapper standing in for the fragment where the parent isn't a row or column.
    pub(crate) fn into_element(self) -> Element {
        let wrapper = with_tree(|t| {
            let w = t.new_box(taffy::Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::START,
                ..Default::default()
            });
            t.add_child(w, self.anchor);
            for e in &self.initial {
                t.add_child(w, e.id);
            }
            w
        });
        self.wrapper.set(Some(wrapper));
        if let Some(first) = self.initial.first() {
            mirror(wrapper, first.id);
        }
        Element::new(wrapper)
    }

    /// The nodes to add to a row or column: the anchor, then what the fragment shows.
    pub(crate) fn nodes(&self) -> Vec<NodeId> {
        std::iter::once(self.anchor)
            .chain(self.initial.iter().map(|e| e.id))
            .collect()
    }
}

/// Puts `new` where `old` was, after `anchor`.
fn splice(anchor: NodeId, old: &[NodeId], new: &[NodeId]) {
    with_tree(|t| {
        if !t.exists(anchor) {
            return;
        }
        for o in old {
            t.remove_subtree(*o);
        }
        let Some(parent) = t.parent(anchor) else {
            return;
        };
        let Some(index) = t.index_in_parent(anchor) else {
            return;
        };
        let base = index + 1;
        for (i, n) in new.iter().enumerate() {
            t.insert_child(parent, base + i, *n);
        }
    });
}

// --- MARK: Dynamic

/// Re-renders `render` whenever `source` produces a different value.
///
/// The rendered subtree gets its own owner, which is disposed when it is replaced.
/// Reads inside `render` are not tracked.
pub fn dynamic<S, V>(
    source: impl Fn() -> S + 'static,
    render: impl Fn(S) -> V + 'static,
) -> Dynamic<S, V>
where
    S: PartialEq + Clone + 'static,
    V: View,
{
    Dynamic {
        source: Box::new(source),
        render: Box::new(render),
    }
}

/// A view that re-renders when its source changes; see [`dynamic`].
pub struct Dynamic<S, V> {
    source: Box<dyn Fn() -> S>,
    render: Box<dyn Fn(S) -> V>,
}

impl<S: PartialEq + Clone + 'static, V: View> View for Dynamic<S, V> {
    fn build(self) -> Element {
        self.build_child().into_element()
    }

    fn build_child(self) -> Child {
        let parent = Owner::current();
        let source = Memo::new(self.source);
        let render = self.render;
        let current: Cell<Option<Owner>> = Cell::new(None);
        let render_branch = Rc::new(move |value: S| {
            if let Some(old) = current.take() {
                old.dispose();
            }
            let owner = child_owner(parent);
            current.set(Some(owner));
            owner.with(|| render(value).build())
        });

        let anchor_cell: Rc<Cell<Option<NodeId>>> = Rc::default();
        let wrapper: Rc<Cell<Option<NodeId>>> = Rc::default();
        let shown: Rc<Cell<Option<NodeId>>> = Rc::default();
        let (a, w, s, r) = (
            anchor_cell.clone(),
            wrapper.clone(),
            shown.clone(),
            render_branch.clone(),
        );
        let initial = bind(
            move || source.get(),
            move |value| {
                let element = r(value);
                let Some(anchor) = a.get() else { return };
                let old: Vec<NodeId> = s.take().into_iter().collect();
                splice(anchor, &old, &[element.id]);
                s.set(Some(element.id));
                if let Some(wr) = w.get() {
                    mirror(wr, element.id);
                }
            },
        );
        let first = render_branch(initial);
        shown.set(Some(first.id));
        let fragment = Fragment::new(vec![first]);
        anchor_cell.set(Some(fragment.anchor));
        // The wrapper cell is shared so updates can keep the wrapper in step.
        let frag = Fragment {
            anchor: fragment.anchor,
            initial: fragment.initial,
            wrapper,
        };
        Child::Fragment(frag)
    }
}

// --- MARK: Show

/// Renders `then` while `when` is true, otherwise the fallback (or nothing).
pub fn show<V: View>(when: impl Fn() -> bool + 'static, then: impl Fn() -> V + 'static) -> Show {
    Show {
        when: Box::new(when),
        then: Box::new(move || then().into_any()),
        fallback: None,
    }
}

/// Conditional rendering; see [`show`].
pub struct Show {
    when: Box<dyn Fn() -> bool>,
    then: Box<dyn Fn() -> AnyView>,
    fallback: Option<Box<dyn Fn() -> AnyView>>,
}

impl Show {
    /// What to render while the condition is `false` (default: nothing).
    pub fn fallback<V: View>(mut self, fallback: impl Fn() -> V + 'static) -> Self {
        self.fallback = Some(Box::new(move || fallback().into_any()));
        self
    }
}

impl View for Show {
    fn build(self) -> Element {
        self.build_child().into_element()
    }

    fn build_child(self) -> Child {
        let (then, fallback) = (self.then, self.fallback);
        dynamic(self.when, move |condition| match (condition, &fallback) {
            (true, _) => then(),
            (false, Some(fallback)) => fallback(),
            (false, None) => Element::nothing().into_any(),
        })
        .build_child()
    }
}

// --- MARK: For

/// Renders a keyed list. Items whose key stays the same keep their nodes and state;
/// new keys are rendered, removed keys are disposed, moved keys are reordered.
///
/// Keys must be unique within the list. Duplicates are reported (a `tracing` warning with the
/// place of the call, once per list); their rows are matched by position.
#[track_caller]
pub fn for_each<T, K, V>(
    items: impl Fn() -> Vec<T> + 'static,
    key: impl Fn(&T) -> K + 'static,
    view: impl Fn(T) -> V + 'static,
) -> For<T, K, V>
where
    T: 'static,
    K: Eq + Hash + Clone + 'static,
    V: View,
{
    For {
        items: Box::new(items),
        key: Box::new(key),
        view: Box::new(view),
        direction: FlexDirection::Column,
        align: AlignItems::START,
        own_container: false,
        location: std::panic::Location::caller(),
    }
}

/// A keyed list; see [`for_each`].
pub struct For<T, K, V> {
    items: Box<dyn Fn() -> Vec<T>>,
    key: Box<dyn Fn(&T) -> K>,
    view: Box<dyn Fn(T) -> V>,
    direction: FlexDirection,
    align: AlignItems,
    /// Set by `horizontal` and `align`: the list is a container of its own, not a fragment of
    /// the row or column it is in.
    own_container: bool,
    /// Where `for_each` was called, for the duplicate-key warning.
    location: &'static std::panic::Location<'static>,
}

impl<T, K, V> For<T, K, V> {
    /// Lays the items out horizontally in a container of their own instead of vertically
    /// (like [`row`](crate::row)). Without it (and without `align` or a style), a list in
    /// a row or column has its items as children of that row or column.
    pub fn horizontal(mut self) -> Self {
        self.direction = FlexDirection::Row;
        self.align = AlignItems::CENTER;
        self.own_container = true;
        self
    }

    /// How items are aligned across the list, in a container of their own; like
    /// [`StackView::align`](crate::StackView::align).
    /// Default: start (left) for vertical lists, center for horizontal ones.
    pub fn align(mut self, align: crate::widgets::Align) -> Self {
        self.align = align.into();
        self.own_container = true;
        self
    }
}

impl<T: 'static, K: Eq + Hash + Clone + 'static, V: View> View for For<T, K, V> {
    fn build(self) -> Element {
        let (dir, align) = (self.direction, self.align);
        self.fragment().into_container(dir, align)
    }

    fn build_child(self) -> Child {
        let own = self.own_container;
        let (dir, align) = (self.direction, self.align);
        let fragment = self.fragment();
        if own {
            Child::Single(fragment.into_container(dir, align))
        } else {
            Child::Fragment(fragment)
        }
    }
}

impl Fragment {
    fn into_container(self, dir: FlexDirection, align: AlignItems) -> Element {
        let e = self.into_element();
        with_tree(|t| {
            t.set_base(e.id, |b| {
                b.flex_direction = dir;
                b.align_items = align;
            });
            // Its items are spaced like a row's or column's (the theme's gap).
            t.set_stack(e.id, true);
        });
        e
    }
}

impl<T: 'static, K: Eq + Hash + Clone + 'static, V: View> For<T, K, V> {
    fn fragment(self) -> Fragment {
        let parent = Owner::current();
        let (items, key, view) = (self.items, self.key, self.view);
        let location = self.location;
        let warned = Cell::new(false);
        let check_unique = move |unique: usize, total: usize| {
            if unique != total && !warned.replace(true) {
                tracing::warn!(
                    "for_each at {location}: {} of {total} keys are duplicates; keys must be \
                     unique (rows with a repeated key are matched by position)",
                    total - unique
                );
            }
        };
        let rows: RefCell<Vec<(K, Owner, NodeId)>> = RefCell::new(Vec::new());
        let anchor_cell: Rc<Cell<Option<NodeId>>> = Rc::default();
        let initial: Rc<RefCell<Option<Vec<Element>>>> = Rc::default();
        let started = Cell::new(false);

        let render_item = move |item: T| {
            let owner = child_owner(parent);
            let element = owner.with(|| view(item).build());
            (owner, element)
        };

        let (anchor_for_update, initial_slot) = (anchor_cell.clone(), initial.clone());
        Effect::new(move || {
            let list = items();
            let mut rows = rows.borrow_mut();

            if !started.replace(true) {
                // First run: build all items directly.
                let mut elements = Vec::with_capacity(list.len());
                let mut seen = HashSet::with_capacity(list.len());
                for item in list {
                    let k = key(&item);
                    seen.insert(k.clone());
                    let (owner, element) = render_item(item);
                    rows.push((k, owner, element.id));
                    elements.push(element);
                }
                check_unique(seen.len(), rows.len());
                *initial_slot.borrow_mut() = Some(elements);
                return;
            }

            let new_keys: Vec<K> = list.iter().map(&key).collect();
            if new_keys.len() == rows.len()
                && new_keys.iter().zip(rows.iter()).all(|(k, r)| *k == r.0)
            {
                return; // the same keys in the same order: the rows follow their items themselves
            }
            // Old rows by key; rows with a repeated key are chained in order and matched by
            // position (the first new one gets the first old one).
            let mut first: HashMap<&K, usize> = HashMap::with_capacity(rows.len());
            let mut next_same = vec![None; rows.len()];
            for (i, row) in rows.iter().enumerate().rev() {
                next_same[i] = first.insert(&row.0, i);
            }
            let mut unique = HashSet::with_capacity(new_keys.len());
            let reused: Vec<Option<usize>> = new_keys
                .iter()
                .map(|k| {
                    unique.insert(k);
                    let j = first.get(k).copied()?;
                    match next_same[j] {
                        Some(n) => first.insert(k, n),
                        None => first.remove(k),
                    };
                    Some(j)
                })
                .collect();
            check_unique(unique.len(), new_keys.len());
            drop(first);
            let old_len = rows.len();
            let mut old: Vec<Option<(K, Owner, NodeId)>> = rows.drain(..).map(Some).collect();
            for (item, (k, j)) in list.into_iter().zip(new_keys.into_iter().zip(reused)) {
                match j.and_then(|j| old[j].take()) {
                    Some(row) => rows.push(row),
                    None => {
                        let (owner, element) = render_item(item);
                        rows.push((k, owner, element.id));
                    }
                }
            }
            // What is left of the old rows is gone.
            let gone: Vec<NodeId> = old
                .into_iter()
                .flatten()
                .map(|(_, owner, id)| {
                    owner.dispose();
                    id
                })
                .collect();
            let Some(anchor) = anchor_for_update.get() else {
                return;
            };
            let kids: Vec<NodeId> = rows.iter().map(|r| r.2).collect();
            with_tree(|t| {
                if !t.exists(anchor) {
                    return;
                }
                let Some(parent) = t.parent(anchor) else {
                    return;
                };
                let Some(index) = t.index_in_parent(anchor) else {
                    return;
                };
                let base = index + 1;
                // Rows with an exit look leave their place now and stay painted while they go.
                let mut len = old_len;
                for id in &gone {
                    if t.exit_if_styled(*id) {
                        len -= 1;
                    }
                }
                t.splice_children(parent, base, len, &kids);
                for id in gone {
                    t.remove_subtree(id);
                }
            });
        });

        let fragment = Fragment::new(initial.take().unwrap_or_default());
        anchor_cell.set(Some(fragment.anchor));
        fragment
    }
}

// --- MARK: Suspense

/// Shows `fallback` until every [`resource`](deltaui_reactive::resource) created inside
/// `content` has loaded for the first time. Later reloads keep showing the content
/// (use `resource.loading()` for inline indicators).
pub fn suspense<F: View, V: View>(
    fallback: impl FnOnce() -> F,
    content: impl FnOnce() -> V,
) -> SuspenseView {
    let view = suspense_element(fallback, content);
    SuspenseView::new(move || view)
}

crate::view::element_view!(
    /// A fallback until resources have loaded; see [`suspense`].
    SuspenseView
);

fn suspense_element<F: View, V: View>(
    fallback: impl FnOnce() -> F,
    content: impl FnOnce() -> V,
) -> Element {
    let owner = Owner::new();
    let (ctx, content) = owner.with(|| {
        let ctx = deltaui_reactive::SuspenseContext::provide();
        (ctx, content().build())
    });
    let fallback = fallback().build();
    let resolved = Cell::new(false);
    crate::view::View::build(crate::widgets::switcher(
        move || {
            if !resolved.get() && ctx.pending() == 0 {
                resolved.set(true);
            }
            usize::from(resolved.get())
        },
        (fallback, content),
    ))
}
