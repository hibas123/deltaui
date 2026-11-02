//! Segmented controls, toolbars (with an overflow menu), status bars and sidebar navigation.

use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deltaui_reactive::Signal;
use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, LayoutCtx, MeasureCtx, NewWidget, PaintCtx, PropertiesRef, RegisterCtx,
    UpdateCtx, Widget, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Size};
use masonry::layout::{LayoutSize, LenReq, Length, SizeDef};

use crate::bridge::{self, LazyId, bind_widget};
use crate::theme::theme;
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::menu::{Menu, MenuAnchor, menu, menu_item, menu_layer};
use crate::widgets::{
    DropdownOption, Icon, InteractAction, InteractFlags, InteractState, InteractWidget, NavKey,
    column, icon, row, text, vertical_divider,
};

fn flat_button(s: crate::Style) -> crate::Style {
    let t = theme();
    s.padding(crate::space(6.0))
        .rounded()
        .background(masonry::peniko::Color::TRANSPARENT)
        .border(0.0, masonry::peniko::Color::TRANSPARENT)
        .hovered(|s| s.background(t.control_hover))
        .pressed(|s| s.background(t.control_active))
        .border(
            crate::theme::border_width(),
            masonry::peniko::Color::TRANSPARENT,
        )
        .focused(|s| s.border_color(t.focus))
}

// --- MARK: Segmented control

/// A row of mutually exclusive buttons ("List | Grid", alignment). Options are
/// `(value, label)` pairs or [`DropdownOption`]s (an icon with an empty label makes an
/// icon-only segment; its label-less tooltip comes from [`SegmentedView::tooltips`]).
/// Left and right arrow keys change the value.
///
/// ```ignore
/// ui! {
///     segmented(view, [("list", "List"), ("grid", "Grid")])
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// segmented(view, [("list", "List"), ("grid", "Grid")])
/// ```
pub fn segmented<T: Clone + PartialEq + 'static>(
    value: Signal<T>,
    options: impl IntoIterator<Item = impl Into<DropdownOption<T>>>,
) -> SegmentedView<T> {
    SegmentedView {
        value,
        options: options.into_iter().map(Into::into).collect(),
        tooltips: Vec::new(),
    }
}

/// A segmented control; see [`segmented`].
pub struct SegmentedView<T> {
    value: Signal<T>,
    options: Vec<DropdownOption<T>>,
    tooltips: Vec<String>,
}

impl<T> SegmentedView<T> {
    /// Tooltips for the segments, in order (useful for icon-only segments).
    pub fn tooltips(mut self, tooltips: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.tooltips = tooltips.into_iter().map(Into::into).collect();
        self
    }
}

impl<T: Clone + PartialEq + 'static> View for SegmentedView<T> {
    fn base_style(&self) -> Option<crate::view::BaseStyle> {
        Some(Rc::new(|s| {
            let t = theme();
            s.padding(crate::space(2.0))
                .rounded_large()
                .background(t.control)
                .border(crate::theme::border_width(), t.border)
        }))
    }

    fn build(self) -> Element {
        crate::view::ViewExt::style(self, |s| s).build()
    }

    fn build_unstyled(self) -> Element {
        let value = self.value;
        let options = Rc::new(self.options);
        let count = options.len();
        let ids: Rc<Vec<Cell<Option<masonry::core::WidgetId>>>> =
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
            let id = LazyId::new();
            let initial = {
                let is_selected = is_selected.clone();
                bind_widget::<InteractWidget, _>(
                    &id,
                    move || InteractState {
                        checked: Some(is_selected()),
                        label: None,
                        ..InteractState::default()
                    },
                    InteractWidget::set_state,
                )
            };
            let widget = NewWidget::new(InteractWidget::new(
                content.widget,
                Role::RadioButton,
                InteractFlags {
                    focusable: true,
                    activate: true,
                    nav_keys: true,
                    ..InteractFlags::default()
                },
                initial,
            ));
            let segment_id = widget.id();
            id.set(segment_id);
            ids[index].set(Some(segment_id));
            let (options_action, ids_action) = (options.clone(), ids.clone());
            bridge::on_typed_action::<InteractAction>(segment_id, move |action| {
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
                        bridge::queue_focus(id);
                    }
                }
            });
            let disabled = option.disabled;
            let segment = Element::new(widget)
                .style(move |s| {
                    let t = theme();
                    // Every segment has the same corners: the outer radius minus the padding.
                    let s = s
                        .padding_xy(crate::space(12.0), crate::space(5.0))
                        .radius((t.radius_large() - 2.0).max(0.0));
                    let s = if is_selected() {
                        s.background(t.accent).color(t.on_accent)
                    } else {
                        s.hovered(|s| s.background(t.control_hover))
                    };
                    s.border(
                        crate::theme::border_width(),
                        masonry::peniko::Color::TRANSPARENT,
                    )
                    .focused(|s| s.border_color(t.focus))
                })
                .disabled(move || disabled);
            segments.push(match self.tooltips.get(index) {
                Some(tip) => segment.tooltip(tip.clone()).into_any(),
                None => segment.into_any(),
            });
        }
        let group = row(segments).style(|s| s.gap(crate::space(2.0))).build();
        Element::new(NewWidget::new(InteractWidget::new(
            group.widget,
            Role::RadioGroup,
            InteractFlags::default(),
            InteractState::default(),
        )))
    }
}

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
/// ```ignore
/// ui! {
///     toolbar()
///         .button(Icon::svg(NEW), "New", new_file)
///         .button(Icon::svg(SAVE), "Save", save)
///         .separator()
///         .toggle(Icon::svg(BOLD), "Bold", bold)
///         .spacer()
///         .view(search_field(query))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// toolbar()
///     .button(Icon::svg(NEW), "New", new_file)
///     .button(Icon::svg(SAVE), "Save", save)
///     .separator()
///     .toggle(Icon::svg(BOLD), "Bold", bold)
///     .spacer()
///     .view(search_field(query))
/// ```
pub fn toolbar() -> ToolbarView {
    ToolbarView { items: Vec::new() }
}

