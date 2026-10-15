//! A GUI library with SolidJS-style fine-grained reactivity, built on Masonry.
//!
//! Components are plain functions that run **once**. Dynamic parts are closures that read
//! signals; when a signal changes, only the widgets depending on it are updated.
//!
//! # Getting started
//!
//! Add the dependency (from git until Masonry's next release makes a crates.io release
//! possible):
//!
//! ```toml
//! [dependencies]
//! nativegui = { git = "https://example.com/your/nativegui.git" }
//!
//! # Vello and Parley are very slow unoptimized; optimize dependencies in dev builds.
//! [profile.dev.package."*"]
//! opt-level = 2
//! ```
//!
//! A first app:
//!
//! ```no_run
//! use nativegui::prelude::*;
//!
//! fn counter() -> impl View {
//!     let count = signal(0);
//!     column((
//!         text(move || format!("Count: {}", count.get())).font_size(24.0),
//!         row((
//!             button("−").on_click(move || count.update(|c| *c -= 1)),
//!             button("+").on_click(move || count.update(|c| *c += 1)),
//!         )),
//!     ))
//!     .style(|s| s.padding(16.0).gap(8.0))
//! }
//!
//! fn main() {
//!     App::new("Counter").size(320.0, 200.0).run(counter).unwrap();
//! }
//! ```
//!
//! # The model in five rules
//!
//! 1. A component is a function returning `impl View`. It runs once.
//! 2. State lives in [`Signal`](reactive::Signal)s (or [`Store`]s). Reading one inside a
//!    closure (`move || count.get()`) makes that closure reactive.
//! 3. Views take either a value or a closure: `text("fixed")`, `text(move || …)`.
//! 4. Event handlers write signals: `.on_click(move || count.set(0))`.
//! 5. Everything created in a component (effects, timers, async tasks, windows) is cleaned
//!    up when the component goes away, e.g. when a [`show`] branch hides it.
//!
//! # Styling and themes
//!
//! ```no_run
//! # use nativegui::prelude::*;
//! # fn view() -> impl View {
//! button("Save").style(|s| {
//!     s.background(theme().accent)
//!         .color(theme().on_accent)
//!         .hovered(|s| s.background(theme().accent_hover))
//! })
//! # }
//! ```
//!
//! Styles reading signals or [`theme()`] update automatically. [`set_theme`] switches the
//! whole app (e.g. `set_theme(Theme::light())`).
//!
//! # Async
//!
//! ```no_run
//! # use nativegui::prelude::*;
//! # async fn fetch_user(id: u32) -> String { String::new() }
//! # fn view() -> impl View {
//! let id = signal(1);
//! let user = resource(move || id.get(), fetch_user);
//! text(move || user.get().unwrap_or_else(|| "Loading…".into()))
//! # }
//! ```
//!
//! # Running in the browser
//!
//! The same code runs on the web. With [trunk](https://trunkrs.dev), add an `index.html`
//! next to your `Cargo.toml`:
//!
//! ```html
//! <!doctype html>
//! <html>
//!   <head><link data-trunk rel="rust" data-wasm-opt="z" /></head>
//!   <body></body>
//! </html>
//! ```
//!
//! and run `trunk serve --open`. Only bundled fonts exist on the web: add them with
//! [`App::font`].
//!
//! # Testing
//!
//! With the `testing` feature, `nativegui::testing::Harness` runs a view without a window:
//!
//! ```ignore
//! let mut h = Harness::new(counter);
//! h.click_text("+");
//! assert!(h.find_text("Count: 1").is_some());
//! h.render().save("counter.png")?;
//! ```
//!
//! # Where to look next
//!
//! - [`prelude`]: everything apps usually import.
//! - [`ViewExt`]: modifiers available on every view (style, gestures, drag & drop).
//! - [`window`] and [`use_window`]: multiple windows and window state.
//! - [`custom`]: wrapping your own Masonry widgets.
//! - The `gallery` crate in the repository shows every feature.

#![warn(missing_docs)]

mod app;
pub(crate) mod bridge;
pub mod clipboard;
mod control;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
mod dialog;
mod drag_out;
mod files;
mod fonts;
pub mod i18n;
mod inherit;
mod shortcuts;
mod style;
#[cfg(feature = "testing")]
pub mod testing;
mod theme;
mod view;
#[cfg(all(
    not(target_arch = "wasm32"),
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
mod wayland_dnd;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
mod web_a11y;
mod widgets;
mod window;

