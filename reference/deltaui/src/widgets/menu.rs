//! Menus: context menus, menu buttons and menu bars, with submenus, check and radio items,
//! shortcut hints and full keyboard navigation.
//!
//! ```ignore
//! let show_hidden = signal(false);
//! file_row.context_menu(move || {
//!     menu()
//!         .item("Open", move || open(file))
//!         .item(menu_item("Rename").shortcut(Shortcut::key(NamedKey::F2)), move || rename(file))
//!         .separator()
//!         .check("Show hidden files", show_hidden)
//!         .submenu("Sort by", move || {
//!             menu()
//!                 .radio("Name", sort, Sort::Name)
//!                 .radio("Size", sort, Sort::Size)
//!         })
//! })
//! ```

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use deltaui_reactive::{Signal, StoredValue, batch, timeout};
use masonry::accesskit::Role;
use masonry::core::{NewWidget, WidgetId};
use masonry::kurbo::{Point, Rect};

use crate::bridge::{self, LazyId, bind_widget};
use crate::shortcuts::Shortcut;
use crate::theme::theme;
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::overlay::{
    FloatingLayer, LayerGroup, LayerRoot, Placement, Side, layer_view, window_rect,
};
use crate::widgets::{
    Icon, InteractAction, InteractFlags, InteractState, InteractWidget, NavKey, column, divider,
    icon, icon_dynamic, row, text,
};

/// How long the pointer rests on a submenu item before the submenu opens, and how long
/// the old submenu stays open after moving to another item (time to reach the submenu).
const SUBMENU_DELAY: Duration = Duration::from_millis(250);

// --- MARK: Builder

/// A menu entry's label and decorations; see [`menu_item`].
pub struct MenuItem {
    label: TextSource,
    icon: Option<Icon>,
    shortcut: Option<String>,
    disabled: Option<Rc<dyn Fn() -> bool>>,
}

/// A menu entry with more than a label: `menu_item("Save").shortcut(Shortcut::cmd_or_ctrl("s"))`.
pub fn menu_item(label: impl IntoText) -> MenuItem {
    MenuItem {
        label: label.into_text(),
        icon: None,
        shortcut: None,
        disabled: None,
    }
}

impl MenuItem {
    /// An icon before the label: `Icon::svg(include_str!("save.svg"))` or a built-in one.
    /// Entries of a menu line up whether or not they have an icon. Icons share their
    /// column with check marks: a checked entry shows the mark instead of its icon.
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Shows the key combination next to the label. This is only a hint: register the
    /// shortcut itself with [`on_shortcut`](crate::on_shortcut).
    pub fn shortcut(mut self, shortcut: Shortcut) -> Self {
        self.shortcut = Some(shortcut.to_string());
        self
    }

    /// Disables the entry while `f` returns `true`.
    pub fn disabled(mut self, f: impl Fn() -> bool + 'static) -> Self {
        self.disabled = Some(Rc::new(f));
        self
    }
}

impl From<&'static str> for MenuItem {
    fn from(label: &'static str) -> Self {
        menu_item(label)
    }
}

impl From<String> for MenuItem {
    fn from(label: String) -> Self {
        menu_item(label)
    }
}

enum Kind {
    Action(Box<dyn FnMut()>),
    Check(Signal<bool>),
    Radio(Rc<dyn Fn() -> bool>, Box<dyn FnMut()>),
    Submenu(Rc<dyn Fn() -> Menu>),
}

enum Entry {
    Item(MenuItem, Kind),
    Separator,
}

/// The entries of a menu; see [`menu`].
pub struct Menu {
    entries: Vec<Entry>,
}

/// Starts a menu. Used with [`ViewExt::context_menu`](crate::ViewExt::context_menu),
/// [`menu_button`] and [`menu_bar`].
pub fn menu() -> Menu {
    Menu {
        entries: Vec::new(),
    }
}

