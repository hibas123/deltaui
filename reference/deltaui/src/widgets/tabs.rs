//! Tabs: a row of tab titles and the content of the selected one.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deltaui_reactive::{Effect, Memo, Owner, Signal, StoredValue};
use masonry::accesskit::Role;
use masonry::core::CollectionWidget;
use masonry::core::{NewWidget, WidgetId};
use masonry::widgets::IndexedStack;

use crate::bridge::{self, LazyId, bind_widget};
use crate::control::dynamic;
use crate::theme::theme;
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::{
    InteractAction, InteractFlags, InteractState, InteractWidget, NavKey, button, column,
    container, empty, row, switcher, text,
};

/// The look of one tab: muted text that brightens on hover, plain text when selected, then the
/// theme's [`tab`](crate::Components::tab) (and, when selected,
/// [`tab_selected`](crate::Components::tab_selected)) on top. The color is inherited by the
/// title.
pub fn tab_style(s: crate::Style, selected: bool) -> crate::Style {
    let t = theme();
    let base = crate::Style::default()
        .rounded_small()
        .color(if selected { t.text } else { t.text_muted })
        .hovered(|s| s.background(t.control_hover).color(t.text));
    let s = s.merged(&base).merged(&t.components.tab);
    if selected {
        s.merged(&t.components.tab_selected)
    } else {
        s
    }
}

/// The line under a tab: accent colored and glowing while the tab is selected.
pub fn tab_indicator_style(s: crate::Style, selected: bool) -> crate::Style {
    let t = theme();
    let s = s.height(2.0).fill_width().radius(1.0);
    if !selected {
        return s;
    }
    let s = s.background(t.accent);
    match t.glow() {
        Some(glow) => s.shadow_of(glow),
        None => s,
    }
}

/// The strip behind the tabs, if the theme has one.
pub(crate) fn strip_style(s: crate::Style) -> crate::Style {
    s.gap(crate::space(2.0))
        .merged(&theme().components.tab_list)
}

/// Tabs with titles and content. `selected` is the variant of the selected tab.
///
/// ```ignore
/// #[derive(Clone, Copy, PartialEq, Debug)]
/// enum TabEntries {
///     General,
///     Network,
/// }
/// let tab = signal(TabEntries::General);
/// ui! {
///     tabs(tab)
///         .tab(TabEntries::General, "General", general_settings)
///         .tab(TabEntries::Network, "Network", network_settings)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// #[derive(Clone, Copy, PartialEq, Debug)]
/// enum TabEntries {
///     General,
///     Network,
/// }
/// let tab = signal(TabEntries::General);
/// tabs(tab)
///     .tab(TabEntries::General, "General", general_settings)
///     .tab(TabEntries::Network, "Network", network_settings)
/// ```
///
/// A tab's content is built the first time it's shown and kept afterwards (switching back
/// keeps scroll positions and input). Arrow keys, Home and End move between the tabs.
pub fn tabs<K: Clone + PartialEq + 'static>(selected: Signal<K>) -> TabsView<K> {
    TabsView {
        selected,
        tabs: Vec::new(),
    }
}

/// Tabs; see [`tabs`].
pub struct TabsView<K> {
    selected: Signal<K>,
    tabs: Vec<TabEntry<K>>,
}

type TabEntry<K> = (K, TextSource, Box<dyn FnOnce() -> AnyView>);

impl<K: Clone + PartialEq + 'static> TabsView<K> {
    /// Adds a tab. `content` runs when the tab is shown for the first time.
    pub fn tab<V: View>(
        mut self,
        key: K,
        title: impl IntoText,
        content: impl FnOnce() -> V + 'static,
    ) -> Self {
        self.tabs.push((
            key,
            title.into_text(),
            Box::new(move || content().into_any()),
        ));
        self
    }
}

