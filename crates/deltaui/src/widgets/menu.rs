//! Menus: context menus, menu buttons and menu bars, with submenus, check and radio items,
//! shortcut hints and full keyboard navigation.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # #[derive(Clone, PartialEq)] enum Sort { Name, Size }
//! # fn main() { let _ = {
//! # let sort = signal(Sort::Name);
//! # let file = 1_u32;
//! # let file_row = text("notes.txt");
//! # let open = |f: u32| {};
//! # let rename = |f: u32| {};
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
//! # }; }
//! ```

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use accesskit::Role;
use deltaui_reactive::{Owner, Signal, StoredValue, batch, timeout};
use kurbo::Point;
use taffy::NodeId;

use crate::shortcuts::Shortcut;
use crate::theme::theme;
use crate::tree::{LayerGroup, with_tree};
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::overlay::{OverlaySpec, Side, layer_view};
use crate::widgets::{
    Icon, InteractAction, InteractFlags, InteractState, NavKey, column, divider, icon, interact,
    row, scroll, text,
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
    pub fn disabled(mut self, f: impl deltaui_reactive::IntoReactive<bool> + 'static) -> Self {
        let f = deltaui_reactive::IntoReactive::into_reactive(f).into_fn();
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
    Check(deltaui_reactive::Binding<bool>),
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
    pub fn check(
        mut self,
        item: impl Into<MenuItem>,
        value: impl Into<deltaui_reactive::Binding<bool>>,
    ) -> Self {
        self.entries
            .push(Entry::Item(item.into(), Kind::Check(value.into())));
        self
    }

    /// One of several options: marked while `value == option`, selecting it sets `value`.
    pub fn radio<T: PartialEq + Clone + 'static>(
        mut self,
        item: impl Into<MenuItem>,
        value: impl Into<deltaui_reactive::Binding<T>>,
        option: T,
    ) -> Self {
        let value: deltaui_reactive::Binding<T> = value.into();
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

/// What surrounds the entries of a menu as tall as its window: padding, border and the
/// distance to the window's edges.
const MENU_CHROME: f64 = 20.0;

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
    /// The component that opened the menu: entries act in it, so what they start (a paste, a
    /// confirmation) isn't ended by the menu closing.
    opener: Option<Owner>,
}

struct BuiltMenu {
    element: Element,
    container: NodeId,
    first_item: Option<NodeId>,
}

type NavList = Rc<RefCell<Vec<(NodeId, Option<Rc<dyn Fn() -> bool>>)>>>;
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
    let target = items[target].0;
    crate::input::focus(target);
    with_tree(|t| t.reveal(target));
}

