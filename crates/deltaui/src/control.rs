use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::Hash;
use std::rc::Rc;

use deltaui_reactive::{Effect, Memo, Owner};
use masonry::core::{CollectionWidget, NewWidget, WidgetId};
use masonry::properties::types::CrossAxisAlignment;
use masonry::widgets::{Flex, Passthrough};

use crate::view::{AnyView, Child, Element, View, ViewExt};
use crate::widgets::{empty, flex_insert};
use crate::{bridge, inherit};

/// Creates a child owner of `parent` (or a root owner if there is none).
fn child_owner(parent: Option<Owner>) -> Owner {
    match parent {
        Some(parent) if !parent.is_disposed() => parent.with(Owner::new),
        _ => Owner::new_root(),
    }
}

// --- MARK: Fragments

/// Where the widgets of a fragment live: nowhere yet, in a wrapper widget of their own, or
/// as a slot among the children of a row or column.
#[derive(Clone, Default)]
pub(crate) enum Host {
    #[default]
    Pending,
    Wrapper(WidgetId),
    Slot(Slot),
}

/// A fragment's place in a row or column. `counts` holds the number of widgets of every
/// child entry of that row or column, in order, so a fragment finds its position among the
/// flex children by adding up what comes before it.
#[derive(Clone)]
pub(crate) struct Slot {
    pub(crate) flex: WidgetId,
    pub(crate) counts: Rc<RefCell<Vec<usize>>>,
    pub(crate) index: usize,
}

impl Slot {
    fn offset(&self) -> usize {
        self.counts.borrow()[..self.index].iter().sum()
    }

    fn count(&self) -> usize {
        self.counts.borrow()[self.index]
    }

    fn set_count(&self, count: usize) {
        self.counts.borrow_mut()[self.index] = count;
    }
}

/// A view without a widget of its own: what it shows (zero or more elements) is inserted
/// into its parent. Rows and columns take its [`parts`](Self::into_parts); anything else
/// gets a [wrapper](Self::into_element).
#[doc(hidden)]
pub struct Fragment {
    initial: Vec<Element>,
    host: Rc<RefCell<Host>>,
    wrap: Box<dyn FnOnce(Vec<Element>) -> Element>,
}

impl Fragment {
    /// The widget standing in for the fragment where the parent isn't a row or column.
    pub(crate) fn into_element(self) -> Element {
        (self.wrap)(self.initial)
    }

    /// The current widgets, and the cell to tell where they ended up.
    pub(crate) fn into_parts(self) -> (Vec<Element>, Rc<RefCell<Host>>) {
        (self.initial, self.host)
    }
}

/// An element that shows nothing: a row or column leaves it out, so it takes no gap.
fn nothing() -> Element {
    let mut element = empty();
    element.absent = true;
    element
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

        let host: Rc<RefCell<Host>> = Rc::default();
        let (host_for_update, render_update) = (host.clone(), render_branch.clone());
        let initial = bridge::bind(
            move || source.get(),
            move |value| {
                let element = render_update(value);
                replace_single(&host_for_update.borrow(), element);
            },
        );
        let first = render_branch(initial);
        let host_for_wrap = host.clone();
        Child::Fragment(Fragment {
            initial: vec![first],
            host,
            wrap: Box::new(move |mut elements| {
                let first = elements.remove(0);
                let (flex, align) = (first.flex, first.align);
                let widget = NewWidget::new(Passthrough::new(first.widget));
                *host_for_wrap.borrow_mut() = Host::Wrapper(widget.id());
                Element {
                    widget: widget.erased(),
                    flex,
                    align,
                    absent: false,
                }
            }),
        })
    }
}

/// Swaps the one widget a [`dynamic`] view shows.
fn replace_single(host: &Host, element: Element) {
    match host {
        Host::Wrapper(id) => {
            let id = *id;
            bridge::queue_edit::<Passthrough>(id, move |mut p| {
                Passthrough::set_child(&mut p, element.widget);
            });
            inherit::refresh(id);
        }
        Host::Slot(slot) => {
            let offset = slot.offset();
            let had = slot.count() == 1;
            let has = !element.absent;
            bridge::queue_edit::<Flex>(slot.flex, move |mut flex| {
                if had {
                    Flex::remove(&mut flex, offset);
                }
                if has {
                    flex_insert(&mut flex, offset, element);
                }
            });
            slot.set_count(usize::from(has));
            inherit::refresh(slot.flex);
        }
        // Not placed yet: nothing can have been shown.
        Host::Pending => {}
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
            (false, None) => nothing().into_any(),
        })
        .build_child()
    }
}

// --- MARK: For

/// Renders a keyed list. Items whose key stays the same keep their widgets and state;
/// new keys are rendered, removed keys are disposed, moved keys are reordered.
///
/// Keys must be unique within the list.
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
        flex: Flex::column().cross_axis_alignment(CrossAxisAlignment::Start),
        own_container: false,
    }
}

/// A keyed list; see [`for_each`].
pub struct For<T, K, V> {
    items: Box<dyn Fn() -> Vec<T>>,
    key: Box<dyn Fn(&T) -> K>,
    view: Box<dyn Fn(T) -> V>,
    flex: Flex,
    /// Set by `horizontal` and `align`: the list is a container of its own, not a fragment of
    /// the row or column it is in.
    own_container: bool,
}