impl Menu {
    /// An entry that runs `on_select` (after the menu closed).
    pub fn item(mut self, item: impl Into<MenuItem>, on_select: impl FnMut() + 'static) -> Self {
        self.entries
            .push(Entry::Item(item.into(), Kind::Action(Box::new(on_select))));
        self
    }

    /// An entry with a check mark that toggles `value`.
    pub fn check(mut self, item: impl Into<MenuItem>, value: Signal<bool>) -> Self {
        self.entries
            .push(Entry::Item(item.into(), Kind::Check(value)));
        self
    }

    /// One of several options: marked while `value == option`, selecting it sets `value`.
    pub fn radio<T: PartialEq + Clone + 'static>(
        mut self,
        item: impl Into<MenuItem>,
        value: Signal<T>,
        option: T,
    ) -> Self {
        let selected = option.clone();
        self.entries.push(Entry::Item(
            item.into(),
            Kind::Radio(
                Rc::new(move || value.with(|v| *v == selected)),
                Box::new(move || value.set(option.clone())),
            ),
        ));
        self
    }

    /// A nested menu, opened by hovering, clicking, Enter or the right arrow key.
    pub fn submenu(mut self, item: impl Into<MenuItem>, menu: impl Fn() -> Menu + 'static) -> Self {
        self.entries
            .push(Entry::Item(item.into(), Kind::Submenu(Rc::new(menu))));
        self
    }

    /// A separator line.
    pub fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }
}

// --- MARK: Building

/// What a (sub)menu needs from the menu it belongs to.
#[derive(Clone)]
struct MenuCtx {
    /// Closes the whole menu (after selecting an entry).
    close_all: Rc<dyn Fn()>,
    group: LayerGroup,
    /// Left/Right arrow on an entry without submenu: menu bars switch to the neighbor.
    horizontal: Option<Rc<dyn Fn(i32)>>,
    /// Closes just this submenu (left arrow).
    close_self: Option<Rc<dyn Fn()>>,
}

struct BuiltMenu {
    element: Element,
    container: WidgetId,
    first_item: Option<WidgetId>,
}

type NavList = Rc<RefCell<Vec<(WidgetId, Option<Rc<dyn Fn() -> bool>>)>>>;
/// The submenu entries of a menu: (index, open).
type Submenus = Rc<RefCell<Vec<(usize, Signal<bool>)>>>;

/// Moves focus within a menu. `from` is the index in `items` (None: the menu itself).
fn navigate(items: &NavList, from: Option<usize>, key: NavKey) {
    let items = items.borrow();
    let enabled: Vec<usize> = (0..items.len())
        .filter(|&i| !items[i].1.as_ref().is_some_and(|disabled| disabled()))
        .collect();
    let (Some(&first), Some(&last)) = (enabled.first(), enabled.last()) else {
        return;
    };
    let target = match (key, from) {
        (NavKey::Home | NavKey::PageUp, _) | (NavKey::Down, None) => first,
        (NavKey::End | NavKey::PageDown, _) | (NavKey::Up, None) => last,
        (NavKey::Down, Some(i)) => enabled.iter().copied().find(|&j| j > i).unwrap_or(first),
        (NavKey::Up, Some(i)) => enabled
            .iter()
            .rev()
            .copied()
            .find(|&j| j < i)
            .unwrap_or(last),
        _ => return,
    };
    bridge::queue_focus(items[target].0);
}

fn item_style(s: crate::Style) -> crate::Style {
    let t = theme();
    let s = s
        .padding_xy(crate::space(10.0), crate::space(5.0))
        .rounded_small()
        .fill_width()
        // Translucent, so the inherited text color stays readable in both themes.
        .focused(|s| s.background(t.accent.with_alpha(0.28)))
        .disabled(|s| s.color(t.text_disabled));
    crate::theme::popup_item_style(s, false)
}

