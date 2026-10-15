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
pub mod bridge;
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
pub use style::{Style, Variant, rgb, rgba};
pub use theme::{Theme, set_theme, theme, theme_with, update_theme};
pub use view::{AnyView, Element, IntoText, TextSource, View, ViewExt, ViewSeq};
pub use widgets::*;
pub use window::{WindowHandle, WindowOptions, close_window, use_window, window};

pub use masonry;
pub use masonry::peniko::Color;
pub use nativegui_macros::Store;
pub use nativegui_reactive as reactive;
pub use nativegui_reactive::{Store, StoreVec, store};

pub mod prelude {
    pub use crate::widgets::*;
    pub use crate::{
        App, Color, Shortcut, Style, Theme, View, ViewExt, dynamic, for_each, on_key, on_shortcut,
        rgb, rgba, set_theme, show, suspense, theme, theme_with, update_theme,
    };
    pub use crate::{DragData, DroppedFile, on_file_drop};
    pub use crate::{Store, StoreVec, store};
    pub use crate::{WindowHandle, WindowOptions, close_window, use_window, window};
    pub use masonry::core::Modifiers;
    pub use masonry::core::keyboard::NamedKey;
    pub use masonry::layout::UnitPoint;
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
