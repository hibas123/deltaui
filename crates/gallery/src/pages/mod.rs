//! The gallery's pages. Each one is an ordinary component, in a file of its own.

use crate::{cap, compact};
use deltaui::prelude::*;
use deltaui::{ButtonView, IntoChild};

/// The title, an introduction and the page's content.
fn page(title: &'static str, intro: &'static str, content: impl IntoChild) -> impl View {
    ui! {
        column(align: Align::Start) {
            style { gap: 14.0, fill_width },
            text(title).font_size(26.0).bold(),
            text(intro, style: { color: theme().text_muted }).wrap(),
            content.into_child(),
        }
    }
}

fn primary_style(s: Style) -> Style {
    s.background(theme().accent)
        .border_color(theme().accent)
        .color(theme().on_accent)
        .when_hovered(|s| s.background(theme().accent_hover))
        .when_pressed(|s| s.background(theme().accent_active))
        .when_disabled(|s| {
            s.background(theme().control_disabled)
                .color(theme().text_disabled)
        })
}

mod accessibility;
mod async_page;
#[cfg(feature = "bench")]
mod bench;
mod canvas;
mod charts;
mod counter;
mod forms;
mod gestures;
mod icon_set;
mod icons;
mod inputs;
mod inventory;
mod layout;
mod lists;
mod menus;
mod more;
mod motion;
#[cfg(feature = "node-editor")]
mod nodes;
mod overlays;
mod reactivity;
mod table_tree;
mod todos;
mod video;
mod visuals;
mod windows;

pub use accessibility::accessibility;
pub use async_page::async_page;
#[cfg(feature = "bench")]
pub use bench::bench;
pub use canvas::canvas;
pub use charts::charts;
pub use counter::counter;
pub use forms::forms;
pub use gestures::gestures;
pub use icon_set::icon_set;
use icons::*;
pub use inputs::inputs;
pub use inventory::inventory;
pub use layout::layout;
pub use lists::lists;
pub use menus::menus;
pub use more::more_widgets;
pub use motion::motion;
#[cfg(feature = "node-editor")]
pub use nodes::nodes;
pub use video::video_page;
#[cfg(not(feature = "node-editor"))]
pub fn nodes() -> impl deltaui::prelude::View {
    deltaui::prelude::paragraph("Build the gallery with --features node-editor")
}
pub use overlays::overlays;
pub use reactivity::reactivity;
pub use table_tree::table_tree;
pub use todos::todos;
pub use visuals::visuals;
pub use windows::windows;