fn build_menu(menu: Menu, cx: MenuCtx) -> BuiltMenu {
    let nav: NavList = Rc::default();
    // Index (in `nav`) of the entry that has focus.
    let focused: StoredValue<Option<usize>> = StoredValue::new(None);
    let hovered: StoredValue<Option<usize>> = StoredValue::new(None);
    let submenus: Submenus = Rc::default();
    let has_marks = menu
        .entries
        .iter()
        .any(|e| matches!(e, Entry::Item(_, Kind::Check(_) | Kind::Radio(..))));
    let has_icons = menu
        .entries
        .iter()
        .any(|e| matches!(e, Entry::Item(item, _) if item.icon.is_some()));

    let mut children: Vec<AnyView> = Vec::new();
    for entry in menu.entries {
        let (item, mut kind) = match entry {
            Entry::Separator => {
                children.push(
                    divider()
                        .style(|s| s.padding_xy(crate::space(0.0), crate::space(4.0)))
                        .into_any(),
                );
                continue;
            }
            Entry::Item(item, kind) => (item, kind),
        };
        let index = nav.borrow().len();
        let disabled = item.disabled.clone();
        let is_disabled = {
            let disabled = disabled.clone();
            move || disabled.as_ref().is_some_and(|d| d())
        };

        // Check mark, label, shortcut, submenu arrow.
        let checked: Option<Rc<dyn Fn() -> bool>> = match &kind {
            Kind::Check(value) => {
                let value = *value;
                Some(Rc::new(move || value.get()))
            }
            Kind::Radio(selected, _) => Some(selected.clone()),
            _ => None,
        };
        let is_submenu = matches!(kind, Kind::Submenu(_));
        let is_radio = matches!(kind, Kind::Radio(..));
        // One leading column for check marks and icons, like native menus: a checked
        // entry shows its mark, others their icon.
        let leading = (has_marks || has_icons).then(|| {
            let checked = checked.clone();
            let own_icon = item.icon.clone().unwrap_or(Icon::None);
            icon_dynamic(move || match &checked {
                Some(checked) if checked() => {
                    if is_radio {
                        Icon::Dot
                    } else {
                        Icon::Check
                    }
                }
                _ => own_icon.clone(),
            })
        });
        let content = row((
            leading,
            text(item.label).flex(1.0),
            item.shortcut.map(|shortcut| {
                text(shortcut).style(|s| {
                    s.color(theme().text_muted).padding_each(
                        crate::space(0.0),
                        crate::space(0.0),
                        crate::space(0.0),
                        crate::space(24.0),
                    )
                })
            }),
            is_submenu.then(|| icon(Icon::ChevronRight)),
        ))
        .style(|s| s.gap(crate::space(6.0)))
        .build();

        let open_sub = Signal::new(false);
        let id = LazyId::new();
        let state = {
            let checked = checked.clone();
            move || InteractState {
                checked: checked.as_ref().map(|c| c()),
                expanded: is_submenu.then(|| open_sub.get()),
                has_popup: is_submenu,
                ..InteractState::default()
            }
        };
        let initial = bind_widget::<InteractWidget, _>(&id, state, InteractWidget::set_state);
        let role = match &kind {
            Kind::Check(_) => Role::MenuItemCheckBox,
            Kind::Radio(..) => Role::MenuItemRadio,
            _ => Role::MenuItem,
        };
        let widget = NewWidget::new(InteractWidget::new(
            content.widget,
            role,
            InteractFlags {
                focusable: true,
                activate: true,
                focus_on_hover: true,
                nav_keys: true,
                watch: true,
                ..InteractFlags::default()
            },
            initial,
        ));
        let item_id = widget.id();
        id.set(item_id);
        nav.borrow_mut().push((item_id, disabled.clone()));

        // Submenu: its own layer next to this entry.
        let first_sub_item: Rc<Cell<Option<WidgetId>>> = Rc::default();
        let focus_first = Rc::new(Cell::new(false));
        if let Kind::Submenu(sub) = &kind {
            submenus.borrow_mut().push((index, open_sub));
            let sub = sub.clone();
            let sub_cx = MenuCtx {
                close_self: Some(Rc::new(move || open_sub.set(false))),
                ..cx.clone()
            };
            let (group, first, focus_first) = (
                cx.group.clone(),
                first_sub_item.clone(),
                focus_first.clone(),
            );
            let first_for_build = first_sub_item.clone();
            let _ = layer_view(
                open_sub,
                move |element, tree| {
                    let item = window_rect(tree, item_id)?;
                    // Line the first entry up with this one (menu padding + border).
                    let anchor = Rect::new(item.x0, item.y0 - 5.0, item.x1, item.y1);
                    let mut placement = Placement::new(anchor, Side::Right);
                    placement.gap = 6.0;
                    let layer = FloatingLayer::new(element.widget, placement).group(group.clone());
                    let mut root = LayerRoot::new(layer.into_root());
                    if focus_first.take()
                        && let Some(first) = first.get()
                    {
                        root = root.focus(first);
                    }
                    Some(root)
                },
                Rc::new(move || {
                    let built = build_menu(sub(), sub_cx.clone());
                    first_for_build.set(built.first_item);
                    built.element
                }),
            );
        }
        let open_submenu = {
            let (first, focus_first) = (first_sub_item.clone(), focus_first.clone());
            move |by_keyboard: bool| {
                if open_sub.get_untracked() {
                    if by_keyboard && let Some(first) = first.get() {
                        bridge::queue_focus(first);
                    }
                } else {
                    focus_first.set(by_keyboard);
                    open_sub.set(true);
                }
            }
        };

        let is_disabled_view = is_disabled.clone();
        let (cx_item, nav_item, submenus_item) = (cx.clone(), nav.clone(), submenus.clone());
        bridge::on_typed_action::<InteractAction>(item_id, move |action| match action {
            InteractAction::Activate(_) => {
                if is_disabled() {
                    return;
                }
                match &mut kind {
                    Kind::Submenu(_) => open_submenu(true),
                    Kind::Action(f) => batch(|| {
                        (cx_item.close_all)();
                        f();
                    }),
                    Kind::Check(value) => batch(|| {
                        (cx_item.close_all)();
                        value.update(|v| *v = !*v);
                    }),
                    Kind::Radio(_, f) => batch(|| {
                        (cx_item.close_all)();
                        f();
                    }),
                }
            }
            InteractAction::Focus(true) => {
                focused.update_value(|f| *f = Some(index));
                // Close other submenus, unless the pointer is on its way into one.
                let submenus = submenus_item.clone();
                timeout(SUBMENU_DELAY, move || {
                    if focused.get_value() != Some(index) {
                        return;
                    }
                    for (j, open) in submenus.borrow().iter() {
                        if *j != index && open.get_untracked() {
                            open.set(false);
                        }
                    }
                });
            }
            InteractAction::Focus(false) => {
                focused.update_value(|f| {
                    if *f == Some(index) {
                        *f = None;
                    }
                });
            }
            InteractAction::Hover(true) => {
                hovered.update_value(|h| *h = Some(index));
                if is_submenu && !is_disabled() {
                    let open = open_submenu.clone();
                    timeout(SUBMENU_DELAY, move || {
                        if hovered.get_value() == Some(index) {
                            open(false);
                        }
                    });
                }
            }
            InteractAction::Hover(false) => hovered.update_value(|h| {
                if *h == Some(index) {
                    *h = None;
                }
            }),
            InteractAction::Nav(NavKey::Right) => {
                if is_submenu && !is_disabled() {
                    open_submenu(true);
                } else if let Some(horizontal) = &cx_item.horizontal {
                    horizontal(1);
                }
            }
            InteractAction::Nav(NavKey::Left) => {
                if let Some(close) = &cx_item.close_self {
                    close();
                } else if let Some(horizontal) = &cx_item.horizontal {
                    horizontal(-1);
                }
            }
            InteractAction::Nav(key) => navigate(&nav_item, Some(index), *key),
            _ => {}
        });

        children.push(
            Element::new(widget)
                .style(item_style)
                .disabled(is_disabled_view)
                .into_any(),
        );
    }

    let list = column(children).build();
    let widget = NewWidget::new(InteractWidget::new(
        list.widget,
        Role::Menu,
        InteractFlags {
            focusable: true,
            nav_keys: true,
            ..InteractFlags::default()
        },
        InteractState::default(),
    ));
    let container = widget.id();
    let nav_menu = nav.clone();
    bridge::on_typed_action::<InteractAction>(container, move |action| match action {
        InteractAction::Nav(NavKey::Left) => {
            if let Some(close) = &cx.close_self {
                close();
            } else if let Some(horizontal) = &cx.horizontal {
                horizontal(-1);
            }
        }
        InteractAction::Nav(NavKey::Right) => {
            if let Some(horizontal) = &cx.horizontal {
                horizontal(1);
            }
        }
        InteractAction::Nav(key) => navigate(&nav_menu, None, *key),
        _ => {}
    });
    let first_item = nav.borrow().first().map(|(id, _)| *id);
    let element = Element::new(widget)
        .style(|s| {
            let t = theme();
            let s = s
                .padding(crate::space(4.0))
                .background(t.surface)
                .border(crate::theme::border_width(), t.border)
                .rounded_large()
                .shadow_of(crate::theme::shadow_medium())
                .color(t.text);
            crate::theme::popup_style(s)
        })
        .build();
    BuiltMenu {
        element,
        container,
        first_item,
    }
}

