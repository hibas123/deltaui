//! A vertical slice of a Masonry-free core.
//!
//! * `Tree` owns a Taffy tree plus per-node data (visuals, a cached scene, event handlers).
//! * Signals reach nodes through setters that mark only what changed (`set_text`, `set_bg`, ...).
//! * Painting appends each node's cached scene, translated, to the frame; unchanged nodes cost a
//!   scene append, nodes outside the clips cost nothing.
//! * Text is Parley, drawn with `masonry::core::render_text`.

mod build;
pub mod bench;
pub mod demo;
mod vlist;
pub use vlist::{sync_virtual, virtual_list};
mod text;
mod tree;

pub use build::*;
pub use tree::{Stats, Tree, Visual, install, with_tree};
pub use taffy::{self, NodeId};