impl<K: Clone + PartialEq + 'static> View for TabsView<K> {
    fn build(self) -> Element {
        let selected = self.selected;
        let count = self.tabs.len();
        let keys: Rc<Vec<K>> = Rc::new(self.tabs.iter().map(|(k, ..)| k.clone()).collect());
        let ids: Rc<Vec<Cell<Option<WidgetId>>>> =
            Rc::new((0..count).map(|_| Cell::new(None)).collect());
        let mut titles = Vec::new();
        let mut panels = Vec::new();
        for (index, (key, title, content)) in self.tabs.into_iter().enumerate() {
            let is_selected = {
                let key = key.clone();
                move || selected.with(|s| *s == key)
            };

            let label = column((
                text(title).style(|s| s.padding_xy(crate::space(14.0), crate::space(8.0))),
                container(empty()).style({
                    let is_selected = is_selected.clone();
                    move |s| tab_indicator_style(s, is_selected())
                }),
            ))
            .build();
            let id = LazyId::new();
            let initial = bind_widget::<InteractWidget, _>(
                &id,
                {
                    let is_selected = is_selected.clone();
                    move || InteractState {
                        selected: Some(is_selected()),
                        ..InteractState::default()
                    }
                },
                InteractWidget::set_state,
            );
            let widget = NewWidget::new(InteractWidget::new(
                label.widget,
                Role::Tab,
                InteractFlags {
                    focusable: true,
                    activate: true,
                    nav_keys: true,
                    ..InteractFlags::default()
                },
                initial,
            ));
            let tab_id = widget.id();
            id.set(tab_id);
            ids[index].set(Some(tab_id));
            let ids_action = ids.clone();
            let keys_action = keys.clone();
            bridge::on_typed_action::<InteractAction>(tab_id, move |action| {
                let target = match action {
                    InteractAction::Activate(_) => index,
                    InteractAction::Nav(NavKey::Left) => (index + count - 1) % count,
                    InteractAction::Nav(NavKey::Right) => (index + 1) % count,
                    InteractAction::Nav(NavKey::Home) => 0,
                    InteractAction::Nav(NavKey::End) => count - 1,
                    _ => return,
                };
                selected.set(keys_action[target].clone());
                if !matches!(action, InteractAction::Activate(_))
                    && let Some(id) = ids_action[target].get()
                {
                    bridge::queue_focus(id);
                }
            });
            titles.push(
                Element::new(widget)
                    .style({
                        let is_selected = is_selected.clone();
                        move |s| tab_style(s, is_selected())
                    })
                    .into_any(),
            );

            // Built on first show, then kept.
            let visited = Signal::new(false);
            Effect::new(move || {
                if selected.with(|s| *s == key) && !visited.get_untracked() {
                    visited.set(true);
                }
            });
            let content = Cell::new(Some(content));
            let panel = dynamic(
                move || visited.get(),
                move |shown| match shown.then(|| content.take()).flatten() {
                    Some(content) => content(),
                    None => empty().into_any(),
                },
            )
            .into_any();
            panels.push(panel);
        }

        let list = row(titles).style(strip_style).build();
        let tab_list = Element::new(NewWidget::new(InteractWidget::new(
            list.widget,
            Role::TabList,
            InteractFlags::default(),
            InteractState::default(),
        )));
        let panel = switcher(
            move || {
                selected
                    .with(|s| keys.iter().position(|k| k == s))
                    .unwrap_or(0)
            },
            panels,
        )
        .build();
        let panel = Element::new(NewWidget::new(InteractWidget::new(
            panel.widget,
            Role::TabPanel,
            InteractFlags::default(),
            InteractState::default(),
        )));
        column((
            // A strip that doesn't fit scrolls sideways instead of widening its container.
            column((
                crate::widgets::scroll(tab_list).horizontal(),
                crate::widgets::divider(),
            )),
            panel.flex(1.0),
        ))
        .style(|s| s.gap(crate::space(8.0)))
        .build()
    }
}

// --- MARK: Dynamic tabs