/// Where a menu opens.
#[derive(Clone, Copy)]
pub(crate) enum MenuAnchor {
    /// At a point (context menus).
    Point(Point),
    /// Below a widget (menu buttons, menu bars).
    Below(WidgetId),
}

/// Shows `menu` in a layer while `open` is true.
pub(crate) fn menu_layer(
    open: Signal<bool>,
    anchor: Rc<Cell<MenuAnchor>>,
    menu: Rc<dyn Fn() -> Menu>,
    horizontal: Option<Rc<dyn Fn(i32)>>,
    focus_first: Rc<Cell<bool>>,
) {
    let group: LayerGroup = Rc::default();
    let first_item: Rc<Cell<Option<WidgetId>>> = Rc::default();
    let container: Rc<Cell<Option<WidgetId>>> = Rc::default();
    let (layer_group, layer_first, layer_container) =
        (group.clone(), first_item.clone(), container.clone());
    let _ = layer_view(
        open,
        move |element, tree| {
            let placement = match anchor.get() {
                MenuAnchor::Point(at) => {
                    let mut placement = Placement::new(Rect::from_points(at, at), Side::Below);
                    placement.gap = 0.0;
                    placement
                }
                MenuAnchor::Below(id) => Placement::new(window_rect(tree, id)?, Side::Below),
            };
            let layer = FloatingLayer::new(element.widget, placement).group(layer_group.clone());
            let focus = if focus_first.take() {
                layer_first.get()
            } else {
                layer_container.get()
            };
            let root = LayerRoot::new(layer.into_root());
            Some(match focus {
                Some(id) => root.focus(id),
                None => root,
            })
        },
        Rc::new(move || {
            let cx = MenuCtx {
                close_all: Rc::new(move || open.set(false)),
                group: group.clone(),
                horizontal: horizontal.clone(),
                close_self: None,
            };
            let built = build_menu(menu(), cx);
            first_item.set(built.first_item);
            container.set(Some(built.container));
            built.element
        }),
    );
}

