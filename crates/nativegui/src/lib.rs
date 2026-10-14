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
mod inherit;
mod style;
#[cfg(feature = "testing")]
pub mod testing;
mod theme;
mod view;
mod widgets;

pub use app::App;
pub use control::{Dynamic, For, Show, dynamic, for_each, show};
pub use style::{Style, Variant, rgb, rgba};
pub use theme::{Theme, set_theme, theme, theme_with, update_theme};
pub use view::{AnyView, Element, IntoText, TextSource, View, ViewExt, ViewSeq};
pub use widgets::{
    Align, ButtonView, CheckboxView, Justify, Stack, Text, TextInputView, button, checkbox, column,
    empty, row, spacer, text, text_input,
};

pub use masonry;
pub use masonry::peniko::Color;
pub use nativegui_macros::Store;
pub use nativegui_reactive as reactive;
pub use nativegui_reactive::{Store, StoreVec, store};

pub mod prelude {
    pub use crate::{
        Align, App, Color, Justify, Style, Theme, View, ViewExt, button, checkbox, column, dynamic,
        empty, for_each, rgb, rgba, row, set_theme, show, spacer, text, text_input, theme,
        theme_with, update_theme,
    };
    pub use crate::{Store, StoreVec, store};
    #[cfg(not(target_arch = "wasm32"))]
    pub use nativegui_reactive::unblock;
    pub use nativegui_reactive::{
        Action, Effect, Memo, Owner, Resource, Signal, StoredValue, action, batch, effect,
        expect_context, memo, on_cleanup, provide_context, resource, signal, spawn_local, untrack,
        use_context,
    };
}