/// Tabs over a changing list of items, like editor or browser tabs: `items` are the open
/// tabs, `key` identifies an item, `title` and `content` build its tab and panel, and
/// `selected` holds the shown tab's key. Panels are built when first shown and kept until
/// their tab goes away. If the selected tab disappears, its neighbor is selected.
///
/// ```ignore
/// ui! {
///     dynamic_tabs(
///         move || docs.get(),
///         |d: &Doc| d.id,
///         |d: &Doc| d.title.clone(),
///         |d: Doc| editor(d),
///         current,
///         on_close: move |id| docs.update(|v| v.retain(|d| d.id != id)),
///         on_add: move || docs.update(|v| v.push(Doc::new())),
///     )
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// dynamic_tabs(
///     move || docs.get(),
///     |d: &Doc| d.id,
///     |d: &Doc| d.title.clone(),
///     |d: Doc| editor(d),
///     current,
/// )
/// .on_close(move |id| docs.update(|v| v.retain(|d| d.id != id)))
/// .on_add(move || docs.update(|v| v.push(Doc::new())))
/// .on_reorder(move |from, to| docs.update(|v| { let d = v.remove(from); v.insert(to, d); }))
/// ```
pub fn dynamic_tabs<T, K, V>(
    items: impl Fn() -> Vec<T> + 'static,
    key: impl Fn(&T) -> K + 'static,
    title: impl Fn(&T) -> String + 'static,
    content: impl Fn(T) -> V + 'static,
    selected: Signal<Option<K>>,
) -> DynamicTabsView<T, K>
where
    T: Clone + 'static,
    K: Clone + PartialEq + std::hash::Hash + Eq + 'static,
    V: View,
{
    DynamicTabsView {
        items: Rc::new(items),
        key: Rc::new(key),
        title: Rc::new(title),
        content: Rc::new(move |item| content(item).into_any()),
        selected,
        on_close: None,
        on_add: None,
        on_reorder: None,
    }
}

type ItemsFn<T> = Rc<dyn Fn() -> Vec<T>>;
type KeyFn<T, K> = Rc<dyn Fn(&T) -> K>;

/// Dynamic tabs; see [`dynamic_tabs`].
pub struct DynamicTabsView<T, K> {
    items: ItemsFn<T>,
    key: KeyFn<T, K>,
    title: Rc<dyn Fn(&T) -> String>,
    content: Rc<dyn Fn(T) -> AnyView>,
    selected: Signal<Option<K>>,
    on_close: Option<Rc<dyn Fn(K)>>,
    on_add: Option<Rc<dyn Fn()>>,
    on_reorder: Option<Rc<dyn Fn(usize, usize)>>,
}

impl<T, K> DynamicTabsView<T, K> {
    /// Shows a close button on each tab; `f` should remove the item.
    pub fn on_close(mut self, f: impl Fn(K) + 'static) -> Self {
        self.on_close = Some(Rc::new(f));
        self
    }

    /// Shows a "+" button after the tabs.
    pub fn on_add(mut self, f: impl Fn() + 'static) -> Self {
        self.on_add = Some(Rc::new(f));
        self
    }

    /// Lets the user drag tabs to reorder them; `f(from, to)` should move the item.
    pub fn on_reorder(mut self, f: impl Fn(usize, usize) + 'static) -> Self {
        self.on_reorder = Some(Rc::new(f));
        self
    }
}

/// The drag payload when reordering tabs: the dragged tab's position.
#[derive(Clone, Copy, Debug)]
struct DraggedTab(usize);

