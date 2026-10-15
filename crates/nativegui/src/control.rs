use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::Hash;
use std::rc::Rc;

use masonry::core::{CollectionWidget, NewWidget, WidgetId};
use masonry::properties::types::CrossAxisAlignment;
use masonry::widgets::{Flex, Passthrough};
use nativegui_reactive::{Effect, Memo, Owner};

use crate::view::{AnyView, Element, View, ViewExt};
use crate::widgets::{empty, flex_insert};
use crate::{bridge, inherit};

/// Creates a child owner of `parent` (or a root owner if there is none).
fn child_owner(parent: Option<Owner>) -> Owner {
    match parent {
        Some(parent) if !parent.is_disposed() => parent.with(Owner::new),
        _ => Owner::new_root(),
    }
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

        let id: Rc<Cell<Option<WidgetId>>> = Rc::default();
        let (id_for_update, render_update) = (id.clone(), render_branch.clone());
        let initial = bridge::bind(
            move || source.get(),
            move |value| {
                let element = render_update(value);
                if let Some(id) = id_for_update.get() {
                    bridge::queue_edit::<Passthrough>(id, move |mut p| {
                        Passthrough::set_child(&mut p, element.widget);
                    });
                    inherit::refresh(id);
                }
            },
        );
        let first = render_branch(initial);
        let widget = NewWidget::new(Passthrough::new(first.widget));
        id.set(Some(widget.id()));
        Element {
            widget: widget.erased(),
            flex: first.flex,
            align: first.align,

            absent: false,
        }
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
        let (then, fallback) = (self.then, self.fallback);
        dynamic(self.when, move |condition| match (condition, &fallback) {
            (true, _) => then(),
            (false, Some(fallback)) => fallback(),
            (false, None) => empty().into_any(),
        })
        .build()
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
    }
}

/// A keyed list; see [`for_each`].
pub struct For<T, K, V> {
    items: Box<dyn Fn() -> Vec<T>>,
    key: Box<dyn Fn(&T) -> K>,
    view: Box<dyn Fn(T) -> V>,
    flex: Flex,
}

impl<T, K, V> For<T, K, V> {
    /// Lays the items out horizontally instead of vertically (like [`row`](crate::row)).
    pub fn horizontal(mut self) -> Self {
        self.flex = Flex::row().cross_axis_alignment(CrossAxisAlignment::Center);
        self
    }

    /// How items are aligned across the list; like [`StackView::align`](crate::StackView::align).
    /// Default: start (left) for vertical lists, center for horizontal ones.
    pub fn align(mut self, align: CrossAxisAlignment) -> Self {
        self.flex = self.flex.cross_axis_alignment(align);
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
        let parent = Owner::current();
        let (items, key, view) = (self.items, self.key, self.view);
        let rows: RefCell<Vec<(K, Owner)>> = RefCell::new(Vec::new());
        let id: Rc<Cell<Option<WidgetId>>> = Rc::default();
        let initial: Rc<RefCell<Option<Vec<Element>>>> = Rc::default();

        let render_item = move |item: T| {
            let owner = child_owner(parent);
            (owner, owner.with(|| view(item).build()))
        };

        let (id_for_update, initial_slot) = (id.clone(), initial.clone());
        Effect::new(move || {
            let list = items();
            let mut rows = rows.borrow_mut();

            let Some(id) = id_for_update.get() else {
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
            };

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

            if !ops.is_empty() {
                bridge::queue_edit::<Flex>(id, move |mut flex| {
                    for op in ops {
                        match op {
                            ListOp::Remove(i) => Flex::remove(&mut flex, i),
                            ListOp::Swap(a, b) => Flex::swap(&mut flex, a, b),
                            ListOp::Insert(i, element) => flex_insert(&mut flex, i, *element),
                        }
                    }
                });
                inherit::refresh(id);
            }
        });

        let mut flex = self.flex;
        for element in initial.take().unwrap_or_default() {
            flex = match element.flex {
                Some(factor) => flex.with(element.widget, factor),
                None => flex.with_fixed(element.widget),
            };
        }
        let widget = NewWidget::new(flex);
        id.set(Some(widget.id()));
        Element::new(widget)
    }
}

// --- MARK: Suspense

/// Shows `fallback` until every [`resource`](nativegui_reactive::resource) created inside
/// `content` has loaded for the first time. Later reloads keep showing the content
/// (use `resource.loading()` for inline indicators).
pub fn suspense<F: View, V: View>(
    fallback: impl FnOnce() -> F,
    content: impl FnOnce() -> V,
) -> Element {
    let owner = Owner::new();
    let (ctx, content) = owner.with(|| {
        let ctx = nativegui_reactive::SuspenseContext::provide();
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
