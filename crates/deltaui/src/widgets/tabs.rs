//! Tabs: a row of tab titles and the content of the selected one.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use accesskit::Role;
use deltaui_reactive::{Effect, Memo, Signal, StoredValue};
use taffy::NodeId;

use crate::control::dynamic;
use crate::theme::theme;
use crate::tree::with_tree;
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::{
    InteractAction, InteractFlags, InteractState, NavKey, button, column, container, empty,
    interact, row, switcher, text,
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
        .when_hovered(|s| s.background(t.control_hover).color(t.text))
        .transition(t.motion.state);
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
    let s = s.height(2.0).radius(1.0);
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
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn general_settings() -> impl View { text("General") }
/// # fn network_settings() -> impl View { text("Network") }
/// # fn main() { let _ = {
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
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn general_settings() -> impl View { text("General") }
/// # fn network_settings() -> impl View { text("Network") }
/// # fn main() { let _ = {
/// #[derive(Clone, Copy, PartialEq, Debug)]
/// enum TabEntries {
///     General,
///     Network,
/// }
/// let tab = signal(TabEntries::General);
/// tabs(tab)
///     .tab(TabEntries::General, "General", general_settings)
///     .tab(TabEntries::Network, "Network", network_settings)
/// # }; }
/// ```
///
/// A tab's content is built the first time it's shown and kept afterwards (switching back
/// keeps scroll positions and input). Arrow keys, Home and End move between the tabs.
pub fn tabs<K: Clone + PartialEq + 'static>(selected: Signal<K>) -> TabsView<K> {
    TabsView {
        mods: Default::default(),
        selected,
        tabs: Vec::new(),
    }
}

/// Tabs; see [`tabs`].
pub struct TabsView<K> {
    selected: Signal<K>,
    tabs: Vec<TabEntry<K>>,
    mods: crate::view::Mods,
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

impl<K: Clone + PartialEq + 'static> crate::view::Widget for TabsView<K> {
    fn build_node(self) -> Element {
        let selected = self.selected;
        let count = self.tabs.len();
        let keys: Rc<Vec<K>> = Rc::new(self.tabs.iter().map(|(k, ..)| k.clone()).collect());
        let ids: Rc<Vec<Cell<Option<NodeId>>>> =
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
            let ids_action = ids.clone();
            let keys_action = keys.clone();
            let element = interact(
                label,
                Role::Tab,
                InteractFlags {
                    focusable: true,
                    activate: true,
                    nav_keys: true,
                    ..Default::default()
                },
                InteractState {
                    selected: Some(false),
                    ..Default::default()
                },
                move |action| {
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
                        crate::input::focus(id);
                    }
                },
            );
            ids[index].set(Some(element.id));
            titles.push(
                element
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
        let tab_list = interact(
            list,
            Role::TabList,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        );
        let panel = switcher(
            move || {
                selected
                    .with(|s| keys.iter().position(|k| k == s))
                    .unwrap_or(0)
            },
            panels,
        )
        .build();
        let panel = interact(
            panel,
            Role::TabPanel,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        );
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

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[K: Clone + PartialEq + 'static] TabsView<K>);

// --- MARK: Dynamic tabs

/// Tabs over a changing list of items, like editor or browser tabs: `items` are the open
/// tabs, `key` identifies an item, `title` and `content` build its tab and panel, and
/// `selected` holds the shown tab's key. A tab's text follows the signals `title` reads.
/// Panels are built when first shown and kept until
/// their tab goes away. If the selected tab disappears, its neighbor is selected.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Clone)] struct Doc { id: u32, title: String }
/// # impl Doc { fn new() -> Self { Doc { id: 0, title: String::new() } } }
/// # fn editor(d: Doc) -> impl View { text(d.title) }
/// # fn main() { let _ = {
/// # let docs = signal(Vec::<Doc>::new());
/// # let current = signal(None::<u32>);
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
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Clone)] struct Doc { id: u32, title: String }
/// # impl Doc { fn new() -> Self { Doc { id: 0, title: String::new() } } }
/// # fn editor(d: Doc) -> impl View { text(d.title) }
/// # fn main() { let _ = {
/// # let docs = signal(Vec::<Doc>::new());
/// # let current = signal(None::<u32>);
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
/// # }; }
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
        mods: Default::default(),
        items: Rc::new(items),
        key: Rc::new(key),
        title: Rc::new(title),
        content: Rc::new(move |item| content(item).into_any()),
        selected,
        icon: None,
        compact: false,
        tab_width: None,
        leading: None,
        on_close: None,
        on_add: None,
        on_reorder: None,
        accepts: Vec::new(),
    }
}