pub use app::{App, Error};
pub use control::{Dynamic, For, Show, dynamic, for_each, show, suspense};
pub use dialog::FileDialog;
pub use drag_out::{DragData, DragOut};
pub use files::{DroppedFile, on_file_drop};
pub use i18n::{Plural, Tr, t};
pub use shortcuts::{Shortcut, ShortcutKey, on_key, on_shortcut};
pub use style::{Style, Variant, hex, rgb, rgba};
pub use theme::{Theme, set_theme, theme, theme_with, update_theme};
pub use view::{AnyView, Element, IntoText, TextSource, View, ViewExt, ViewSeq};
// Forms
pub use widgets::{FieldView, Form, Validation, field, validate};
// Bars and navigation
pub use widgets::{
    SegmentedView, SidebarView, ToolbarView, segmented, sidebar, status_bar, toolbar,
};
// Rich text and links
pub use widgets::{Span, link, markdown, open_url, rich_text, span};
// Dates and times
pub use widgets::{CalendarView, Date, DatePickerView, Time, calendar, date_picker, time_input};
// More widgets
pub use widgets::{
    AccordionView, BannerKind, BannerView, ChipView, Edge, RangeSliderView, WrapView, accordion,
    banner, breadcrumbs, chip, drawer, load_more, pagination, range_slider, stepper, tag_input,
    wrap,
};
// Color picker, avatars, skeletons, progress, badges, timelines
pub use widgets::{
    AvatarGroupView, AvatarView, BadgedView, CircularProgressView, ColorPickerView, SkeletonView,
    TimelineItem, avatar, avatar_group, badged, circular_progress, color_picker,
    segmented_progress, skeleton, skeleton_circle, skeleton_text, timeline,
};
// Carousel and image viewer
pub use widgets::{CarouselView, carousel, image_viewer, lightbox};
// Lists
pub use widgets::reorderable_list;
// Dialogs
pub use widgets::{AlertDialog, ConfirmDialog, DialogFuture, PromptDialog, alert, confirm, prompt};
// Dropdowns
pub use widgets::{
    ComboboxView, DropdownOption, DropdownView, combobox, dropdown, dropdown_dynamic,
};
// Text and buttons
pub use widgets::{
    ButtonView, CheckboxView, TextInputView, TextView, button, checkbox, text, text_input,
};
pub use widgets::{PasswordInputView, SearchFieldView, password_input, search_field};
// Layout
pub use widgets::{
    Align, GridView, Justify, ScrollView, SplitView, StackView, Track, center, column, container,
    empty, grid, place, row, scroll, spacer, split, switcher, uniform_grid, zstack,
};
// Inputs
pub use widgets::{
    NumberInputView, RadioGroupView, SelectView, SliderView, SwitchView, TextAreaView,
    number_input, radio_group, select, slider, switch, text_area,
};
// Display
pub use widgets::{
    CollapsibleView, Icon, ImageSource, ImageView, badge, canvas, collapsible, divider, icon,
    icon_dynamic, icon_sized, image, progress, selectable_text, spinner, vertical_divider,
    virtual_list,
};
// Tabs, toasts, tables and trees
pub use widgets::{
    DynamicTabsView, TableColumn, TableView, TabsView, Toast, ToastKind, TreeView, dynamic_tabs,
    table, table_column, tabs, toast, tree,
};
// Images
pub use widgets::{AsyncImageView, Fit, ImageError, image_async};
// SVG
pub use widgets::{SvgError, SvgSource, SvgView, svg, svg_dynamic, svg_icon};
// Overlays, menus, tooltips
pub use widgets::{
    ContextMenu, Menu, MenuBar, MenuItem, Tooltip, menu, menu_bar, menu_button, menu_item, modal,
    popover,
};
// Gestures and drag & drop
pub use widgets::{
    DragEvent, DragPhase, Draggable, DropTarget, Gestures, PinchEvent, TapEvent, is_dragging,
};

/// The Masonry widgets nativegui implements itself, e.g. to find them in tests
/// (`harness.find_all::<raw::CollapsibleWidget>()`) or to use them in custom integrations.
pub mod raw {
    pub use crate::widgets::virtual_scroll::{
        ScrollDirection, VirtualScroll, VirtualScrollAction, VirtualScrollFetchAction,
        VirtualScrollScrollAction,
    };
    pub use crate::widgets::{
        CollapsibleToggled, CollapsibleWidget, Dismissed, GestureAction, GestureWidget, IconWidget,
        InteractAction, InteractFlags, InteractState, InteractWidget, NavKey, SkeletonWidget,
        SpinnerWidget,
    };
    /// The virtual list behind [`virtual_list`](crate::virtual_list), [`table`](crate::table)
    /// and [`tree`](crate::tree): Masonry's `VirtualScroll` with fixes.
    pub use crate::widgets::{
        PasswordAction, PasswordWidget, RangeChanged, RangeSliderWidget, RichTextWidget, SvgWidget,
    };
}

