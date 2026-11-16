//! Segmented controls, toolbars (with an overflow menu), status bars and sidebar navigation.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use accesskit::Role;
use deltaui_reactive::Signal;
use taffy::NodeId;

use crate::theme::theme;
use crate::tree::with_tree;
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::menu::{Menu, MenuAnchor, menu, menu_item, menu_layer};
use crate::widgets::{
    DropdownOption, Icon, InteractAction, InteractFlags, InteractState, NavKey, column, icon,
    interact, row, text, vertical_divider,
};

fn flat_button(s: crate::Style) -> crate::Style {
    let t = theme();
    s.padding(crate::space(6.0))
        .rounded()
        .background(peniko::Color::TRANSPARENT)
        .border(0.0, peniko::Color::TRANSPARENT)
        .when_hovered(|s| s.background(t.control_hover))
        .when_pressed(|s| s.background(t.control_active))
        .border(crate::theme::border_width(), peniko::Color::TRANSPARENT)
        .when_focused(|s| s.border_color(t.focus))
}

// --- MARK: Segmented control

/// A row of mutually exclusive buttons ("List | Grid", alignment). Options are
/// `(value, label)` pairs or [`DropdownOption`]s (an icon with an empty label makes an
/// icon-only segment; its label-less tooltip comes from [`SegmentedView::tooltips`]).
/// Left and right arrow keys change the value.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let view = signal("list");
/// ui! {
///     segmented(view, [("list", "List"), ("grid", "Grid")])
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
/// # fn main() { let _ = {
/// # let view = signal("list");
/// segmented(view, [("list", "List"), ("grid", "Grid")])
/// # }; }
/// ```
pub fn segmented<T: Clone + PartialEq + 'static>(
    value: impl Into<deltaui_reactive::Binding<T>>,
    options: impl IntoIterator<Item = impl Into<DropdownOption<T>>>,
) -> SegmentedView<T> {
    let value: deltaui_reactive::Binding<T> = value.into();
    SegmentedView {
        mods: Default::default(),
        value,
        options: options.into_iter().map(Into::into).collect(),
        tooltips: Vec::new(),
    }
}

/// A segmented control; see [`segmented`].
pub struct SegmentedView<T> {
    value: deltaui_reactive::Binding<T>,
    options: Vec<DropdownOption<T>>,
    tooltips: Vec<String>,
    mods: crate::view::Mods,
}

impl<T: Clone + PartialEq + 'static> SegmentedView<T> {
    /// Called when the user changes the value, with the chosen option. The bound value is set first;
    /// changes made to it from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut(T) + 'static) -> Self {
        self.value = self.value.on_set(f);
        self
    }
}

impl<T> SegmentedView<T> {
    /// Tooltips for the segments, in order (useful for icon-only segments).
    pub fn tooltips(mut self, tooltips: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.tooltips = tooltips.into_iter().map(Into::into).collect();
        self
    }
}