/// How long another kind of drag is held over a tab until that tab shows.
const SPRING: Duration = Duration::from_millis(600);

/// Makes a view take one more kind of drag: what is dropped goes to the app with the
/// position asked for then. The signal tells whether such a drag is held over the view.
type AcceptFn = Rc<dyn Fn(AnyView, Rc<dyn Fn() -> usize>, Signal<bool>) -> AnyView>;

type ItemsFn<T> = Rc<dyn Fn() -> Vec<T>>;
type KeyFn<T, K> = Rc<dyn Fn(&T) -> K>;
type TabIconFn<T> = Rc<dyn Fn(&T) -> crate::widgets::Icon>;

/// Dynamic tabs; see [`dynamic_tabs`].
pub struct DynamicTabsView<T, K> {
    items: ItemsFn<T>,
    key: KeyFn<T, K>,
    title: Rc<dyn Fn(&T) -> String>,
    content: Rc<dyn Fn(T) -> AnyView>,
    selected: Signal<Option<K>>,
    icon: Option<TabIconFn<T>>,
    compact: bool,
    tab_width: Option<f64>,
    leading: Option<AnyView>,
    on_close: Option<Rc<dyn Fn(K)>>,
    on_add: Option<Rc<dyn Fn()>>,
    on_reorder: Option<Rc<dyn Fn(usize, usize)>>,
    accepts: Vec<AcceptFn>,
    mods: crate::view::Mods,
}

impl<T, K: 'static> DynamicTabsView<T, K> {
    /// Shows an icon before each tab's title. It follows the signals `f` reads.
    /// [`Icon::None`](crate::Icon::None) keeps the space empty.
    pub fn icon(mut self, f: impl Fn(&T) -> crate::widgets::Icon + 'static) -> Self {
        self.icon = Some(Rc::new(f));
        self
    }

    /// A lower strip, for tools where every row of the content counts, such as a terminal
    /// or an editor.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// Makes every tab this wide, in logical pixels, however long its title is: a title
    /// without the room is cut off with "…", and the close button stays at the tab's end.
    /// Without it each tab is as wide as what it shows. Either way, a strip that doesn't
    /// fit scrolls.
    pub fn tab_width(mut self, px: f64) -> Self {
        self.tab_width = Some(px);
        self
    }

    /// Puts a view before the tabs, such as a button that opens a drawer. It stays where it
    /// is while the strip scrolls.
    pub fn leading(mut self, view: impl View + 'static) -> Self {
        self.leading = Some(view.into_any());
        self
    }

    /// Shows a close button on each tab; `f` should remove the item.
    pub fn on_close(mut self, f: impl FnMut(K) + 'static) -> Self {
        self.on_close = Some(crate::util::shared1(f));
        self
    }

    /// Shows a "+" button after the tabs.
    pub fn on_add(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_add = Some(crate::util::shared0(f));
        self
    }

    /// Lets the user drag tabs to reorder them; `f(from, to)` should move the item. While
    /// dragged, a tab's icon and title follow the pointer, and the tab it would go to is
    /// highlighted. Other places can take a dragged tab too: see [`DraggedTab`].
    pub fn on_reorder(mut self, f: impl FnMut(usize, usize) + 'static) -> Self {
        self.on_reorder = Some(crate::util::shared2(f));
        self
    }

    /// Lets drags of `P` from elsewhere be dropped onto the tab strip, such as a part of a
    /// tab's content that is to get a tab of its own. `f(payload, index)` gets the position
    /// of the tab it was dropped on, or the number of tabs if it was dropped beside them.
    /// Held over a tab for a moment, such a drag shows that tab, so that it can go on into
    /// its content. Can be called for several types.
    pub fn on_drop_into_strip<P: Clone + 'static>(
        mut self,
        f: impl FnMut(P, usize) + 'static,
    ) -> Self {
        let f = crate::util::shared2(f);
        self.accepts.push(Rc::new(move |view: AnyView, at, over| {
            let f = f.clone();
            view.drop_target(move |payload: P| f(payload, at()))
                .drag_over(over)
                .into_any()
        }));
        self
    }
}

