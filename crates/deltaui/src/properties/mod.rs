//! Typed visual properties of a node: padding, background, border, shadow, and so on.

mod accent_bar;
mod background;
mod border_color;
mod border_width;
mod box_shadow;
mod content_color;
mod corner_marks;
mod corner_radius;
mod dimensions;
mod gap;
mod object_fit;
mod padding;

pub mod types;

pub use accent_bar::*;
pub use background::*;
pub use border_color::*;
pub use border_width::*;
pub use box_shadow::*;
pub use content_color::*;
pub use corner_marks::*;
pub use corner_radius::*;
pub use dimensions::*;
pub use gap::*;
pub use object_fit::*;
pub use padding::*;