impl<T, K> View for DynamicTabsView<T, K>
where
    T: Clone + 'static,
    K: Clone + PartialEq + std::hash::Hash + Eq + 'static,
{
    fn build(self) -> Element {
        let (items, key, selected) = (self.items, self.key, self.selected);
        let keys = {
            let (items, key) = (items.clone(), key.clone());
            Memo::new(move || items().iter().map(|i| key(i)).collect::<Vec<K>>())
        };

        // Keep a valid selection: a closed tab's neighbor takes over.
        let last_index = StoredValue::new(0usize);
        Effect::new(move || {
            let keys = keys.get();
            let current = selected.get();
            deltaui_reactive::untrack(|| {
                match current.and_then(|k| keys.iter().position(|x| *x == k)) {
                    Some(i) => last_index.update_value(|l| *l = i),
                    None => {
                        let fallback =
                            keys.get(last_index.get_value().min(keys.len().saturating_sub(1)));
                        if fallback.is_some() || selected.with_untracked(|s| s.is_some()) {
                            selected.set(fallback.cloned());
                        }
                    }
                }
            });
        });

        // --- The tab strip
        let (on_close, on_reorder) = (self.on_close, self.on_reorder);
        let title = self.title;
        let strip_items = items.clone();
        let strip_key = key.clone();
        let tab_key = key.clone();
        let strip = crate::control::for_each(
            move || strip_items(),
            move |item: &T| strip_key(item),
            move |item: T| {
                let k = tab_key(&item);
                let is_selected = {
                    let k = k.clone();
                    move || selected.with(|s| s.as_ref() == Some(&k))
                };
                let title_text = title(&item);
                let close = on_close.clone().map(|close| {
                    let k = k.clone();
                    button(crate::widgets::icon_sized(
                        crate::widgets::Icon::Close,
                        12.0,
                    ))
                    .on_click(move || close(k.clone()))
                    .style(|s| {
                        s.padding(crate::space(2.0))
                            .background(masonry::peniko::Color::TRANSPARENT)
                            .border_color(masonry::peniko::Color::TRANSPARENT)
                            .color(theme().text_muted)
                            .hovered(|s| s.background(theme().control_hover))
                    })
                    .label(crate::i18n::ui("close"))
                    .tooltip(crate::i18n::ui("close"))
                });
                let label = column((
                    row((text(title_text), close)).style(|s| {
                        s.gap(crate::space(6.0)).padding_each(
                            crate::space(6.0),
                            crate::space(8.0),
                            crate::space(6.0),
                            crate::space(12.0),
                        )
                    }),
                    container(empty()).style({
                        let is_selected = is_selected.clone();
                        move |s| tab_indicator_style(s, is_selected())
                    }),
                ))
                .build();
                let id = LazyId::new();
                let initial = {
                    let is_selected = is_selected.clone();
                    bind_widget::<InteractWidget, _>(
                        &id,
                        move || InteractState {
                            selected: Some(is_selected()),
                            ..InteractState::default()
                        },
                        InteractWidget::set_state,
                    )
                };
                let widget = NewWidget::new(InteractWidget::new(
                    label.widget,
                    Role::Tab,
                    InteractFlags {
                        focusable: true,
                        activate: true,
                        nav_keys: true,
                        ..InteractFlags::default()
                    },
                    initial,
                ));
                let tab_id = widget.id();
                id.set(tab_id);
                let select_key = k.clone();
                bridge::on_typed_action::<InteractAction>(tab_id, move |action| {
                    let keys = keys.get_untracked();
                    let Some(index) = keys.iter().position(|x| *x == select_key) else {
                        return;
                    };
                    let target = match action {
                        InteractAction::Activate(_) => index,
                        InteractAction::Nav(NavKey::Left) => (index + keys.len() - 1) % keys.len(),
                        InteractAction::Nav(NavKey::Right) => (index + 1) % keys.len(),
                        InteractAction::Nav(NavKey::Home) => 0,
                        InteractAction::Nav(NavKey::End) => keys.len() - 1,
                        _ => return,
                    };
                    selected.set(Some(keys[target].clone()));
                });
                let tab = Element::new(widget).style({
                    let is_selected = is_selected.clone();
                    move |s| tab_style(s, is_selected())
                });
                match &on_reorder {
                    Some(reorder) => {
                        let (reorder, drag_key, drop_key) = (reorder.clone(), k.clone(), k);
                        let position =
                            move |k: &K| keys.with_untracked(|v| v.iter().position(|x| x == k));
                        tab.draggable(move || DraggedTab(position(&drag_key).unwrap_or(0)))
                            .drop_target(move |dragged: DraggedTab| {
                                if let Some(to) = position(&drop_key)
                                    && dragged.0 != to
                                {
                                    reorder(dragged.0, to);
                                }
                            })
                            .into_any()
                    }
                    None => tab.into_any(),
                }
            },
        )
        .horizontal();
        let add = self.on_add.map(|add| {
            button(text("+"))
                .on_click(move || add())
                .style(|s| {
                    s.padding_xy(crate::space(8.0), crate::space(2.0))
                        .background(masonry::peniko::Color::TRANSPARENT)
                        .border_color(masonry::peniko::Color::TRANSPARENT)
                        .hovered(|s| s.background(theme().control_hover))
                })
                .label(crate::i18n::ui("new_tab"))
                .tooltip(crate::i18n::ui("new_tab"))
        });
        let tab_list = Element::new(NewWidget::new(InteractWidget::new(
            row((strip, add)).style(strip_style).build().widget,
            Role::TabList,
            InteractFlags::default(),
            InteractState::default(),
        )));

        // --- The panels: one per open tab, built on first show, in a keyed stack.
        let content = self.content;
        let panel_keys: Rc<RefCell<Vec<(K, Owner)>>> = Rc::default();
        let stack = NewWidget::new(IndexedStack::new());
        let stack_id = stack.id();
        let parent = Owner::current();
        let cleanup_keys = panel_keys.clone();
        deltaui_reactive::on_cleanup(move || {
            for (_, owner) in cleanup_keys.borrow_mut().drain(..) {
                owner.dispose();
            }
        });
        Effect::new(move || {
            let current_items = items();
            let current = selected.get();
            deltaui_reactive::untrack(|| {
                let mut panels = panel_keys.borrow_mut();
                let open: Vec<K> = current_items.iter().map(|i| key(i)).collect();
                // Closed tabs: remove their panels.
                let mut removed = Vec::new();
                let mut i = 0;
                while i < panels.len() {
                    if open.contains(&panels[i].0) {
                        i += 1;
                    } else {
                        let (_, owner) = panels.remove(i);
                        owner.dispose();
                        removed.push(i);
                    }
                }
                // The selected tab's panel, built on first show.
                let mut added = None;
                if let Some(k) = &current
                    && !panels.iter().any(|(x, _)| x == k)
                    && let Some(item) = current_items.iter().find(|i| key(i) == *k)
                {
                    let owner = match parent {
                        Some(p) if !p.is_disposed() => p.with(Owner::new),
                        _ => Owner::new_root(),
                    };
                    let element = owner.with(|| content(item.clone()).build());
                    panels.push((k.clone(), owner));
                    added = Some(element);
                }
                let active = current.and_then(|k| panels.iter().position(|(x, _)| *x == k));
                let added = std::cell::Cell::new(added);
                bridge::queue_edit::<IndexedStack>(stack_id, move |mut stack| {
                    for index in removed {
                        IndexedStack::remove(&mut stack, index);
                    }
                    if let Some(element) = added.take() {
                        IndexedStack::add(&mut stack, element.widget, ());
                    }
                    if let Some(active) = active {
                        IndexedStack::set_active_child(&mut stack, active);
                    }
                });
            });
        });
        let panel = Element::new(NewWidget::new(InteractWidget::new(
            Element::new(stack).widget,
            Role::TabPanel,
            InteractFlags::default(),
            InteractState::default(),
        )));
        column((
            // A strip that doesn't fit scrolls sideways instead of widening its container.
            column((
                crate::widgets::scroll(tab_list).horizontal(),
                crate::widgets::divider(),
            )),
            panel.flex(1.0),
        ))
        .style(|s| s.gap(crate::space(8.0)))
        .build()
    }
}