/// Building blocks for integrating your own Masonry widgets as views.
///
/// ```ignore
/// struct Gauge { value: Signal<f64> }
/// impl View for Gauge {
///     fn build(self) -> Element {
///         let id = LazyId::new();
///         let value = self.value;
///         let initial = bind_widget::<MyGauge, _>(&id, move || value.get(), |w, v| MyGauge::set(w, v));
///         let widget = NewWidget::new(MyGauge::new(initial));
///         id.set(widget.id());
///         on_typed_action::<GaugeClicked>(widget.id(), move |_| value.set(0.0));
///         Element::new(widget)
///     }
/// }
/// ```
pub mod custom {
    pub use crate::bridge::{LazyId, bind, bind_widget, on_action, on_typed_action, queue_edit};
}
pub use window::{WindowHandle, WindowOptions, close_window, use_window, window};

pub use masonry;
pub use masonry::core::{KeyboardEvent, Modifiers, keyboard::NamedKey};
pub use masonry::layout::UnitPoint;
pub use masonry::peniko::Color;
pub use nativegui_macros::Store;
pub use nativegui_reactive as reactive;
pub use nativegui_reactive::{Store, StoreVec, store};

/// Everything an app usually needs: `use nativegui::prelude::*;`
pub mod prelude {
    // App, windows, theme, styles
    pub use crate::{
        App, Color, Style, Theme, UnitPoint, WindowHandle, WindowOptions, close_window, hex, rgb,
        rgba, set_theme, theme, theme_with, update_theme, use_window, window,
    };
    // Views and control flow
    pub use crate::{View, ViewExt, dynamic, for_each, show, suspense};
    // Widgets
    pub use crate::{
        Align, Icon, ImageSource, Justify, Track, badge, button, canvas, center, checkbox,
        collapsible, column, container, divider, empty, grid, icon, image, number_input, place,
        progress, radio_group, row, scroll, select, selectable_text, slider, spacer, spinner,
        split, switch, switcher, text, text_area, text_input, uniform_grid, vertical_divider,
        virtual_list, zstack,
    };
    // Images and SVG
    pub use crate::{Fit, image_async, svg, svg_icon};
    // Overlays and menus
    pub use crate::{Menu, menu, menu_bar, menu_button, menu_item, modal, popover};
    // Fields, dropdowns, dialogs, clipboard
    pub use crate::{
        DropdownOption, FileDialog, Form, clipboard, combobox, dropdown, dropdown_dynamic, field,
        password_input, search_field, validate,
    };
    // Lists and more
    pub use crate::{
        BannerKind, Edge, accordion, banner, breadcrumbs, chip, drawer, load_more, pagination,
        range_slider, reorderable_list, stepper, tag_input, wrap,
    };
    // Dates and times
    pub use crate::{Date, Time, calendar, date_picker, time_input};
    // Color picker, avatars, skeletons, progress, badges, timelines
    pub use crate::{
        TimelineItem, avatar, avatar_group, badged, circular_progress, color_picker,
        segmented_progress, skeleton, skeleton_circle, skeleton_text, timeline,
    };
    // Carousel and image viewer
    pub use crate::{carousel, image_viewer, lightbox};
    // Dialogs, links, rich text
    pub use crate::{alert, confirm, link, markdown, open_url, prompt, rich_text, span};
    // Bars and navigation
    pub use crate::{segmented, sidebar, status_bar, toolbar};
    // Tabs, toasts, tables and trees
    pub use crate::{Toast, dynamic_tabs, table, table_column, tabs, toast, tree};
    // Input, gestures, drag & drop, files
    pub use crate::{
        DragData, DragPhase, DroppedFile, Modifiers, NamedKey, Shortcut, is_dragging, on_file_drop,
        on_key, on_shortcut,
    };
    // Translations
    pub use crate::{i18n, t};
    // Stores
    pub use crate::{Store, StoreVec, store};
    #[cfg(not(target_arch = "wasm32"))]
    pub use nativegui_reactive::unblock;
    pub use nativegui_reactive::{
        Action, Easing, Effect, Memo, Owner, Resource, Signal, StoredValue, action, batch,
        debounced, effect, expect_context, interval, interval_while, memo, on_cleanup,
        provide_context, resource, signal, sleep, spawn_local, timeout, tween, untrack,
        use_context,
    };
    pub use std::time::Duration;
}