impl<T, K, V> For<T, K, V> {
    /// Lays the items out horizontally in a container of their own instead of vertically
    /// (like [`row`](crate::row)). Without it (and without `align` or a style), a list in
    /// a row or column has its items as children of that row or column.
    pub fn horizontal(mut self) -> Self {
        self.flex = Flex::row().cross_axis_alignment(CrossAxisAlignment::Center);
        self.own_container = true;
        self
    }

    /// How items are aligned across the list, in a container of their own; like
    /// [`StackView::align`](crate::StackView::align).
    /// Default: start (left) for vertical lists, center for horizontal ones.
    pub fn align(mut self, align: CrossAxisAlignment) -> Self {
        self.flex = self.flex.cross_axis_alignment(align);
        self.own_container = true;
        self
    }
}

enum ListOp {
    Remove(usize),
    Swap(usize, usize),
    Insert(usize, Box<Element>),
}

impl<T: 'static, K: Eq + Hash + Clone + 'static, V: View> View for For<T, K, V> {
    fn build(self) -> Element {
        self.fragment().into_element()
    }

    fn build_child(self) -> Child {
        let own_container = self.own_container;
        let fragment = self.fragment();
        if own_container {
            Child::Single(fragment.into_element())
        } else {
            Child::Fragment(fragment)
        }
    }
}

impl<T: 'static, K: Eq + Hash + Clone + 'static, V: View> For<T, K, V> {
    fn fragment(self) -> Fragment {
        let parent = Owner::current();
        let (items, key, view) = (self.items, self.key, self.view);
        let rows: RefCell<Vec<(K, Owner)>> = RefCell::new(Vec::new());
        let host: Rc<RefCell<Host>> = Rc::default();
        let initial: Rc<RefCell<Option<Vec<Element>>>> = Rc::default();
        let started = Cell::new(false);

        let render_item = move |item: T| {
            let owner = child_owner(parent);
            let mut element = owner.with(|| view(item).build());
            // Every item is a child of the row or column, even one that shows nothing.
            element.absent = false;
            (owner, element)
        };

        let (host_for_update, initial_slot) = (host.clone(), initial.clone());
        Effect::new(move || {
            let list = items();
            let mut rows = rows.borrow_mut();

            if !started.replace(true) {
                // First run: build all items directly.
                let mut elements = Vec::with_capacity(list.len());
                for item in list {
                    let k = key(&item);
                    let (owner, element) = render_item(item);
                    rows.push((k, owner));
                    elements.push(element);
                }
                *initial_slot.borrow_mut() = Some(elements);
                return;
            }

            let new_keys: Vec<K> = list.iter().map(&key).collect();
            let keep: HashSet<&K> = new_keys.iter().collect();
            let mut ops = Vec::new();

            for i in (0..rows.len()).rev() {
                if !keep.contains(&rows[i].0) {
                    ops.push(ListOp::Remove(i));
                    rows.remove(i).1.dispose();
                }
            }
            for (i, (item, k)) in list.into_iter().zip(new_keys).enumerate() {
                if rows.get(i).is_some_and(|(existing, _)| *existing == k) {
                    continue;
                }
                if let Some(j) = rows[i..].iter().position(|(existing, _)| *existing == k) {
                    ops.push(ListOp::Swap(i, i + j));
                    rows.swap(i, i + j);
                } else {
                    let (owner, element) = render_item(item);
                    ops.push(ListOp::Insert(i, Box::new(element)));
                    rows.insert(i, (k, owner));
                }
            }

            if ops.is_empty() {
                return;
            }
            // The items are the children of a wrapper, or follow the children before them in
            // the row or column.
            let (target, base) = match &*host_for_update.borrow() {
                Host::Wrapper(id) => (*id, 0),
                Host::Slot(slot) => {
                    slot.set_count(rows.len());
                    (slot.flex, slot.offset())
                }
                Host::Pending => return,
            };
            bridge::queue_edit::<Flex>(target, move |mut flex| {
                for op in ops {
                    match op {
                        ListOp::Remove(i) => Flex::remove(&mut flex, base + i),
                        ListOp::Swap(a, b) => Flex::swap(&mut flex, base + a, base + b),
                        ListOp::Insert(i, element) => flex_insert(&mut flex, base + i, *element),
                    }
                }
            });
            inherit::refresh(target);
        });

        let host_for_wrap = host.clone();
        let flex = self.flex;
        Fragment {
            initial: initial.take().unwrap_or_default(),
            host,
            wrap: Box::new(move |elements| {
                let mut flex = flex;
                for element in elements {
                    flex = match element.flex {
                        Some(factor) => flex.with(element.widget, factor),
                        None => flex.with_fixed(element.widget),
                    };
                }
                let widget = NewWidget::new(flex);
                *host_for_wrap.borrow_mut() = Host::Wrapper(widget.id());
                Element::new(widget)
            }),
        }
    }
}

// --- MARK: Suspense

/// Shows `fallback` until every [`resource`](deltaui_reactive::resource) created inside
/// `content` has loaded for the first time. Later reloads keep showing the content
/// (use `resource.loading()` for inline indicators).
pub fn suspense<F: View, V: View>(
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
    crate::widgets::switcher(
        move || {
            if !resolved.get() && ctx.pending() == 0 {
                resolved.set(true);
            }
            usize::from(resolved.get())
        },
        (fallback, content),
    )
}
