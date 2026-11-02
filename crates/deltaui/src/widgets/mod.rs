//! The widgets: views that build nodes of the tree.

mod basic;
mod bars;
#[cfg(feature = "chart")]
mod chart;
mod collapsible;
pub(crate) mod controls;
mod editor;
mod touch_selection;
mod dialogs;
mod date;
mod display;
mod dnd;
mod dropdown;
mod extras;
mod fields;
mod form;
mod gesture;
mod icon;
mod interact;
mod media;
mod menu;
#[cfg(feature = "node-editor")]
pub mod node_editor;
mod number;
mod rich_text;
#[cfg(feature = "schema-form")]
mod schema_form;
mod rows;
mod table;
mod tree;
mod tabs;
mod terminal;
mod toast;
mod visuals;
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
pub use bars::{segmented, sidebar, sidebar_routed, status_bar, toolbar, SegmentedView, SidebarView, ToolbarView};
pub use extras::{accordion, banner, breadcrumbs, chip, load_more, pagination, range_slider, stepper, tag_input, tag_input_with, wrap, AccordionView, BannerKind, BannerView, ChipView, RangeSliderView, WrapView};
pub use display::{canvas, image, image_async, selectable_text, AsyncImageView, Fit, ImageError, ImageSource, ImageView, MAX_IMAGE_SIDE};
pub use visuals::{avatar, avatar_group, badged, circular_progress, color_picker, segmented_progress, skeleton, skeleton_circle, skeleton_text, timeline, AvatarGroupView, AvatarView, BadgedView, CircularProgressView, ColorPickerView, SkeletonView, TimelineItem};
pub use media::{carousel, image_viewer, lightbox, CarouselView};
pub use number::{number_input, select, NumberInputView, SelectView, Steppable};
pub use form::{field, labelled, validate, AccessibleName, FieldView, Form, Validation};
pub(crate) use form::accessible_name;
pub use date::{calendar, date_picker, time_input, CalendarView, DatePickerView};
pub use rich_text::{link, markdown, open_url, rich_text, span, Span};
pub use terminal::{terminal, LineKind, TerminalLine, TerminalView};
#[cfg(feature = "chart")]
pub use chart::{bar_chart, donut_chart, format_compact, line_chart, series, sparkline, zero_fill, ChartData, ChartView, Series, SparklineView};
#[cfg(feature = "node-editor")]
pub use node_editor::{
    node_editor, type_color, Arrange, ArrangeDirection, BorderStyle, ConnectError, Connection, ConnectionDrop, ContextEvent, ContextTarget, GraphData, NodeEditorView, NodeGraph, NodeSpec, NodeStyle, Port, PortRef, PortSide, Selection, Viewport, BODY_BOTTOM, BODY_TOP, HEADER_HEIGHT, LINE_HEIGHT, MIN_NODE_WIDTH, PORT_RADIUS, ROW_HEIGHT,
};
#[cfg(feature = "schema-form")]
pub use schema_form::{default_for_schema, schema_form, validate_schema, SchemaError, SchemaFormView};
pub use toast::{show_toast, toast, Toast, ToastHandle, ToastKind};
pub use tooltip::Tooltip;
pub(crate) use tooltip::{tooltip, tooltip_view};
pub use svg::{svg, svg_dynamic, SvgError, SvgSource, SvgView};

pub use overlay::{drawer, modal, popover, DrawerView, Edge};
pub(crate) use overlay::{close_overlay, layer_view, open_overlay, Overlay, OverlaySpec, Placement, Side};
pub use layout::*;
