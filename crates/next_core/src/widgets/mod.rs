//! The widgets: views that build nodes of the tree.

mod basic;
mod collapsible;
mod controls;
mod editor;
mod dialogs;
mod dnd;
mod dropdown;
mod fields;
mod gesture;
mod icon;
mod interact;
mod menu;
mod rows;
mod table;
mod tree;
mod tabs;
mod toast;
mod virtual_scroll;
mod tooltip;
pub(crate) mod svg;
mod overlay;
mod layout;
pub(crate) mod touch;
pub(crate) mod styles;

pub use basic::*;
pub use controls::*;
pub use fields::*;
pub use gesture::{DragEvent, DragPhase, Gestures, PinchEvent, TapEvent};
pub use icon::*;
pub use interact::{InteractAction, InteractFlags, InteractState, NavKey};
pub(crate) use interact::{interact, set_state};
pub use menu::{menu, menu_bar, menu_button, menu_item, ContextMenu, Menu, MenuBar, MenuItem};
pub(crate) use menu::context_menu;
pub use dialogs::{alert, confirm, dialog_style, dialog_title_style, prompt, AlertDialog, ConfirmDialog, DialogFuture, PromptDialog};
pub(crate) use dialogs::{main_button, show as show_modal};
pub use dnd::{is_dragging, DropTarget, Draggable};
pub(crate) use dnd::{draggable, drop_target};
pub use tabs::{dynamic_tabs, tab_indicator_style, tab_style, tabs, DynamicTabsView, TabsView};
pub use collapsible::{collapsible, CollapsibleView};
pub use virtual_scroll::virtual_list;
pub(crate) use virtual_scroll::{virtual_list_ctl, virtual_list_fit, VirtualCtl};
pub use rows::{move_item, reorderable_list};
pub use table::{table, table_column, TableColumn, TableView};
pub use tree::{tree, tree_async, TreeView};
pub use dropdown::{combobox, dropdown, dropdown_dynamic, ComboboxView, DropdownOption, DropdownView};
pub use toast::{show_toast, toast, Toast, ToastHandle, ToastKind};
pub use tooltip::Tooltip;
pub(crate) use tooltip::{tooltip, tooltip_view};
pub use svg::{svg, svg_dynamic, SvgError, SvgSource, SvgView};

/// The largest side of an image the GPU renderer takes.
pub const MAX_IMAGE_SIDE: u32 = 4096;
pub use overlay::{drawer, modal, popover, DrawerView, Edge};
pub(crate) use overlay::{close_overlay, layer_view, open_overlay, Overlay, OverlaySpec, Placement, Side};
pub use layout::*;