// --- MARK: Context menu

/// A view with a context menu; see [`ViewExt::context_menu`](crate::ViewExt::context_menu).
pub struct ContextMenu<V> {
    inner: V,
    menu: Rc<dyn Fn() -> Menu>,
}

pub(crate) fn context_menu<V>(inner: V, menu: impl Fn() -> Menu + 'static) -> ContextMenu<V> {
    ContextMenu {
        inner,
        menu: Rc::new(menu),
    }
}

impl<V: View> View for ContextMenu<V> {
    fn build(self) -> Element {
        let child = self.inner.build();
        let widget = NewWidget::new(InteractWidget::new(
            child.widget,
            Role::GenericContainer,
            InteractFlags {
                context_menu: true,
                ..InteractFlags::default()
            },
            InteractState::default(),
        ));
        let open = Signal::new(false);
        let anchor = Rc::new(Cell::new(MenuAnchor::Point(Point::ORIGIN)));
        let focus_first = Rc::new(Cell::new(false));
        let (anchor_action, focus_action) = (anchor.clone(), focus_first.clone());
        bridge::on_typed_action::<InteractAction>(widget.id(), move |action| {
            if let InteractAction::ContextMenu { at, keyboard } = action {
                anchor_action.set(MenuAnchor::Point(*at));
                // Opened from the keyboard (Menu key): start on the first entry.
                focus_action.set(*keyboard);
                // Reopens at the new position if it was open already.
                open.set(false);
                open.set(true);
            }
        });
        menu_layer(open, anchor, self.menu, None, focus_first);
        Element::new(widget)
    }
}

