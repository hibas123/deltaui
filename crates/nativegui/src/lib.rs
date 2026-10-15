//! A GUI library with SolidJS-style fine-grained reactivity, built on Masonry.
//!
//! Components are plain functions that run **once**. Dynamic parts are closures that read
//! signals; when a signal changes, only the widgets depending on it are updated.
//!
//! ```ignore
//! use nativegui::prelude::*;
//!
//! fn counter() -> impl View {
//!     let count = signal(0);
//!     column((
//!         text(move || format!("Count: {}", count.get())),
//!         button("+1").on_click(move || count.update(|c| *c += 1)),
//!     ))
//!     .style(|s| s.padding(16.0).gap(8.0))
//! }
//!
//! fn main() {
//!     App::new("Counter").run(counter).unwrap();
//! }
//! ```

mod app;
pub(crate) mod bridge;
mod control;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
mod drag_out;
mod files;
mod fonts;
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
pub use drag_out::{DragData, DragOut};
pub use files::{DroppedFile, on_file_drop};
pub use shortcuts::{Shortcut, ShortcutKey, on_key, on_shortcut};
pub use style::{Style, Variant, hex, rgb, rgba};
pub use theme::{Theme, set_theme, theme, theme_with, update_theme};
pub use view::{AnyView, Element, IntoText, TextSource, View, ViewExt, ViewSeq};
pub use widgets::{
    // Layout
    Align,
    // Text and buttons
    ButtonView,
    CheckboxView,
    // Display
    CollapsibleView,
    // Gestures and drag & drop
    DragEvent,
    DragPhase,
    Draggable,
    DropTarget,
    Gestures,
    GridView,
    ImageSource,
    ImageView,
    Justify,
    // Inputs
    NumberInputView,
    PinchEvent,
    RadioGroupView,
    ScrollView,
    SelectView,
    SliderView,
    SplitView,
    StackView,
    SwitchView,
    TapEvent,
    TextAreaView,
    TextInputView,
    TextView,
    Track,
    badge,
    button,
    canvas,
    center,
    checkbox,
    collapsible,
    column,
    container,
    divider,
    empty,
    grid,
    image,
    is_dragging,
    // Overlays
    modal,
    number_input,
    place,
    popover,
    progress,
    radio_group,
    row,
    scroll,
    select,
    selectable_text,
    slider,
    spacer,
    spinner,
    split,
    switch,
    switcher,
    text,
    text_area,
    text_input,
    uniform_grid,
    vertical_divider,
    virtual_list,
    zstack,
};

/// The Masonry widgets nativegui implements itself, e.g. to find them in tests
/// (`harness.find_all::<raw::CollapsibleWidget>()`) or to use them in custom integrations.
pub mod raw {
    pub use crate::widgets::{
        CollapsibleToggled, CollapsibleWidget, Dismissed, GestureAction, GestureWidget,
        SpinnerWidget,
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
    pub use crate::{
        // Widgets
        Align,
        // App, windows, theme, styles
        App,
        Color,
        // Input, gestures, drag & drop, files
        DragData,
        DragPhase,
        DroppedFile,
        ImageSource,
        Justify,
        Modifiers,
        NamedKey,
        Shortcut,
        // Stores
        Store,
        StoreVec,
        Style,
        Theme,
        Track,
        UnitPoint,
        // Views and control flow
        View,
        ViewExt,
        WindowHandle,
        WindowOptions,
        badge,
        button,
        canvas,
        center,
        checkbox,
        close_window,
        collapsible,
        column,
        container,
        divider,
        dynamic,
        empty,
        for_each,
        grid,
        hex,
        image,
        is_dragging,
        modal,
        number_input,
        on_file_drop,
        on_key,
        on_shortcut,
        place,
        popover,
        progress,
        radio_group,
        rgb,
        rgba,
        row,
        scroll,
        select,
        selectable_text,
        set_theme,
        show,
        slider,
        spacer,
        spinner,
        split,
        store,
        suspense,
        switch,
        switcher,
        text,
        text_area,
        text_input,
        theme,
        theme_with,
        uniform_grid,
        update_theme,
        use_window,
        vertical_divider,
        virtual_list,
        window,
        zstack,
    };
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