/// A toolbar; see [`toolbar`].
pub struct ToolbarView {
    items: Vec<ToolItem>,
}

impl ToolbarView {
    /// An icon button; `label` is its tooltip, screen-reader name and overflow-menu text.
    pub fn button(
        mut self,
        icon: impl Into<Icon>,
        label: impl Into<String>,
        on_click: impl Fn() + 'static,
    ) -> Self {
        self.items.push(ToolItem::Button {
            icon: icon.into(),
            label: label.into(),
            on_click: Rc::new(on_click),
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
        on_click: impl Fn() + 'static,
    ) -> Self {
        self.items.push(ToolItem::Button {
            icon: icon.into(),
            label: label.into(),
            on_click: Rc::new(on_click),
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
        value: Signal<bool>,
    ) -> Self {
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

impl View for ToolbarView {
    fn base_style(&self) -> Option<crate::view::BaseStyle> {
        Some(Rc::new(|s| {
            s.fill_width()
                .padding_xy(crate::space(6.0), crate::space(4.0))
                .background(theme().surface)
        }))
    }

    fn build(self) -> Element {
        crate::view::ViewExt::style(self, |s| s).build()
    }

    fn build_unstyled(self) -> Element {
        let mut children = Vec::new();
        let mut flexible = Vec::new();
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
                ToolItem::Separator => vertical_divider()
                    .style(|s| {
                        s.height(20.0)
                            .padding_xy(crate::space(4.0), crate::space(0.0))
                    })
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
        let more_id = more.id();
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

        let widget = NewWidget::new(OverflowRow {
            children: children.into_iter().map(|c| c.widget.to_pod()).collect(),
            flexible,
            more: more.widget.to_pod(),
            visible,
            gap: 2.0,
        });
        Element::new(NewWidget::new(InteractWidget::new(
            widget.erased(),
            Role::Toolbar,
            InteractFlags::default(),
            InteractState::default(),
        )))
    }
}

/// Lays out children in a row; those that don't fit are parked outside the clip and a
/// "more" button appears at the end. `visible` tells the overflow menu how many fit.
struct OverflowRow {
    children: Vec<WidgetPod<dyn Widget>>,
    /// Indices of spacers that take the remaining width.
    flexible: Vec<usize>,
    more: WidgetPod<dyn Widget>,
    visible: Rc<Cell<usize>>,
    gap: f64,
}

/// Where hidden toolbar items wait (outside the clip).
const PARKED: f64 = -1.0e6;

impl Widget for OverflowRow {
    type Action = ();

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        for child in &mut self.children {
            ctx.register_child(child);
        }
        ctx.register_child(&mut self.more);
    }

    fn property_changed(&mut self, _: &mut UpdateCtx<'_>, _: TypeId) {}

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        _: Option<Length>,
    ) -> Length {
        let mut lengths = Vec::new();
        for child in self
            .children
            .iter_mut()
            .chain(std::iter::once(&mut self.more))
        {
            lengths.push(ctx.compute_length(
                child,
                LenReq::MaxContent.into(),
                LayoutSize::NONE,
                axis,
                None,
            ));
        }
        match axis {
            // As wide as offered (it shrinks into the overflow menu).
            Axis::Horizontal => match len_req {
                LenReq::FitContent(space) => space,
                // Everything can go into the overflow menu: only its button is a must.
                LenReq::MinContent => lengths.last().copied().unwrap_or(Length::ZERO),
                LenReq::MaxContent => lengths.iter().fold(Length::ZERO, |a, b| {
                    a.saturating_add(*b).saturating_add(Length::px(self.gap))
                }),
            },
            Axis::Vertical => lengths.into_iter().fold(Length::ZERO, Length::max),
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        ctx.set_clip_path(size.to_rect());
        let natural = |ctx: &mut LayoutCtx<'_>, child: &mut WidgetPod<dyn Widget>| {
            ctx.compute_size(child, SizeDef::MAX, size.into())
        };
        let sizes: Vec<Size> = self.children.iter_mut().map(|c| natural(ctx, c)).collect();
        let more = natural(ctx, &mut self.more);
        let fixed: f64 = sizes
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.flexible.contains(i))
            .map(|(_, s)| s.width + self.gap)
            .sum();
        // How many fit (reserving room for the "more" button if not all do).
        let mut visible = self.children.len();
        if fixed > size.width {
            let mut used = more.width;
            visible = 0;
            for (i, s) in sizes.iter().enumerate() {
                let w = if self.flexible.contains(&i) {
                    0.0
                } else {
                    s.width + self.gap
                };
                if used + w > size.width {
                    break;
                }
                used += w;
                visible = i + 1;
            }
        }
        self.visible.set(visible);
        let shown_fixed: f64 = sizes[..visible]
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.flexible.contains(i))
            .map(|(_, s)| s.width + self.gap)
            .sum();
        let reserved = if visible < self.children.len() {
            more.width
        } else {
            0.0
        };
        let flexible_count = self
            .flexible
            .iter()
            .filter(|&&i| i < visible)
            .count()
            .max(1);
        let spare = ((size.width - shown_fixed - reserved) / flexible_count as f64).max(0.0);

        let mut x = 0.0;
        for (i, child) in self.children.iter_mut().enumerate() {
            let mut child_size = sizes[i];
            if self.flexible.contains(&i) {
                child_size.width = spare;
            }
            ctx.run_layout(child, child_size);
            if i < visible {
                let y = (size.height - child_size.height) / 2.0;
                ctx.place_child(child, Point::new(x, y));
                x += child_size.width
                    + if self.flexible.contains(&i) {
                        0.0
                    } else {
                        self.gap
                    };
            } else {
                ctx.place_child(child, Point::new(PARKED, 0.0));
            }
        }
        ctx.run_layout(&mut self.more, more);
        if visible < self.children.len() {
            ctx.place_child(
                &mut self.more,
                Point::new(size.width - more.width, (size.height - more.height) / 2.0),
            );
        } else {
            ctx.place_child(&mut self.more, Point::new(PARKED, 0.0));
        }
    }

    fn paint(&mut self, _: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, _: &mut Painter<'_>) {}

    fn accessibility_role(&self) -> Role {
        Role::GenericContainer
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        self.children
            .iter()
            .map(|c| c.id())
            .chain(std::iter::once(self.more.id()))
            .collect()
    }
}

// --- MARK: Status bar

/// A thin bar for status information at the bottom of a window.
///
/// ```ignore
/// ui! {
///     status_bar {
///         text("{count} items"),
///         spacer(),
///         text("UTF-8"),
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// status_bar((text(move || format!("{} items", count.get())), spacer(), text("UTF-8")))
/// ```
pub fn status_bar<C: crate::view::ViewSeq>(children: C) -> Element {
    let bar = row(children)
        .style(|s| s.gap(crate::space(12.0)).fill_width())
        .build();
    Element::new(NewWidget::new(InteractWidget::new(
        bar.widget,
        Role::Status,
        InteractFlags::default(),
        InteractState::default(),
    )))
    .style(|s| {
        let t = theme();
        s.fill_width()
            .padding_xy(crate::space(10.0), crate::space(3.0))
            .background(t.surface)
            .color(t.text_muted)
    })
    .build()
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
/// ```ignore
/// ui! {
///     sidebar(page)
///         .item(Page::Inbox, Icon::svg(INBOX), "Inbox")
///         .item(Page::Sent, Icon::svg(SEND), "Sent")
///         .section("Labels")
///         .item(Page::Work, Icon::svg(TAG), "Work")
///         .collapsed(narrow)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// sidebar(page)
///     .item(Page::Inbox, Icon::svg(INBOX), "Inbox")
///     .item(Page::Sent, Icon::svg(SEND), "Sent")
///     .section("Labels")
///     .item(Page::Work, Icon::svg(TAG), "Work")
///     .collapsed(narrow)
/// ```
pub fn sidebar<K: Clone + PartialEq + 'static>(selected: Signal<K>) -> SidebarView<K> {
    SidebarView {
        selected,
        entries: Vec::new(),
        collapsed: None,
    }
}

/// A sidebar that follows the router: the item of the current page is highlighted, and a
/// chosen item navigates ([`Router::push`](crate::router::Router::push)). The router stays
/// the only source of truth; there is no signal to keep in sync.
///
/// ```ignore
/// let routes = router::<Page>();
/// sidebar_routed(routes)
///     .item(Page::Home, Icon::svg(HOME), "Home")
///     .item(Page::Keys, Icon::svg(KEY), "API keys")
/// ```
pub fn sidebar_routed<R: crate::router::Route>(router: crate::router::Router<R>) -> SidebarView<R> {
    let selected = Signal::new(router.get());
    deltaui_reactive::effect(move || selected.set_if_changed(router.get()));
    deltaui_reactive::effect(move || {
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

impl<K: Clone + PartialEq + 'static> View for SidebarView<K> {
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

    fn build(self) -> Element {
        crate::view::ViewExt::style(self, |s| s).build()
    }

    fn build_unstyled(self) -> Element {
        let selected = self.selected;
        let collapsed = self.collapsed.unwrap_or_else(|| Signal::new(false));
        let ids: Rc<RefCell<Vec<(K, masonry::core::WidgetId)>>> = Rc::default();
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
                    let id = LazyId::new();
                    let initial = {
                        let (is_selected, label) = (is_selected.clone(), label.clone());
                        bind_widget::<InteractWidget, _>(
                            &id,
                            move || InteractState {
                                selected: Some(is_selected()),
                                label: Some(label()),
                                ..InteractState::default()
                            },
                            InteractWidget::set_state,
                        )
                    };
                    let widget = NewWidget::new(InteractWidget::new(
                        content.widget,
                        Role::Link,
                        InteractFlags {
                            focusable: true,
                            activate: true,
                            nav_keys: true,
                            ..InteractFlags::default()
                        },
                        initial,
                    ));
                    let item_id = widget.id();
                    id.set(item_id);
                    ids.borrow_mut().push((key.clone(), item_id));
                    let ids_action = ids.clone();
                    let item_key = key.clone();
                    bridge::on_typed_action::<InteractAction>(item_id, move |action| {
                        let ids = ids_action.borrow();
                        let Some(index) = ids.iter().position(|(_, id)| *id == item_id) else {
                            return;
                        };
                        match action {
                            InteractAction::Activate(_) => selected.set(item_key.clone()),
                            InteractAction::Nav(NavKey::Down) => {
                                if let Some((_, id)) = ids.get(index + 1) {
                                    bridge::queue_focus(*id);
                                }
                            }
                            InteractAction::Nav(NavKey::Up) => {
                                if let Some((_, id)) = index.checked_sub(1).and_then(|i| ids.get(i))
                                {
                                    bridge::queue_focus(*id);
                                }
                            }
                            _ => {}
                        }
                    });
                    let item = Element::new(widget).style(move |s| {
                        let t = theme();
                        let s = s
                            .fill_width()
                            .padding_xy(crate::space(6.0), crate::space(7.0))
                            .rounded();
                        if is_selected() {
                            s.background(t.accent.with_alpha(0.18)).color(t.text)
                        } else {
                            s.color(t.text_muted)
                                .hovered(|s| s.background(t.control_hover))
                        }
                        .border(
                            crate::theme::border_width(),
                            masonry::peniko::Color::TRANSPARENT,
                        )
                        .focused(|s| s.border_color(t.focus))
                    });
                    children.push(
                        item.tooltip_view(move || {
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
                        .style(|s| s.fill_width())
                        .into_any(),
                    );
                }
            }
        }
        let list = column(children)
            .style(|s| s.gap(crate::space(2.0)).fill_width())
            .build();
        Element::new(NewWidget::new(InteractWidget::new(
            list.widget,
            Role::Navigation,
            InteractFlags::default(),
            InteractState::default(),
        )))
    }
}
