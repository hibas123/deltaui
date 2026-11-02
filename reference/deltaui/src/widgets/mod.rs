//! Built-in views.

mod bars;
mod basic;
#[cfg(feature = "chart")]
mod chart;
mod collapsible;
mod date;
pub(crate) mod dialogs;
mod display;
mod dnd;
mod dropdown;
mod extras;
mod fields;
mod form;
mod gesture;
mod icon;
mod input;
mod interact;
mod layout;
mod media;
pub(crate) mod menu;
#[cfg(feature = "node-editor")]
mod node_editor;
pub(crate) mod overlay;
mod rich_text;
pub(crate) mod rows;
#[cfg(feature = "schema-form")]
mod schema_form;
mod spinner;
pub(crate) mod svg;
mod table;
mod tabs;
mod terminal;
mod toast;
mod touch_selection;
pub use touch_selection::SelectionHandle;
mod tooltip;
mod tree;
pub(crate) mod virtual_list;
pub(crate) mod virtual_scroll;
mod visuals;

pub use bars::{
    SegmentedView, SidebarView, ToolbarView, segmented, sidebar, sidebar_routed, status_bar,
    toolbar,
};
pub use basic::*;
#[cfg(feature = "chart")]
pub use chart::{
    ChartData, ChartView, Series, SparklineView, bar_chart, donut_chart, format_compact,
    line_chart, series, sparkline, zero_fill,
};
pub use collapsible::*;
pub use date::{CalendarView, Date, DatePickerView, Time, calendar, date_picker, time_input};
pub use dialogs::{AlertDialog, ConfirmDialog, DialogFuture, PromptDialog, alert, confirm, prompt};
pub use dialogs::{dialog_style, dialog_title_style};
pub use display::*;
pub use dnd::{Draggable, DropTarget, is_dragging};
pub(crate) use dnd::{draggable, drop_target};
pub use dropdown::{
    ComboboxView, DropdownOption, DropdownView, combobox, dropdown, dropdown_dynamic,
};
pub use extras::{
    AccordionView, BannerKind, BannerView, ChipView, RangeChanged, RangeSliderView,
    RangeSliderWidget, WrapView, accordion, banner, breadcrumbs, chip, load_more, pagination,
    range_slider, stepper, tag_input, tag_input_with, wrap,
};
pub use fields::{
    PasswordAction, PasswordInputView, PasswordWidget, SearchFieldView, password_input,
    search_field,
};
pub use form::{FieldView, Form, Validation, field, labelled, validate};
pub use gesture::*;
pub use icon::*;
pub use input::*;
pub use interact::*;
pub use layout::*;
pub use media::{CarouselView, carousel, image_viewer, lightbox};
pub(crate) use menu::context_menu;
pub use menu::{ContextMenu, Menu, MenuBar, MenuItem, menu, menu_bar, menu_button, menu_item};
#[cfg(feature = "node-editor")]
pub use node_editor::{
    Arrange, ArrangeDirection, BODY_BOTTOM, BODY_TOP, BorderStyle, ConnectError, Connection,
    ConnectionDrop, ContextEvent, ContextTarget, GraphData, HEADER_HEIGHT, LINE_HEIGHT,
    MIN_NODE_WIDTH, Node, NodeEditorView, NodeGraph, NodeId, NodeSpec, NodeStyle, PORT_RADIUS,
    Port, PortRef, PortSide, ROW_HEIGHT, Selection, Viewport, node_editor, type_color,
};
pub use overlay::*;
pub use rich_text::{RichTextWidget, Span, link, markdown, open_url, rich_text, span};
pub use rows::{move_item, reorderable_list};
#[cfg(feature = "schema-form")]
pub use schema_form::{
    SchemaError, SchemaFormView, default_for_schema, schema_form, validate_schema,
};
pub use spinner::SpinnerWidget;
pub use svg::{SvgError, SvgSource, SvgView, SvgWidget, svg, svg_dynamic};
pub use table::{TableColumn, TableView, table, table_column};
pub use tabs::{DynamicTabsView, TabsView, dynamic_tabs, tab_indicator_style, tab_style, tabs};
pub use terminal::{LineKind, TerminalLine, TerminalView, terminal};
pub use toast::{Toast, ToastHandle, ToastKind, show_toast, toast};
pub use tooltip::Tooltip;
pub(crate) use tooltip::{tooltip, tooltip_view};
pub use tree::{TreeView, tree, tree_async};
pub use virtual_list::*;
pub use visuals::{
    AvatarGroupView, AvatarView, BadgedView, CircularProgressView, ColorPickerView, SkeletonView,
    SkeletonWidget, TimelineItem, avatar, avatar_group, badged, circular_progress, color_picker,
    segmented_progress, skeleton, skeleton_circle, skeleton_text, timeline,
};
