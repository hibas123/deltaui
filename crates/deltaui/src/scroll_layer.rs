//! SPIKE: a scroll area's content as one retained GPU texture.
//!
//! While nothing below a scroll area changes, its content is rendered once, whole, into a
//! texture, and every following frame draws that texture as a single image at the scroll offset
//! instead of walking and replaying the content. Off by default (`DELTAUI_SCROLL_LAYER=1`); it
//! exists to measure what such a layer saves before the design is settled. What it leaves out
//! on purpose: tiles (the content has to fit one texture), band rendering for content that comes
//! into view, damage regions (any change below the area drops the whole layer), other scroll
//! areas than the first, Android and the web.

use std::sync::{Arc, OnceLock};

use imaging::record::Scene;
use peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat};
use taffy::NodeId;

use crate::tree::Tree;

/// Content taller or wider than this is not layered (a texture has a size limit; tiles would
/// lift it).
const MAX_SIDE: u32 = 8192;
/// Frames the content has to stay unchanged before it is worth a layer.
const STABLE_FRAMES: u32 = 2;

fn trace(msg: impl std::fmt::Display) {
    use std::io::Write;
    if let Ok(path) = std::env::var("DELTAUI_SCROLL_LAYER_LOG")
        && let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(f, "{msg}");
    }
}

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("DELTAUI_SCROLL_LAYER").is_ok_and(|v| v == "1"))
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    area: NodeId,
    viewport: (u32, u32),
    scale_bits: u64,
}

/// What the host renders into a texture before the frame.
pub(crate) struct Build {
    pub(crate) scene: Scene,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// The identity of the image the frame draws for it.
    pub(crate) data_id: u64,
    built: Built,
}

struct Built {
    key: Key,
    generation: u64,
    brush: ImageBrush,
    /// The rows of the content (device pixels) the texture holds.
    top: u32,
    height: u32,
}

#[derive(Default)]
pub(crate) struct ScrollLayer {
    /// The one scroll area that gets a layer.
    area: Option<NodeId>,
    /// Bumped by every change below the area.
    pub(crate) generation: u64,
    seen: u64,
    stable: u32,
    built: Option<Built>,
    pending: Option<Build>,
    /// The tree is being painted for the layer: its own writes are no change.
    painting: bool,
    /// A virtual list is building and dropping rows.
    pub(crate) virtualizing: bool,
    pub(crate) layer_frames: u64,
}

impl ScrollLayer {
    pub(crate) fn changed(&mut self) {
        self.generation += 1;
    }

    pub(crate) fn watching(&self) -> Option<NodeId> {
        if self.painting || self.virtualizing {
            None
        } else {
            self.area
        }
    }

    pub(crate) fn take_build(&mut self) -> Option<Build> {
        self.pending.take()
    }

    /// The host rendered the layer: later frames can draw it.
    pub(crate) fn built(&mut self, build: Build) {
        self.built = Some(build.built);
    }
}

fn placeholder(width: u32, height: u32) -> ImageBrush {
    ImageBrush::new(ImageData {
        data: Blob::new(Arc::new([0_u8; 4])),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::AlphaPremultiplied,
        width,
        height,
    })
}

impl Tree {
    /// A change was written to `id`: a layer under one of its ancestors is out of date.
    pub(crate) fn scroll_layer_note(&mut self, id: NodeId) {
        let Some(area) = self.scroll_layer.watching() else {
            return;
        };
        let mut at = self.nodes.get(crate::tree::ix(id)).and_then(|n| n.as_ref());
        while let Some(node) = at {
            if node.id == area {
                if id != area {
                    self.scroll_layer.changed();
                }
                return;
            }
            at = node
                .parent
                .and_then(|p| self.nodes.get(crate::tree::ix(p)))
                .and_then(|n| n.as_ref());
        }
    }

    /// Draws the layer of scroll area `id` instead of its children, if there is a current one.
    /// `abs` is the area's box, `drawn` the scroll offset as drawn, `scroll_height` the height of
    /// the content, all logical. Returns true when the children are drawn.
    #[allow(clippy::too_many_arguments)] // A spike: the paint state it needs, as it is.
    pub(crate) fn paint_scroll_layer(
        &mut self,
        id: NodeId,
        abs: kurbo::Rect,
        scroll_height: f64,
        drawn: (f64, f64),
        at: (f32, f32),
        scale: f64,
        out: &mut Scene,
    ) -> bool {
        use crate::pixel_grid::whole;
        let layer = &mut self.scroll_layer;
        if layer.area.is_some_and(|area| area != id) {
            return false;
        }
        let dims = (|| {
            Some((
                whole(abs.x0 * scale)?,
                whole(abs.y0 * scale)?,
                whole(abs.width() * scale)? as u32,
                whole(abs.height() * scale)? as u32,
                whole(scroll_height.max(abs.height()) * scale)? as u32,
            ))
        })();
        let Some((_, _, vw, vh, ch)) = dims else {
            trace(format!(
                "off-grid abs={abs:?} scale={scale} h={scroll_height}"
            ));
            return false;
        };
        let shown = drawn.1 * scale;
        if vw > MAX_SIDE || drawn.0 != 0.0 || shown < 0.0 || whole(shown).is_none() {
            return false;
        }
        let shown = shown as u32;
        layer.area = Some(id);
        let key = Key {
            area: id,
            viewport: (vw, vh),
            scale_bits: scale.to_bits(),
        };
        if layer.seen == layer.generation {
            layer.stable += 1;
        } else {
            layer.seen = layer.generation;
            layer.stable = 0;
        }
        if let Some(built) = &layer.built
            && built.key == key
            && built.generation == layer.generation
            && shown >= built.top
            && shown + vh <= built.top + built.height
        {
            layer.layer_frames += 1;
            imaging::Painter::new(out).draw_image(
                &built.brush,
                kurbo::Affine::translate((
                    abs.x0 * scale,
                    abs.y0 * scale + f64::from(built.top) - shown_f(drawn.1, scale),
                )),
            );
            return true;
        }
        layer.built = None;
        if layer.stable >= STABLE_FRAMES && layer.pending.is_none() {
            // The band: a viewport of margin on both sides of what is shown.
            let height = (3 * vh).min(ch);
            let top = shown.saturating_sub(vh).min(ch.saturating_sub(height));
            layer.painting = true;
            let brush = placeholder(vw, height);
            let (origin, band) = (
                kurbo::Vec2::new(abs.x0, abs.y0),
                kurbo::Rect::new(
                    abs.x0,
                    abs.y0 + f64::from(top) / scale,
                    abs.x1,
                    abs.y0 + f64::from(top + height) / scale,
                ),
            );
            let mut scene = Scene::new();
            let xf = kurbo::Affine::translate((
                -abs.x0 * scale,
                -(abs.y0 + f64::from(top) / scale) * scale,
            )) * kurbo::Affine::scale(scale);
            self.paint_children_for_layer(id, origin, at, band, xf, &mut scene);
            let layer = &mut self.scroll_layer;
            layer.painting = false;
            trace(format!(
                "build {vw}x{height} top={top} gen={}",
                layer.generation
            ));
            layer.pending = Some(Build {
                scene,
                width: vw,
                height,
                data_id: brush.image.data.id(),
                built: Built {
                    key,
                    generation: layer.generation,
                    brush,
                    top,
                    height,
                },
            });
        }
        false
    }
}

/// The scroll offset in device pixels, as drawn.
fn shown_f(logical: f64, scale: f64) -> f64 {
    logical * scale
}