fn item_style(s: crate::Style) -> crate::Style {
    let t = theme();
    let s = s
        .padding_xy(crate::space(10.0), crate::space(5.0))
        .rounded_small()
        .fill_width()
        // Translucent, so the inherited text color stays readable in both themes.
        .when_focused(|s| s.background(t.accent.with_alpha(0.28)))
        .when_disabled(|s| s.color(t.text_disabled));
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
                // The space around the line is a container's padding: the line's own padding
                // would be drawn in its color.
                children.push(
                    crate::widgets::container(divider())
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
            icon(move || match &checked {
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
        let item_node: Rc<Cell<Option<NodeId>>> = Rc::default();
        let role = match &kind {
            Kind::Check(_) => Role::MenuItemCheckBox,
            Kind::Radio(..) => Role::MenuItemRadio,
            _ => Role::MenuItem,
        };

        // Submenu: its own layer next to this entry.
        let first_sub_item: Rc<Cell<Option<NodeId>>> = Rc::default();
        let focus_first = Rc::new(Cell::new(false));
        if let Kind::Submenu(sub) = &kind {
            submenus.borrow_mut().push((index, open_sub));
            let sub = sub.clone();
            let sub_cx = MenuCtx {
                close_self: Some(Rc::new(move || open_sub.set(false))),
                ..cx.clone()
            };
            let group = cx.group.clone();
            let first_for_build = first_sub_item.clone();
            let (item_node, focus_first, first) = (
                item_node.clone(),
                focus_first.clone(),
                first_sub_item.clone(),
            );
            let _ = layer_view(
                open_sub,
                move || OverlaySpec {
                    anchor: item_node.get(),
                    placement: Some((Side::Right, 6.0, false)),
                    group: Some(group.clone()),
                    focus: false,
                    ..Default::default()
                },
                Rc::new(move || {
                    let built = build_menu(sub(), sub_cx.clone());
                    first_for_build.set(built.first_item);
                    if focus_first.take()
                        && let Some(f) = built.first_item
                    {
                        // Focus once the layer exists.
                        focus_when_mounted(f, 8);
                    }
                    let _ = &first;
                    built.element
                }),
            );
        }
        let open_submenu = {
            let (first, focus_first) = (first_sub_item.clone(), focus_first.clone());
            move |by_keyboard: bool| {
                if open_sub.get_untracked() {
                    if by_keyboard && let Some(first) = first.get() {
                        crate::input::focus(first);
                    }
                } else {
                    focus_first.set(by_keyboard);
                    open_sub.set(true);
                }
            }
        };

        let is_disabled_view = is_disabled.clone();
        let (cx_item, nav_item, submenus_item) = (cx.clone(), nav.clone(), submenus.clone());
        let element = interact(
            content,
            role,
            InteractFlags {
                focusable: true,
                activate: true,
                focus_on_hover: true,
                nav_keys: true,
                watch: true,
                ..Default::default()
            },
            InteractState {
                checked: checked.as_ref().map(|c| c()),
                expanded: is_submenu.then_some(false),
                has_popup: is_submenu,
                ..Default::default()
            },
            move |action| match action {
                InteractAction::Activate(_) => {
                    if is_disabled() {
                        return;
                    }
                    match &mut kind {
                        Kind::Submenu(_) => open_submenu(true),
                        Kind::Action(f) => batch(|| {
                            (cx_item.close_all)();
                            in_opener(cx_item.opener, f);
                        }),
                        Kind::Check(value) => batch(|| {
                            (cx_item.close_all)();
                            value.update(|v| *v = !*v);
                        }),
                        Kind::Radio(_, f) => batch(|| {
                            (cx_item.close_all)();
                            in_opener(cx_item.opener, f);
                        }),
                    }
                }
                InteractAction::Focus(true) => {
                    focused.update_value(|f| *f = Some(index));
                    // Close other submenus, unless the pointer is on its way into one.
                    let submenus = submenus_item.clone();
                    timeout(SUBMENU_DELAY, move || {
                        if focused
                            .try_with_value(|f| *f != Some(index))
                            .unwrap_or(true)
                        {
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
                            if hovered
                                .try_with_value(|h| *h == Some(index))
                                .unwrap_or(false)
                            {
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
            },
        );
        item_node.set(Some(element.id));
        nav.borrow_mut().push((element.id, disabled.clone()));
        children.push(
            element
                .style(item_style)
                .disabled(is_disabled_view)
                .into_any(),
        );
    }

    // A menu that is taller than its window scrolls.
    let mut entries = scroll(column(children));
    if let Some(window) = crate::window::current_window_handle() {
        let (size, bars) = (window.size(), window.safe_area());
        let room = size.height - bars.top - bars.bottom - MENU_CHROME;
        entries = entries.max_height(room.max(0.0));
    }
    let list = column((entries,)).build();
    let nav_menu = nav.clone();
    let list = interact(
        list,
        Role::Menu,
        InteractFlags {
            focusable: true,
            nav_keys: true,
            ..Default::default()
        },
        InteractState::default(),
        move |action| match action {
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
        },
    );
    let container = list.id;
    // The first entry that can be chosen (opened from the keyboard, it takes the focus).
    let first_item = {
        let nav = nav.borrow();
        nav.iter()
            .find(|(_, disabled)| !disabled.as_ref().is_some_and(|d| d()))
            .or(nav.first())
            .map(|(id, _)| *id)
    };
    let element = list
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

/// Runs an entry's action in the component that opened the menu (while it lives).
fn in_opener(opener: Option<Owner>, f: &mut Box<dyn FnMut()>) {
    match opener {
        Some(o) if !o.is_disposed() => deltaui_reactive::run_handler(o, f),
        Some(_) => (),
        None => f(),
    }
}

/// Where a menu opens.
#[derive(Clone, Copy)]
pub(crate) enum MenuAnchor {
    /// At a point (context menus).
    Point(Point),
    /// Below a node (menu buttons, menu bars).
    Below(NodeId),
}

/// Shows `menu` in a layer while `open` is true.
pub(crate) fn menu_layer(
    open: Signal<bool>,
    anchor: Rc<Cell<MenuAnchor>>,
    menu: Rc<dyn Fn() -> Menu>,
    horizontal: Option<Rc<dyn Fn(i32)>>,
    focus_first: Rc<Cell<bool>>,
) {
    let opener = Owner::current();
    let group: LayerGroup = Rc::default();
    let first_item: Rc<Cell<Option<NodeId>>> = Rc::default();
    let container: Rc<Cell<Option<NodeId>>> = Rc::default();
    let (layer_group, layer_first, layer_container) =
        (group.clone(), first_item.clone(), container.clone());
    let _ = layer_view(
        open,
        move || {
            let mut spec = OverlaySpec {
                dismiss_outside: true,
                escape: true,
                group: Some(layer_group.clone()),
                ..Default::default()
            };
            match anchor.get() {
                MenuAnchor::Point(at) => {
                    // A zero-size anchor at the point: the menu opens at the pointer.
                    spec.anchor = None;
                    spec.at_point = Some((at.x, at.y));
                }
                MenuAnchor::Below(id) => {
                    spec.anchor = Some(id);
                    spec.keep = vec![id];
                }
            }
            spec.focus_node = if focus_first.take() {
                layer_first.get()
            } else {
                layer_container.get()
            }
            .map(Some);
            spec
        },
        Rc::new(move || {
            let cx = MenuCtx {
                close_all: Rc::new(move || open.set(false)),
                group: group.clone(),
                horizontal: horizontal.clone(),
                close_self: None,
                opener,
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
    mods: crate::view::Mods,
}

pub(crate) fn context_menu<V>(inner: V, menu: impl Fn() -> Menu + 'static) -> ContextMenu<V> {
    ContextMenu {
        mods: Default::default(),
        inner,
        menu: Rc::new(menu),
    }
}

impl<V: View> crate::view::Widget for ContextMenu<V> {
    fn build_node(self) -> Element {
        let child = self.inner.build();
        let open = Signal::new(false);
        let anchor = Rc::new(Cell::new(MenuAnchor::Point(Point::ZERO)));
        let focus_first = Rc::new(Cell::new(false));
        let (anchor_action, focus_action) = (anchor.clone(), focus_first.clone());
        let child = interact(
            child,
            Role::GenericContainer,
            InteractFlags {
                context_menu: true,
                ..Default::default()
            },
            InteractState::default(),
            move |action| {
                if let InteractAction::ContextMenu { at, keyboard } = action {
                    anchor_action.set(MenuAnchor::Point(*at));
                    // Opened from the keyboard (Menu key): start on the first entry.
                    focus_action.set(*keyboard);
                    // Reopens at the new position if it was open already.
                    open.set(false);
                    open.set(true);
                }
            },
        );
        menu_layer(open, anchor, self.menu, None, focus_first);
        child
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[V: View] ContextMenu<V>);

/// A menu that is opened from code; see [`popup_menu`].
#[derive(Clone)]
pub struct PopupMenu {
    open: Signal<bool>,
    anchor: Rc<Cell<MenuAnchor>>,
}

impl PopupMenu {
    /// Opens the menu with its corner at `at`, in window coordinates (a pointer event's
    /// `wx` and `wy`). An open one moves there.
    pub fn open_at(&self, at: Point) {
        self.anchor.set(MenuAnchor::Point(at));
        self.open.set(false);
        self.open.set(true);
    }
}

/// A context menu for a view that handles the pointer itself, where
/// [`ViewExt::context_menu`](crate::ViewExt::context_menu) would take the secondary button
/// away from it. Call it inside the component that owns the view; the menu goes with it.
/// `menu` runs each time the menu opens.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let popup = popup_menu(|| menu().item("Paste", || {}));
/// // In the view's own pointer handler:
/// popup.open_at(kurbo::Point::new(120.0, 80.0));
/// # }; }
/// ```
pub fn popup_menu(menu: impl Fn() -> Menu + 'static) -> PopupMenu {
    let open = Signal::new(false);
    let anchor = Rc::new(Cell::new(MenuAnchor::Point(Point::ZERO)));
    menu_layer(
        open,
        anchor.clone(),
        Rc::new(menu),
        None,
        Rc::new(Cell::new(false)),
    );
    PopupMenu { open, anchor }
}

// --- MARK: Menu button

crate::view::element_view!(
    /// What [`menu_button`] returns.
    MenuButtonView
);

/// A button that opens a menu below itself.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let export_png = || {};
/// # let export_svg = || {};
/// ui! {
///     menu_button("Export", move || menu().item("PNG", export_png).item("SVG", export_svg))
/// }
/// # }; }
/// ```
pub fn menu_button(
    label: impl IntoText + 'static,
    menu: impl Fn() -> Menu + 'static,
) -> MenuButtonView {
    MenuButtonView::new(move || {
        // The arrow stays at the edge of a button that is wider than its text.
        let label = text(label).ellipsis().flex(1.0);
        let content = row((label, icon(Icon::ChevronDown)))
            .align(crate::widgets::Align::Center)
            .style(|s| s.gap(crate::space(6.0)))
            .build();
        opens_menu(content, menu).style(button_style).build()
    })
}

/// A [`menu_button`] that shows only an icon, such as the three dots after a list's row.
/// Like an [`icon_button`](crate::icon_button) it has no frame until hovered. `label` is the
/// name screen readers announce.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let (rename, delete) = (|| {}, || {});
/// ui! {
///     icon_menu_button(Icon::svg(icons::ELLIPSIS_VERTICAL), "More", move || {
///         menu().item("Rename", rename).item("Delete", delete)
///     })
/// }
/// # }; }
/// ```
pub fn icon_menu_button(
    image: Icon,
    label: impl IntoText + 'static,
    menu: impl Fn() -> Menu + 'static,
) -> MenuButtonView {
    MenuButtonView::new(move || {
        let content = row((icon(image).size(18.0),))
            .justify(crate::widgets::Justify::Center)
            .align(crate::widgets::Align::Center)
            .build();
        opens_menu(content, menu)
            .accessible_name(label)
            .style(|s| {
                let t = theme();
                s.padding(crate::space(6.0))
                    .min_height(crate::control_height())
                    .min_width(crate::control_height())
                    .rounded()
                    .color(t.text_muted)
                    .when_hovered(|s| s.background(t.control_hover))
                    .when_pressed(|s| s.background(t.control_active))
                    .when_focused(|s| s.background(t.control_hover))
            })
            .build()
    })
}

/// Makes `content` a button that opens a menu below itself.
fn opens_menu(content: Element, menu: impl Fn() -> Menu + 'static) -> Element {
    let open = Signal::new(false);
    let focus_first = Rc::new(Cell::new(false));
    let focus_action = focus_first.clone();
    let button = interact(
        content,
        Role::Button,
        InteractFlags {
            focusable: true,
            activate: true,
            nav_keys: true,
            ..Default::default()
        },
        InteractState {
            expanded: Some(false),
            has_popup: true,
            ..Default::default()
        },
        move |action| match action {
            InteractAction::Activate(_) => open.update(|o| *o = !*o),
            InteractAction::Nav(NavKey::Down) => {
                focus_action.set(true);
                open.set(true);
            }
            _ => {}
        },
    );
    let button_id = button.id;
    with_tree(|t| t.set_cursor(button_id, crate::tree::Cursor::Pointer));
    menu_layer(
        open,
        Rc::new(Cell::new(MenuAnchor::Below(button_id))),
        Rc::new(menu),
        None,
        focus_first,
    );
    button
}

pub(crate) fn button_style(s: crate::Style) -> crate::Style {
    let t = theme();
    s.padding_xy(crate::space(12.0), crate::space(6.0))
        .min_height(crate::control_height())
        .rounded()
        .background(t.control)
        .border(crate::theme::border_width(), t.border)
        .when_hovered(|s| s.background(t.control_hover).border_color(t.border_hover))
        .when_pressed(|s| s.background(t.control_active))
        .when_focused(|s| s.border_color(t.focus))
}

// --- MARK: Menu bar

/// A menu bar: a row of menus that open on click and switch on hover while one is open.
/// Left and right arrow keys move between the menus.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let (open, quit, undo) = (|| {}, || {}, || {});
/// ui! {
///     menu_bar()
///         .menu("File", move || menu().item("Open…", open).item("Quit", quit))
///         .menu("Edit", move || menu().item("Undo", undo))
/// }
/// # }; }
/// ```
pub fn menu_bar() -> MenuBar {
    MenuBar {
        mods: Default::default(),
        menus: Vec::new(),
    }
}

/// A menu bar; see [`menu_bar`].
pub struct MenuBar {
    menus: Vec<(TextSource, Rc<dyn Fn() -> Menu>)>,
    mods: crate::view::Mods,
}

impl MenuBar {
    /// Adds a top-level menu.
    pub fn menu(mut self, title: impl IntoText, menu: impl Fn() -> Menu + 'static) -> Self {
        self.menus.push((title.into_text(), Rc::new(menu)));
        self
    }
}

impl crate::view::Widget for MenuBar {
    fn build_node(self) -> Element {
        let count = self.menus.len();
        let opens: Vec<Signal<bool>> = (0..count).map(|_| Signal::new(false)).collect();
        let opens = Rc::new(opens);
        let ids: Rc<RefCell<Vec<NodeId>>> = Rc::default();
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
            let (switch, any_open_item, ids_item) =
                (switch_to.clone(), any_open.clone(), ids.clone());
            let element = interact(
                content,
                Role::MenuItem,
                InteractFlags {
                    focusable: true,
                    activate: true,
                    nav_keys: true,
                    watch: true,
                    ..Default::default()
                },
                InteractState {
                    expanded: Some(false),
                    has_popup: true,
                    ..Default::default()
                },
                move |action| match action {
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
                        crate::input::focus(ids[(index + step) % count]);
                    }
                    _ => {}
                },
            );
            let item_id = element.id;
            ids.borrow_mut().push(item_id);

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
                element
                    .style(move |s| {
                        let t = theme();
                        s.padding_xy(crate::space(10.0), crate::space(4.0))
                            .rounded_small()
                            .when(open.get(), |s| s.background(t.control_active))
                            .when_hovered(|s| s.background(t.control_hover))
                            .when_focused(|s| s.background(t.control_hover))
                    })
                    .into_any(),
            );
        }
        let bar = row(items)
            .style(|s| s.gap(crate::space(2.0)).padding(crate::space(2.0)))
            .build();
        interact(
            bar,
            Role::MenuBar,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        )
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget MenuBar);

pub(crate) use crate::input::focus_when_mounted;