/// What is dragged when a tab of [`dynamic_tabs`] with
/// [`on_reorder`](DynamicTabsView::on_reorder) is: the tab's key. A
/// [`drop_target`](crate::ViewExt::drop_target) of this type can take it, such as to put one
/// tab's content beside another's, and [`dragged`](crate::dragged) tells which tab is on
/// its way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraggedTab<K> {
    pub key: K,
}

/// What follows the pointer while a tab is dragged.
fn drag_card<T: Clone + 'static>(
    title: Rc<dyn Fn(&T) -> String>,
    icon_of: Option<TabIconFn<T>>,
    item: T,
) -> AnyView {
    let leading = icon_of.map(|of| {
        let item = item.clone();
        crate::widgets::icon(move || of(&item)).size(14.0)
    });
    row((leading, text(move || title(&item))))
        .align(crate::widgets::Align::Center)
        .style(|s| {
            let t = theme();
            let s = s
                .gap(crate::space(6.0))
                .padding_xy(crate::space(12.0), crate::space(6.0))
                .background(t.surface)
                .border(crate::theme::border_width(), t.border)
                .rounded_large()
                .shadow_of(crate::theme::shadow_medium())
                .color(t.text);
            crate::theme::popup_style(s)
        })
        .into_any()
}

impl<T: Clone + 'static, K: Clone + PartialEq + std::hash::Hash + Eq + 'static> crate::view::Widget
    for DynamicTabsView<T, K>
{
    fn build_node(self) -> Element {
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
        let (title, tab_icon, compact) = (self.title, self.icon, self.compact);
        let tab_width = self.tab_width;
        let strip_items = items.clone();
        let strip_key = key.clone();
        let tab_key = key.clone();
        let accepts = self.accepts;
        let tab_accepts = accepts.clone();
        let strip = crate::control::for_each(
            move || strip_items(),
            move |item: &T| strip_key(item),
            move |item: T| {
                let k = tab_key(&item);
                let is_selected = {
                    let k = k.clone();
                    move || selected.with(|s| s.as_ref() == Some(&k))
                };
                let title_text = {
                    let (title, item) = (title.clone(), item.clone());
                    move || title(&item)
                };
                let preview = {
                    let (title, icon_of, item) = (title.clone(), tab_icon.clone(), item.clone());
                    move || drag_card(title.clone(), icon_of.clone(), item.clone())
                };
                let leading = tab_icon.clone().map(|of| {
                    let item = item.clone();
                    crate::widgets::icon(move || of(&item)).size(14.0)
                });
                let close = on_close.clone().map(|close| {
                    let k = k.clone();
                    button(crate::widgets::icon(crate::widgets::Icon::Close).size(12.0))
                        .on_click(move || close(k.clone()))
                        .style(|s| {
                            s.padding(crate::space(2.0))
                                .min_height(0.0)
                                .background(peniko::Color::TRANSPARENT)
                                .border_color(peniko::Color::TRANSPARENT)
                                .color(theme().text_muted)
                                .when_hovered(|s| s.background(theme().control_hover))
                        })
                        .label(crate::i18n::ui("close"))
                        .tooltip(crate::i18n::ui("close"))
                });
                let label = column((
                    row((
                        leading,
                        // In a tab of a fixed width it takes what the others leave.
                        match tab_width {
                            Some(_) => text(title_text).flex(1.0).into_any(),
                            None => text(title_text).into_any(),
                        },
                        close,
                    ))
                    .align(crate::widgets::Align::Center)
                    .style(move |s| {
                        let around = crate::space(if compact { 4.0 } else { 6.0 });
                        s.gap(crate::space(6.0)).padding_each(
                            around,
                            crate::space(8.0),
                            around,
                            crate::space(12.0),
                        )
                    }),
                    container(empty()).style({
                        let is_selected = is_selected.clone();
                        move |s| tab_indicator_style(s, is_selected())
                    }),
                ))
                .style(move |s| if compact { s.gap(0.0) } else { s })
                .build();
                let select_key = k.clone();
                let element = interact(
                    label,
                    Role::Tab,
                    InteractFlags {
                        focusable: true,
                        activate: true,
                        nav_keys: true,
                        ..Default::default()
                    },
                    InteractState {
                        selected: Some(false),
                        ..Default::default()
                    },
                    move |action| {
                        let keys = keys.get_untracked();
                        let Some(index) = keys.iter().position(|x| *x == select_key) else {
                            return;
                        };
                        let target = match action {
                            InteractAction::Activate(_) => index,
                            InteractAction::Nav(NavKey::Left) => {
                                (index + keys.len() - 1) % keys.len()
                            }
                            InteractAction::Nav(NavKey::Right) => (index + 1) % keys.len(),
                            InteractAction::Nav(NavKey::Home) => 0,
                            InteractAction::Nav(NavKey::End) => keys.len() - 1,
                            _ => return,
                        };
                        selected.set(Some(keys[target].clone()));
                    },
                );
                // A tab that gets selected, new ones included, is scrolled to.
                let node = element.id;
                {
                    let is_selected = is_selected.clone();
                    Effect::new(move || {
                        if is_selected() {
                            with_tree(|t| t.reveal_nearest_after_layout.push(node));
                        }
                    });
                }
                // Whether another tab is held over this one.
                let over = Signal::new(false);
                // And whether something else the strip takes is.
                let held: Vec<Signal<bool>> =
                    tab_accepts.iter().map(|_| Signal::new(false)).collect();
                let own_key = k.clone();
                let tab = element.style({
                    let (is_selected, own) = (is_selected.clone(), k.clone());
                    let held = held.clone();
                    move |s| {
                        let s = tab_style(s, is_selected());
                        let s = match tab_width {
                            Some(px) => s.width(px).min_width(px),
                            None => s,
                        };
                        let another = over.get()
                            && crate::widgets::dragged::<DraggedTab<K>>()
                                .is_some_and(|d| d.key != own);
                        // All are read, so that the style follows each.
                        let foreign = held.iter().fold(false, |any, h| h.get() | any);
                        if another || foreign {
                            let t = theme();
                            s.background(t.control_hover).color(t.text)
                        } else {
                            s
                        }
                    }
                });
                let tab = match &on_reorder {
                    Some(reorder) => {
                        let (reorder, drag_key, drop_key) = (reorder.clone(), k.clone(), k);
                        let position =
                            move |k: &K| keys.with_untracked(|v| v.iter().position(|x| x == k));
                        tab.draggable(move || DraggedTab {
                            key: drag_key.clone(),
                        })
                        .drag_preview(preview)
                        .drop_target(move |dragged: DraggedTab<K>| {
                            if let Some(from) = position(&dragged.key)
                                && let Some(to) = position(&drop_key)
                                && from != to
                            {
                                reorder(from, to);
                            }
                        })
                        .drag_over(over)
                        .into_any()
                    }
                    None => tab.into_any(),
                };
                tab_accepts
                    .iter()
                    .zip(held)
                    .fold(tab, |tab, (accept, held)| {
                        // The timer goes with the effect, so leaving the tab stops it.
                        let own = own_key.clone();
                        Effect::new(move || {
                            if held.get() {
                                let own = own.clone();
                                crate::reactive::timeout(SPRING, move || selected.set(Some(own)));
                            }
                        });
                        let own = own_key.clone();
                        let at = move || {
                            keys.with_untracked(|v| {
                                v.iter().position(|x| *x == own).unwrap_or(v.len())
                            })
                        };
                        accept(tab, Rc::new(at), held)
                    })
            },
        )
        .horizontal();
        let add = self.on_add.map(|add| {
            button(text("+"))
                .on_click(move || add())
                .style(|s| {
                    s.padding_xy(crate::space(8.0), crate::space(2.0))
                        .min_height(0.0)
                        .background(peniko::Color::TRANSPARENT)
                        .border_color(peniko::Color::TRANSPARENT)
                        .when_hovered(|s| s.background(theme().control_hover))
                })
                .label(crate::i18n::ui("new_tab"))
                .tooltip(crate::i18n::ui("new_tab"))
        });
        let tab_list = interact(
            row((strip, add)).style(strip_style).build(),
            Role::TabList,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        );

        // --- The panels: one per open tab, built on first show, kept until the tab goes away.
        let content = self.content;
        let opened: Signal<Vec<(K, T)>> = Signal::new(Vec::new());
        Effect::new(move || {
            let current_items = items();
            let current = selected.get();
            deltaui_reactive::untrack(|| {
                let open: Vec<K> = current_items.iter().map(|i| key(i)).collect();
                opened.update(|v| v.retain(|(k, _)| open.contains(k)));
                if let Some(k) = current
                    && !opened.with_untracked(|v| v.iter().any(|(x, _)| *x == k))
                    && let Some(item) = current_items.iter().find(|i| key(i) == k)
                {
                    opened.update(|v| v.push((k, item.clone())));
                }
            });
        });
        let panels = crate::control::for_each(
            move || opened.get(),
            |(k, _): &(K, T)| k.clone(),
            move |(k, item): (K, T)| {
                let element = content(item).build();
                let node = element.id;
                Effect::new(move || {
                    let shown = selected.with(|s| s.as_ref() == Some(&k));
                    with_tree(|t| {
                        if t.exists(node) {
                            t.set_displayed(node, shown);
                        }
                    });
                });
                element
            },
        );
        let panel = interact(
            column((panels,))
                .style(|s| s.fill_width().fill_height())
                .build(),
            Role::TabPanel,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        );
        // A strip that doesn't fit scrolls sideways instead of widening its container.
        let strip = crate::widgets::scroll(tab_list).horizontal();
        let strip = match self.leading {
            Some(leading) => row((leading, strip.flex(1.0)))
                .align(crate::widgets::Align::Center)
                .style(|s| s.gap(0.0).fill_width())
                .into_any(),
            None => strip.into_any(),
        };
        let top = column((strip, crate::widgets::divider()))
            .style(move |s| if compact { s.gap(0.0) } else { s });
        // The room beside the tabs: what is dropped there goes after them.
        let top = accepts.iter().fold(top.into_any(), |top, accept| {
            let held = Signal::new(false);
            let end = move || keys.with_untracked(Vec::len);
            let top = top.style(move |s| {
                if held.get() {
                    s.background(theme().control_hover)
                } else {
                    s
                }
            });
            accept(top.into_any(), Rc::new(end), held)
        });
        column((top, panel.flex(1.0)))
            .style(|s| s.gap(crate::space(8.0)))
            .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[T: Clone + 'static, K: Clone + PartialEq + std::hash::Hash + Eq + 'static] DynamicTabsView<T, K>);
