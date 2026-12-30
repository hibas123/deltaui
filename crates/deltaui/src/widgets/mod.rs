//! The widgets: views that build nodes of the tree.

mod bars;
mod basic;
#[cfg(feature = "chart")]
mod chart;
mod collapsible;
pub(crate) mod controls;
mod date;
mod dialogs;
mod display;
mod dnd;
mod dropdown;
mod editor;
mod extras;
mod fields;
mod form;
mod gesture;
mod grouped_list;
mod icon;
mod interact;
mod key_value;
mod kit;
mod layout;
#[cfg(feature = "markdown-editor")]
mod markdown_editor;
mod media;
mod menu;
#[cfg(feature = "node-editor")]
pub mod node_editor;
mod number;
pub(crate) mod overlay;
#[cfg(feature = "pdf")]
mod pdf;
#[cfg(feature = "pdf")]
mod pdf_select;
#[cfg(feature = "pdf")]
mod pdf_text;
pub(crate) mod rich_text;
mod rows;
#[cfg(feature = "schema-form")]
mod schema_form;
pub(crate) mod styles;
pub(crate) mod svg;
mod table;
mod tabs;
mod terminal;
mod text_doc;
mod themed;
pub(crate) mod toast;
mod tooltip;
pub(crate) mod touch;
mod touch_selection;
mod tree;
mod virtual_scroll;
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
pub use collapsible::{CollapsibleView, collapsible};
pub use controls::*;
pub use date::{CalendarView, DatePickerView, calendar, date_picker, time_input};
pub use dialogs::{
    AlertDialog, ConfirmDialog, DialogFuture, PromptDialog, alert, confirm, dialog_style,
    dialog_title_style, prompt,
};
// The built-in file picker (not on the web) and the camera dialog.
#[cfg(any(not(target_arch = "wasm32"), feature = "camera"))]
// The built-in file picker (not on the web) and the camera build their dialogs from these.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use dialogs::main_button;
#[cfg(any(not(target_arch = "wasm32"), feature = "camera"))]
pub(crate) use dialogs::show as show_modal;
pub use display::{
    AsyncImageView, Fit, ImageError, ImageSource, ImageView, MAX_IMAGE_SIDE, canvas, image,
    image_async, selectable_text,
};
pub use dnd::{Draggable, DropTarget, dragged, is_dragging};
pub(crate) use dnd::{draggable, drop_target, source as dnd_source};
#[allow(deprecated)]
pub use dropdown::{
    ComboboxView, DropdownOption, DropdownView, combobox, dropdown, dropdown_dynamic,
};
#[allow(deprecated)]
pub use extras::{
    AccordionView, BannerKind, BannerView, ChipView, RangeSliderView, WrapView, accordion, banner,
    breadcrumbs, chip, load_more, pagination, range_slider, stepper, tag_input, tag_input_with,
    wrap,
};
pub use fields::*;
pub(crate) use form::accessible_name;
pub use form::{
    AccessibleName, FieldView, Form, FormGrid, Validation, field, form_grid, labelled, validate,
};
pub use gesture::{DragEvent, DragPhase, Gestures, PinchEvent, TapEvent};
pub use grouped_list::{GroupedList, GroupedListHandle, Listing, grouped_list};
pub use icon::*;
pub use interact::{InteractAction, InteractFlags, InteractState, NavKey};
pub(crate) use interact::{interact, set_state};
pub use key_value::{KeyValueEditor, key_value_editor};
pub use kit::*;
#[cfg(feature = "markdown-editor")]
pub use markdown_editor::{
    Completion, CompletionRequest, LinkTarget, MarkdownBlock, MarkdownCommand, MarkdownEditorView,
    MarkdownHandle, TableAlign, TableCommand, markdown_editor,
};
pub use media::{CarouselView, carousel, image_viewer, lightbox};
pub(crate) use menu::context_menu;
pub use menu::{
    ContextMenu, Menu, MenuBar, MenuItem, PopupMenu, icon_menu_button, menu, menu_bar, menu_button,
    menu_item, popup_menu,
};
#[cfg(feature = "node-editor")]
pub use node_editor::{
    Arrange, ArrangeDirection, BODY_BOTTOM, BODY_TOP, BorderStyle, ConnectError, Connection,
    ConnectionDrop, ContextEvent, ContextTarget, GraphData, HEADER_HEIGHT, LINE_HEIGHT,
    MIN_NODE_WIDTH, NodeEditorView, NodeGraph, NodeSpec, NodeStyle, PORT_RADIUS, Port, PortRef,
    PortSide, ROW_HEIGHT, Selection, Viewport, node_editor, type_color,
};
#[allow(deprecated)]
pub use number::{NumberInputView, SelectView, Steppable, number_input, select};
#[cfg(feature = "pdf")]
pub use pdf::{PdfDocument, PdfError, PdfPageView, PdfView, pdf_page, pdf_view};
#[cfg(feature = "pdf")]
pub use pdf_select::PdfSearch;
#[allow(deprecated)]
pub use rich_text::{
    Markdown, SelectionGroup, Span, link, markdown, open_url, rich_text, selectable_markdown,
    selectable_rich_text, span,
};
pub use rows::{ReorderableListView, move_item, reorderable_list};
#[cfg(feature = "schema-form")]
pub use schema_form::{
    SchemaError, SchemaFormView, default_for_schema, schema_form, validate_schema,
};
#[allow(deprecated)]
pub use svg::{SvgError, SvgSource, SvgView, svg, svg_dynamic};
pub use table::{TableColumn, TableView, table, table_column};
pub use tabs::{
    DraggedTab, DynamicTabsView, TabsView, dynamic_tabs, tab_indicator_style, tab_style, tabs,
};
pub use terminal::{LineKind, TerminalLine, TerminalView, terminal};
pub use toast::{ActionToast, Toast, ToastHandle, ToastKind, show_toast, toast};
pub use tooltip::Tooltip;
pub(crate) use tooltip::{tooltip, tooltip_view};
pub use tree::{TreeView, tree, tree_async};
pub(crate) use virtual_scroll::{VirtualCtl, virtual_list_ctl};
pub use virtual_scroll::{virtual_list, virtual_list_following};
pub use visuals::{
    AvatarGroupView, AvatarView, BadgedView, CircularProgressView, ColorPickerView, SkeletonView,
    TimelineItem, avatar, avatar_group, badged, circular_progress, color_picker,
    segmented_progress, skeleton, skeleton_circle, skeleton_text, timeline,
};

pub use layout::*;
pub use overlay::{DrawerView, Edge, drawer, modal, popover};
pub use themed::{ThemedView, themed};