impl<T: Clone + PartialEq + 'static> crate::view::Widget for SegmentedView<T> {
    fn base_style(&self) -> Option<crate::view::BaseStyle> {
        Some(Rc::new(|s| {
            let t = theme();
            s.padding(crate::space(2.0))
                .rounded_large()
                .background(t.control)
                .border(crate::theme::border_width(), t.border)
        }))
    }

    fn build_node(self) -> Element {
        let value = self.value;
        let options = Rc::new(self.options);
        let count = options.len();
        let ids: Rc<Vec<Cell<Option<NodeId>>>> =
            Rc::new((0..count).map(|_| Cell::new(None)).collect());
        let mut segments = Vec::new();
        for (index, option) in options.iter().enumerate() {
            let is_selected = {
                let options = options.clone();
                move || value.with(|v| *v == options[index].value)
            };
            let content = row((
                option.icon.clone().map(icon),
                (!option.label.is_empty()).then(|| text(option.label.clone())),
            ))
            .style(|s| s.gap(crate::space(6.0)))
            .build();
            let (options_action, ids_action) = (options.clone(), ids.clone());
            let element = interact(
                content,
                Role::RadioButton,
                InteractFlags {
                    focusable: true,
                    activate: true,
                    nav_keys: true,
                    ..Default::default()
                },
                InteractState {
                    checked: Some(false),
                    ..Default::default()
                },
                move |action| {
                    let enabled = |i: usize| !options_action[i].disabled;
                    let target = match action {
                        InteractAction::Activate(_) => Some(index),
                        InteractAction::Nav(NavKey::Left | NavKey::Up) => (1..count)
                            .map(|d| (index + count - d) % count)
                            .find(|&i| enabled(i)),
                        InteractAction::Nav(NavKey::Right | NavKey::Down) => (1..count)
                            .map(|d| (index + d) % count)
                            .find(|&i| enabled(i)),
                        _ => None,
                    };
                    if let Some(target) = target.filter(|&i| enabled(i)) {
                        value.set(options_action[target].value.clone());
                        if let Some(id) = ids_action[target].get() {
                            crate::input::focus(id);
                        }
                    }
                },
            );
            ids[index].set(Some(element.id));
            let disabled = option.disabled;
            let segment = element
                .style(move |s| {
                    let t = theme();
                    // Every segment has the same corners: the outer radius minus the padding.
                    let s = s
                        .padding_xy(crate::space(12.0), crate::space(5.0))
                        .radius((t.radius_large() - 2.0).max(0.0));
                    let s = if is_selected() {
                        s.background(t.accent).color(t.on_accent)
                    } else {
                        s.when_hovered(|s| s.background(t.control_hover))
                    };
                    s.border(crate::theme::border_width(), peniko::Color::TRANSPARENT)
                        .when_focused(|s| s.border_color(t.focus))
                })
                .disabled(move || disabled);
            segments.push(match self.tooltips.get(index) {
                Some(tip) => segment.tooltip(tip.clone()).into_any(),
                None => segment.into_any(),
            });
        }
        let group = row(segments).style(|s| s.gap(crate::space(2.0))).build();
        interact(
            group,
            Role::RadioGroup,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        )
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[T: Clone + PartialEq + 'static] SegmentedView<T>);

// --- MARK: Toolbar

enum ToolItem {
    Button {
        icon: Icon,
        label: String,
        on_click: Rc<dyn Fn()>,
        active: Option<Rc<dyn Fn() -> bool>>,
        show_label: bool,
    },
    Separator,
    Spacer,
    View(Box<dyn FnOnce() -> AnyView>),
}

/// A toolbar: icon buttons with tooltips, toggles, separators. Items that don't fit move
/// into a "⋯" menu at the end.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # const NEW: &str = "<svg/>";
/// # const SAVE: &str = "<svg/>";
/// # const BOLD: &str = "<svg/>";
/// # fn main() { let _ = {
/// # let (bold, query) = (signal(false), signal(String::new()));
/// # let new_file = || {};
/// # let save = || {};
/// ui! {
///     toolbar()
///         .button(Icon::svg(NEW), "New", new_file)
///         .button(Icon::svg(SAVE), "Save", save)
///         .separator()
///         .toggle(Icon::svg(BOLD), "Bold", bold)
///         .spacer()
///         .view(search_field(query))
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
/// # const NEW: &str = "<svg/>";
/// # const SAVE: &str = "<svg/>";
/// # const BOLD: &str = "<svg/>";
/// # fn main() { let _ = {
/// # let (bold, query) = (signal(false), signal(String::new()));
/// # let new_file = || {};
/// # let save = || {};
/// toolbar()
///     .button(Icon::svg(NEW), "New", new_file)
///     .button(Icon::svg(SAVE), "Save", save)
///     .separator()
///     .toggle(Icon::svg(BOLD), "Bold", bold)
///     .spacer()
///     .view(search_field(query))
/// # }; }
/// ```
pub fn toolbar() -> ToolbarView {
    ToolbarView {
        mods: Default::default(),
        items: Vec::new(),
    }
}

/// A toolbar; see [`toolbar`].
pub struct ToolbarView {
    items: Vec<ToolItem>,
    mods: crate::view::Mods,
}

impl ToolbarView {
    /// An icon button; `label` is its tooltip, screen-reader name and overflow-menu text.
    pub fn button(
        mut self,
        icon: impl Into<Icon>,
        label: impl Into<String>,
        on_click: impl FnMut() + 'static,
    ) -> Self {
        self.items.push(ToolItem::Button {
            icon: icon.into(),
            label: label.into(),
            on_click: crate::util::shared0(on_click),
            active: None,
            show_label: false,
        });
        self
    }

    /// Like [`button`](Self::button), with the label shown next to the icon.
    pub fn labeled(
        mut self,
        icon: impl Into<Icon>,
        label: impl Into<String>,
        on_click: impl FnMut() + 'static,
    ) -> Self {
        self.items.push(ToolItem::Button {
            icon: icon.into(),
            label: label.into(),
            on_click: crate::util::shared0(on_click),
            active: None,
            show_label: true,
        });
        self
    }

    /// A button that toggles `value` and looks pressed while it's `true`.
    pub fn toggle(
        mut self,
        icon: impl Into<Icon>,
        label: impl Into<String>,
        value: impl Into<deltaui_reactive::Binding<bool>>,
    ) -> Self {
        let value: deltaui_reactive::Binding<bool> = value.into();
        self.items.push(ToolItem::Button {
            icon: icon.into(),
            label: label.into(),
            on_click: Rc::new(move || value.update(|v| *v = !*v)),
            active: Some(Rc::new(move || value.get())),
            show_label: false,
        });
        self
    }

    /// A vertical separator line.
    pub fn separator(mut self) -> Self {
        self.items.push(ToolItem::Separator);
        self
    }

    /// Flexible space: later items go to the end.
    pub fn spacer(mut self) -> Self {
        self.items.push(ToolItem::Spacer);
        self
    }

    /// Any view (a search field, a dropdown). It hides when space runs out, but isn't in
    /// the overflow menu.
    pub fn view<V: View>(mut self, view: V) -> Self {
        self.items
            .push(ToolItem::View(Box::new(move || view.into_any())));
        self
    }
}

/// Overflow-menu entries for items that don't fit: (item index, entry).
type OverflowEntry = (
    usize,
    Icon,
    String,
    Rc<dyn Fn()>,
    Option<Rc<dyn Fn() -> bool>>,
);

impl crate::view::Widget for ToolbarView {
    fn base_style(&self) -> Option<crate::view::BaseStyle> {
        Some(Rc::new(|s| {
            s.fill_width()
                .padding_xy(crate::space(6.0), crate::space(4.0))
                .background(theme().surface)
        }))
    }

    fn build_node(self) -> Element {
        let mut children: Vec<Element> = Vec::new();
        let mut flexible: Vec<usize> = Vec::new();
        let mut entries: Vec<OverflowEntry> = Vec::new();
        for (index, item) in self.items.into_iter().enumerate() {
            let element = match item {
                ToolItem::Button {
                    icon: item_icon,
                    label,
                    on_click,
                    active,
                    show_label,
                } => {
                    entries.push((
                        index,
                        item_icon.clone(),
                        label.clone(),
                        on_click.clone(),
                        active.clone(),
                    ));
                    let content = row((icon(item_icon), show_label.then(|| text(label.clone()))))
                        .style(|s| s.gap(crate::space(6.0)));
                    let pressed = active.clone();
                    let button = crate::widgets::button(content)
                        .on_click(move || on_click())
                        .style(move |s| {
                            let on = pressed.as_ref().is_some_and(|p| p());
                            flat_button(s).when(on, |s| s.background(theme().control_active))
                        });
                    if show_label {
                        button.into_any()
                    } else {
                        button.tooltip(label).into_any()
                    }
                }
                // The space around the line is a wrapper's padding: padding on the line itself
                // would be filled with its color (a block instead of a line, VIS-10).
                ToolItem::Separator => row(vertical_divider().style(|s| s.height(20.0)))
                    .style(|s| s.padding_xy(crate::space(4.0), crate::space(0.0)))
                    .into_any(),
                ToolItem::Spacer => {
                    flexible.push(index);
                    crate::widgets::empty().into_any()
                }
                ToolItem::View(view) => view(),
            };
            children.push(element.build());
        }

        // The "⋯" button and its menu with the hidden buttons.
        let visible = Rc::new(Cell::new(children.len()));
        let menu_open = Signal::new(false);
        let more = crate::widgets::button(icon(Icon::ChevronDown))
            .on_click(move || menu_open.update(|o| *o = !*o))
            .style(flat_button)
            .label(crate::i18n::ui("more"))
            .tooltip(crate::i18n::ui("more"))
            .build();
        let more_id = more.id;
        let entries = Rc::new(entries);
        let (menu_entries, menu_visible) = (entries.clone(), visible.clone());
        menu_layer(
            menu_open,
            Rc::new(Cell::new(MenuAnchor::Below(more_id))),
            Rc::new(move || -> Menu {
                let hidden = menu_visible.get();
                menu_entries
                    .iter()
                    .filter(|(index, ..)| *index >= hidden)
                    .fold(menu(), |m, (_, item_icon, label, on_click, active)| {
                        let on_click = on_click.clone();
                        let entry = menu_item(label.clone()).icon(match active {
                            Some(active) if active() => Icon::Check,
                            _ => item_icon.clone(),
                        });
                        m.item(entry, move || on_click())
                    })
            }),
            None,
            Rc::new(Cell::new(false)),
        );

        // Children that don't fit are hidden after layout; the "more" button shows then.
        let count = children.len();
        let nodes: Vec<NodeId> = children.iter().map(|c| c.id).collect();
        let more_node = more.id;
        let bar = row((crate::widgets::empty(),)).build();
        let bar_node = bar.id;
        with_tree(|t| {
            t.set_clip(bar_node, true);
            let all: Vec<NodeId> = nodes
                .iter()
                .copied()
                .chain(std::iter::once(more_node))
                .collect();
            t.set_children(bar_node, &all);
            t.set_displayed(more_node, false);
            t.set_base(bar_node, |b| {
                b.gap = taffy::Size {
                    width: taffy::prelude::length(2.0),
                    height: taffy::prelude::length(0.0),
                };
                b.align_items = taffy::AlignItems::CENTER;
                b.min_size.width = taffy::prelude::length(0.0);
            });
            for (i, n) in nodes.iter().enumerate() {
                if flexible.contains(&i) {
                    t.set_spec(*n, |s| s.flex = Some(1.0));
                }
                t.set_base(*n, |b| b.flex_shrink = 0.0);
            }
        });
        let widths: Rc<RefCell<Vec<f64>>> = Rc::new(RefCell::new(vec![f64::NAN; count + 1]));
        let hook_visible = visible.clone();
        let hook = crate::tree::add_layout_hook(Rc::new(move || {
            with_tree(|t| {
                if !t.exists(bar_node) || t.window_of(bar_node).is_none() {
                    return false;
                }
                // The room inside the bar's padding.
                let pad = t.taffy.layout(bar_node).ok().map(|l| {
                    (l.padding.left + l.padding.right + l.border.left + l.border.right) as f64
                });
                let width = t.size_of(bar_node).0 as f64 - pad.unwrap_or(0.0);
                let gap = 2.0;
                let mut widths = widths.borrow_mut();
                let all: Vec<NodeId> = nodes
                    .iter()
                    .copied()
                    .chain(std::iter::once(more_node))
                    .collect();
                for (i, n) in all.iter().enumerate() {
                    if t.displayed(*n) {
                        widths[i] = t.size_of(*n).0 as f64;
                    }
                }
                // Not measured yet (never shown): show everything once, then decide.
                if widths.iter().any(|w| w.is_nan()) {
                    let mut changed = false;
                    for (i, n) in all.iter().enumerate() {
                        if widths[i].is_nan() && !t.displayed(*n) {
                            t.set_displayed(*n, true);
                            changed = true;
                        }
                    }
                    return changed;
                }
                let more_w = widths[count];
                let fixed: f64 = (0..count)
                    .filter(|i| !flexible.contains(i))
                    .map(|i| widths[i] + gap)
                    .sum();
                let mut visible_count = count;
                if fixed > width {
                    let mut used = more_w;
                    visible_count = 0;
                    for i in 0..count {
                        let w = if flexible.contains(&i) {
                            0.0
                        } else {
                            widths[i] + gap
                        };
                        if used + w > width {
                            break;
                        }
                        used += w;
                        visible_count = i + 1;
                    }
                }
                hook_visible.set(visible_count);
                let mut changed = false;
                for (i, n) in nodes.iter().enumerate() {
                    let want = i < visible_count;
                    if t.displayed(*n) != want {
                        t.set_displayed(*n, want);
                        changed = true;
                    }
                }
                let want_more = visible_count < count;
                if t.displayed(more_node) != want_more {
                    t.set_displayed(more_node, want_more);
                    changed = true;
                }
                changed
            })
        }));
        deltaui_reactive::on_cleanup(move || crate::tree::remove_layout_hook(hook));
        interact(
            bar,
            Role::Toolbar,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        )
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget ToolbarView);

// --- MARK: Status bar

crate::view::element_view!(
    /// What [`status_bar`] returns.
    StatusBarView
);

/// A thin bar for status information at the bottom of a window.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let count = signal(3);
/// ui! {
///     status_bar {
///         text("{count} items"),
///         spacer(),
///         text("UTF-8"),
///     }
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
/// # fn main() { let _ = {
/// # let count = signal(3);
/// status_bar((text(move || format!("{} items", count.get())), spacer(), text("UTF-8")))
/// # }; }
/// ```
pub fn status_bar<C: crate::view::ViewSeq>(children: C) -> StatusBarView {
    StatusBarView::new(move || {
        let bar = row(children)
            .style(|s| s.gap(crate::space(12.0)).fill_width())
            .build();
        interact(
            bar,
            Role::Status,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        )
        .style(|s| {
            let t = theme();
            s.fill_width()
                .padding_xy(crate::space(10.0), crate::space(3.0))
                .background(t.surface)
                .color(t.text_muted)
        })
        .build()
    })
}

// --- MARK: Sidebar navigation

type NavLabel = Rc<dyn Fn() -> String>;

/// A label that may be fixed or reactive, shared by the places that show it.
fn nav_label(label: impl IntoText) -> NavLabel {
    match label.into_text() {
        TextSource::Static(s) => Rc::new(move || s.to_string()),
        TextSource::Dynamic(f) => Rc::from(f),
    }
}

enum NavEntry<K> {
    Item(K, Option<Icon>, NavLabel),
    Section(NavLabel),
}

/// Sidebar navigation: items with icons, section titles, keyboard navigation, and a
/// collapsed mode showing only icons (with tooltips).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # const INBOX: &str = "<svg/>";
/// # const SEND: &str = "<svg/>";
/// # const TAG: &str = "<svg/>";
/// # #[derive(Clone, PartialEq)] enum Page { Inbox, Sent, Work }
/// # fn main() { let _ = {
/// # let (page, narrow) = (signal(Page::Inbox), signal(false));
/// ui! {
///     sidebar(page)
///         .item(Page::Inbox, Icon::svg(INBOX), "Inbox")
///         .item(Page::Sent, Icon::svg(SEND), "Sent")
///         .section("Labels")
///         .item(Page::Work, Icon::svg(TAG), "Work")
///         .collapsed(narrow)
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
/// # const INBOX: &str = "<svg/>";
/// # const SEND: &str = "<svg/>";
/// # const TAG: &str = "<svg/>";
/// # #[derive(Clone, PartialEq)] enum Page { Inbox, Sent, Work }
/// # fn main() { let _ = {
/// # let (page, narrow) = (signal(Page::Inbox), signal(false));
/// sidebar(page)
///     .item(Page::Inbox, Icon::svg(INBOX), "Inbox")
///     .item(Page::Sent, Icon::svg(SEND), "Sent")
///     .section("Labels")
///     .item(Page::Work, Icon::svg(TAG), "Work")
///     .collapsed(narrow)
/// # }; }
/// ```
pub fn sidebar<K: Clone + PartialEq + 'static>(selected: Signal<K>) -> SidebarView<K> {
    SidebarView {
        mods: Default::default(),
        selected,
        entries: Vec::new(),
        collapsed: None,
    }
}

/// Sidebar navigation driven by the router: the selected item is the current page and a
/// chosen item navigates ([`Router::push`](crate::router::Router::push)). The router stays
/// the only source of truth; there is no signal to keep in sync.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # const HOME: &str = "<svg/>";
/// # const KEY: &str = "<svg/>";
/// # #[derive(Clone, PartialEq)] enum Page { Home, Keys }
/// # impl Route for Page { fn from_location(_: &Location) -> Self { Page::Home } fn to_url(&self) -> String { "/".into() } }
/// # fn main() { let _ = {
/// let routes = router::<Page>();
/// sidebar_routed(routes)
///     .item(Page::Home, Icon::svg(HOME), "Home")
///     .item(Page::Keys, Icon::svg(KEY), "API keys")
/// # }; }
/// ```
pub fn sidebar_routed<R: crate::router::Route>(router: crate::router::Router<R>) -> SidebarView<R> {
    let selected = Signal::new(router.get());
    deltaui_reactive::Effect::new(move || selected.set_if_changed(router.get()));
    deltaui_reactive::Effect::new(move || {
        let page = selected.get();
        // Only a choice in the sidebar navigates; a change of the router must not push back.
        if !deltaui_reactive::untrack(|| router.is_active(&page)) {
            router.push(&page);
        }
    });
    sidebar(selected)
}

/// Sidebar navigation; see [`sidebar`].
pub struct SidebarView<K> {
    selected: Signal<K>,
    entries: Vec<NavEntry<K>>,
    collapsed: Option<Signal<bool>>,
    mods: crate::view::Mods,
}

impl<K: Clone + PartialEq + 'static> SidebarView<K> {
    /// A navigation item.
    pub fn item(mut self, key: K, item_icon: impl Into<Icon>, label: impl IntoText) -> Self {
        self.entries.push(NavEntry::Item(
            key,
            Some(item_icon.into()),
            nav_label(label),
        ));
        self
    }

    /// A navigation item without icon.
    pub fn text_item(mut self, key: K, label: impl IntoText) -> Self {
        self.entries
            .push(NavEntry::Item(key, None, nav_label(label)));
        self
    }

    /// A section title.
    pub fn section(mut self, title: impl IntoText) -> Self {
        self.entries.push(NavEntry::Section(nav_label(title)));
        self
    }

    /// Shows only icons while `collapsed` is true (labels become tooltips).
    pub fn collapsed(mut self, collapsed: Signal<bool>) -> Self {
        self.collapsed = Some(collapsed);
        self
    }

    /// Collapses to icons while the window is narrower than `width` logical px (a phone, a
    /// small browser window), on top of [`collapsed`](Self::collapsed) if that is set too.
    /// Call it while building a window's content.
    pub fn collapse_below(mut self, width: f64) -> Self {
        let window = crate::use_window();
        let own = self.collapsed;
        let combined = Signal::new(false);
        deltaui_reactive::effect(move || {
            let narrow = window.width() < width;
            combined.set_if_changed(narrow || own.is_some_and(|c| c.get()));
        });
        self.collapsed = Some(combined);
        self
    }
}

impl<K: Clone + PartialEq + 'static> crate::view::Widget for SidebarView<K> {
    fn base_style(&self) -> Option<crate::view::BaseStyle> {
        // Only the caller can collapse it.
        let collapsed = self.collapsed;
        Some(Rc::new(move |s| {
            let narrow = collapsed.is_some_and(|c| c.get());
            s.width(if narrow { 60.0 } else { 220.0 })
                .fill_height()
                .padding(crate::space(8.0))
                .background(theme().surface)
        }))
    }

    fn build_node(self) -> Element {
        let selected = self.selected;
        let collapsed = self.collapsed.unwrap_or_else(|| Signal::new(false));
        let ids: Rc<RefCell<Vec<(K, NodeId)>>> = Rc::default();
        let mut children = Vec::new();
        for entry in self.entries {
            match entry {
                NavEntry::Section(title) => children.push(
                    crate::control::show(
                        move || !collapsed.get(),
                        move || {
                            text({
                                let title = title.clone();
                                move || title()
                            })
                            .font_xsmall()
                            .bold()
                            .wrap()
                            .style(|s| {
                                s.color(theme().text_muted).padding_each(
                                    crate::space(12.0),
                                    crate::space(10.0),
                                    crate::space(4.0),
                                    crate::space(10.0),
                                )
                            })
                        },
                    )
                    .into_any(),
                ),
                NavEntry::Item(key, item_icon, label) => {
                    let is_selected = {
                        let key = key.clone();
                        move || selected.with(|s| *s == key)
                    };
                    let content = row((
                        // The mark of the active item, at the left edge.
                        crate::container(crate::empty()).style({
                            let is_selected = is_selected.clone();
                            move |s| {
                                let s = s.width(3.0).height(18.0).radius(1.5);
                                if is_selected() {
                                    let s = s.background(theme().accent);
                                    match theme().glow() {
                                        Some(glow) => s.shadow_of(glow),
                                        None => s,
                                    }
                                } else {
                                    s
                                }
                            }
                        }),
                        item_icon.map(icon),
                        // Long labels wrap instead of running out of the sidebar.
                        crate::control::show(move || !collapsed.get(), {
                            let label = label.clone();
                            move || {
                                text({
                                    let label = label.clone();
                                    move || label()
                                })
                                .wrap()
                                .flex(1.0)
                            }
                        })
                        .flex(1.0),
                    ))
                    .style(|s| s.gap(crate::space(8.0)))
                    .build();
                    let ids_action = ids.clone();
                    let item_key = key.clone();
                    let element = interact(
                        content,
                        Role::Link,
                        InteractFlags {
                            focusable: true,
                            activate: true,
                            nav_keys: true,
                            ..Default::default()
                        },
                        InteractState {
                            selected: Some(false),
                            label: Some(label()),
                            ..Default::default()
                        },
                        move |action| {
                            let ids = ids_action.borrow();
                            let Some(index) = ids.iter().position(|(k, _)| *k == item_key) else {
                                return;
                            };
                            match action {
                                InteractAction::Activate(_) => selected.set(item_key.clone()),
                                InteractAction::Nav(NavKey::Down) => {
                                    if let Some((_, id)) = ids.get(index + 1) {
                                        crate::input::focus(*id);
                                    }
                                }
                                InteractAction::Nav(NavKey::Up) => {
                                    if let Some((_, id)) =
                                        index.checked_sub(1).and_then(|i| ids.get(i))
                                    {
                                        crate::input::focus(*id);
                                    }
                                }
                                _ => {}
                            }
                        },
                    );
                    ids.borrow_mut().push((key.clone(), element.id));
                    let item = element.style(move |s| {
                        let t = theme();
                        let s = s
                            .fill_width()
                            .padding_xy(crate::space(6.0), crate::space(7.0))
                            .rounded();
                        if is_selected() {
                            s.background(t.accent.with_alpha(0.18)).color(t.text)
                        } else {
                            s.color(t.text_muted)
                                .when_hovered(|s| s.background(t.control_hover))
                        }
                        .border(crate::theme::border_width(), peniko::Color::TRANSPARENT)
                        .when_focused(|s| s.border_color(t.focus))
                    });
                    children.push(
                        crate::widgets::tooltip_view(item, move || {
                            crate::control::show(move || collapsed.get(), {
                                let label = label.clone();
                                move || {
                                    text({
                                        let label = label.clone();
                                        move || label()
                                    })
                                    .font_small()
                                }
                            })
                        })
                        // Expanded, the label is already visible.
                        .only_when(move || collapsed.get_untracked())
                        .style(|s| s.fill_width())
                        .into_any(),
                    );
                }
            }
        }
        let list = column(children)
            .style(|s| s.gap(crate::space(2.0)).fill_width())
            .build();
        interact(
            list,
            Role::Navigation,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        )
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[K: Clone + PartialEq + 'static] SidebarView<K>);