// --- MARK: Menu button

/// A button that opens a menu below itself.
///
/// ```ignore
/// ui! {
///     menu_button("Export", || menu().item("PNG", export_png).item("SVG", export_svg))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// menu_button("Export", || menu().item("PNG", export_png).item("SVG", export_svg))
/// ```
pub fn menu_button(label: impl IntoText, menu: impl Fn() -> Menu + 'static) -> Element {
    let open = Signal::new(false);
    let content = row((text(label), icon(Icon::ChevronDown)))
        .style(|s| s.gap(crate::space(6.0)))
        .build();
    let id = LazyId::new();
    let initial = bind_widget::<InteractWidget, _>(
        &id,
        move || InteractState {
            expanded: Some(open.get()),
            has_popup: true,
            ..InteractState::default()
        },
        InteractWidget::set_state,
    );
    let widget = NewWidget::new(InteractWidget::new(
        content.widget,
        Role::Button,
        InteractFlags {
            focusable: true,
            activate: true,
            nav_keys: true,
            ..InteractFlags::default()
        },
        initial,
    ));
    let button_id = widget.id();
    id.set(button_id);
    let focus_first = Rc::new(Cell::new(false));
    let focus_action = focus_first.clone();
    bridge::on_typed_action::<InteractAction>(button_id, move |action| match action {
        InteractAction::Activate(_) => open.update(|o| *o = !*o),
        InteractAction::Nav(NavKey::Down) => {
            focus_action.set(true);
            open.set(true);
        }
        _ => {}
    });
    menu_layer(
        open,
        Rc::new(Cell::new(MenuAnchor::Below(button_id))),
        Rc::new(menu),
        None,
        focus_first,
    );
    Element::new(widget).style(button_style).build()
}

pub(crate) fn button_style(s: crate::Style) -> crate::Style {
    let t = theme();
    s.padding_xy(crate::space(12.0), crate::space(6.0))
        .rounded()
        .background(t.control)
        .border(crate::theme::border_width(), t.border)
        .hovered(|s| s.background(t.control_hover).border_color(t.border_hover))
        .pressed(|s| s.background(t.control_active))
        .focused(|s| s.border_color(t.focus))
}

// --- MARK: Menu bar

/// A menu bar: a row of menus that open on click and switch on hover while one is open.
/// Left and right arrow keys move between the menus.
///
/// ```ignore
/// ui! {
///     menu_bar()
///         .menu("File", || menu().item("Open…", open).item("Quit", quit))
///         .menu("Edit", || menu().item("Undo", undo))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// menu_bar()
///     .menu("File", || menu().item("Open…", open).item("Quit", quit))
///     .menu("Edit", || menu().item("Undo", undo))
/// ```
pub fn menu_bar() -> MenuBar {
    MenuBar { menus: Vec::new() }
}

/// A menu bar; see [`menu_bar`].
pub struct MenuBar {
    menus: Vec<(TextSource, Rc<dyn Fn() -> Menu>)>,
}

impl MenuBar {
    /// Adds a top-level menu.
    pub fn menu(mut self, title: impl IntoText, menu: impl Fn() -> Menu + 'static) -> Self {
        self.menus.push((title.into_text(), Rc::new(menu)));
        self
    }
}

impl View for MenuBar {
    fn build(self) -> Element {
        let count = self.menus.len();
        let opens: Vec<Signal<bool>> = (0..count).map(|_| Signal::new(false)).collect();
        let opens = Rc::new(opens);
        let ids: Rc<RefCell<Vec<WidgetId>>> = Rc::default();
        let focus_firsts: Vec<Rc<Cell<bool>>> =
            (0..count).map(|_| Rc::new(Cell::new(false))).collect();
        let any_open = {
            let opens = opens.clone();
            move || opens.iter().position(|o| o.get_untracked())
        };
        // Opens menu `index` (closing the others).
        let switch_to = {
            let (opens, focus_firsts) = (opens.clone(), focus_firsts.clone());
            Rc::new(move |index: usize, focus_first: bool| {
                batch(|| {
                    for (i, open) in opens.iter().enumerate() {
                        if i != index && open.get_untracked() {
                            open.set(false);
                        }
                    }
                    focus_firsts[index].set(focus_first);
                    opens[index].set(true);
                })
            })
        };

        let mut items = Vec::new();
        for (index, (title, menu)) in self.menus.into_iter().enumerate() {
            let open = opens[index];
            let content = text(title).build();
            let id = LazyId::new();
            let initial = bind_widget::<InteractWidget, _>(
                &id,
                move || InteractState {
                    expanded: Some(open.get()),
                    has_popup: true,
                    ..InteractState::default()
                },
                InteractWidget::set_state,
            );
            let widget = NewWidget::new(InteractWidget::new(
                content.widget,
                Role::MenuItem,
                InteractFlags {
                    focusable: true,
                    activate: true,
                    nav_keys: true,
                    watch: true,
                    ..InteractFlags::default()
                },
                initial,
            ));
            let item_id = widget.id();
            id.set(item_id);
            ids.borrow_mut().push(item_id);

            let (switch, any_open_item, ids_item) =
                (switch_to.clone(), any_open.clone(), ids.clone());
            bridge::on_typed_action::<InteractAction>(item_id, move |action| match action {
                InteractAction::Activate(_) => {
                    if open.get_untracked() {
                        open.set(false);
                    } else {
                        switch(index, false);
                    }
                }
                InteractAction::Hover(true) => {
                    if any_open_item().is_some_and(|i| i != index) {
                        switch(index, false);
                    }
                }
                InteractAction::Nav(NavKey::Down) => switch(index, true),
                InteractAction::Nav(key @ (NavKey::Left | NavKey::Right)) => {
                    let step = if *key == NavKey::Left { count - 1 } else { 1 };
                    let ids = ids_item.borrow();
                    bridge::queue_focus(ids[(index + step) % count]);
                }
                _ => {}
            });

            let switch = switch_to.clone();
            let horizontal: Rc<dyn Fn(i32)> = Rc::new(move |direction: i32| {
                let next = (index as i32 + direction).rem_euclid(count as i32) as usize;
                switch(next, true);
            });
            menu_layer(
                open,
                Rc::new(Cell::new(MenuAnchor::Below(item_id))),
                menu,
                Some(horizontal),
                focus_firsts[index].clone(),
            );
            items.push(
                Element::new(widget)
                    .style(move |s| {
                        let t = theme();
                        s.padding_xy(crate::space(10.0), crate::space(4.0))
                            .rounded_small()
                            .when(open.get(), |s| s.background(t.control_active))
                            .hovered(|s| s.background(t.control_hover))
                            .focused(|s| s.background(t.control_hover))
                    })
                    .into_any(),
            );
        }
        let bar = row(items)
            .style(|s| s.gap(crate::space(2.0)).padding(crate::space(2.0)))
            .build();
        Element::new(NewWidget::new(InteractWidget::new(
            bar.widget,
            Role::MenuBar,
            InteractFlags::default(),
            InteractState::default(),
        )))
    }
}
