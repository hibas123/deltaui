// PATCH (deltaui)
//! A cache of rasterized glyphs.
//!
//! `vello_hybrid` draws a glyph by flattening its outline and generating strips for it on the CPU,
//! for every glyph of every frame (half of the CPU time of a scrolling text list on a phone).
//! Text hardly changes between frames, so each glyph is rasterized once, with `vello_cpu` and the
//! same hinting, into a small coverage image, and drawn afterwards as an image rectangle tinted
//! with the text color (`TintMode::AlphaMask`, made for this). The images live in the renderer's
//! image atlas, next to other images.
//!
//! The cache key is the font, the glyph, the size in device pixels and the horizontal subpixel
//! position in quarters; glyphs sit on whole device pixels vertically.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::Arc;

use peniko::{
    Blob, FontData, ImageAlphaType, ImageBrush, ImageData, ImageFormat, ImageQuality, ImageSampler,
};
use vello_common::glyph::Glyph;

/// Glyphs larger than this (device pixels) are drawn as outlines.
pub(crate) const MAX_PIXEL_SIZE: f32 = 160.0;

/// The cache is cleared when it holds more glyphs than this.
const MAX_ENTRIES: usize = 8000;

/// Horizontal subpixel positions per pixel.
pub(crate) const SUBPIXELS: u32 = 4;

/// A small, fast hasher for the keys of the caches (the standard SipHash is built to resist
/// attackers and cost a few percent of a frame here: one lookup per glyph).
#[derive(Default)]
pub(crate) struct FastHasher(u64);

impl Hasher for FastHasher {
    fn finish(&self) -> u64 {
        // The multiplication leaves the low bits (which pick the slot in the hash table) depending
        // only on the low bits of the input: rotate the well mixed high bits down (as rustc-hash 2
        // does).
        self.0.rotate_left(26)
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(word));
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.write_u64(u64::from(value));
    }

    fn write_u32(&mut self, value: u32) {
        self.write_u64(u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        // FxHash.
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
}

pub(crate) type FastBuildHasher = BuildHasherDefault<FastHasher>;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct GlyphKey {
    pub(crate) font: u64,
    pub(crate) index: u32,
    pub(crate) glyph: u32,
    /// The size in device pixels, in sixteenths.
    pub(crate) size: u32,
    pub(crate) subpixel: u8,
    pub(crate) hint: bool,
    pub(crate) coords: u64,
}

impl GlyphKey {
    pub(crate) fn new(
        font: &FontData,
        glyph: u32,
        pixel_size: f32,
        subpixel: u8,
        hint: bool,
        coords: &[vello_common::glyph::NormalizedCoord],
    ) -> Self {
        let mut hasher = FastHasher::default();
        coords.hash(&mut hasher);
        Self {
            font: font.data.id(),
            index: font.index,
            glyph,
            size: (pixel_size * 16.0).round() as u32,
            subpixel,
            hint,
            coords: hasher.finish(),
        }
    }
}

/// A rasterized glyph.
#[derive(Clone, Debug)]
pub(crate) struct CachedGlyph {
    /// `None` for glyphs without ink (spaces).
    pub(crate) image: Option<ImageBrush>,
    /// Where the image's top left corner lies relative to the glyph's origin (whole pixels,
    /// y down, the baseline at 0).
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

#[derive(Debug, Default)]
pub(crate) struct GlyphCache {
    entries: HashMap<GlyphKey, CachedGlyph, FastBuildHasher>,
    /// Off: every glyph is drawn as an outline (to compare, or if something looks wrong).
    pub(crate) disabled: bool,
}

impl GlyphCache {
    pub(crate) fn new() -> Self {
        Self {
            entries: HashMap::default(),
            disabled: std::env::var("DELTAUI_GLYPH_CACHE").is_ok_and(|v| v == "0" || v == "off"),
        }
    }

    /// The glyph for `key`, rasterized now if it isn't cached.
    pub(crate) fn get(
        &mut self,
        key: &GlyphKey,
        font: &FontData,
        pixel_size: f32,
        coords: &[vello_common::glyph::NormalizedCoord],
    ) -> CachedGlyph {
        if let Some(glyph) = self.entries.get(key) {
            return glyph.clone();
        }
        if self.entries.len() >= MAX_ENTRIES {
            self.entries.clear();
        }
        let glyph = rasterize(font, key, pixel_size, coords);
        self.entries.insert(key.clone(), glyph.clone());
        glyph
    }
}

fn rasterize(
    font: &FontData,
    key: &GlyphKey,
    pixel_size: f32,
    coords: &[vello_common::glyph::NormalizedCoord],
) -> CachedGlyph {
    let empty = CachedGlyph {
        image: None,
        left: 0,
        top: 0,
        width: 0,
        height: 0,
    };
    // Room around the origin: glyphs overhang to the left (italics, accents) and reach above
    // the baseline by up to about the font size and below it by a bit less.
    let left_room = (pixel_size * 0.6).ceil() as i32 + 2;
    let top_room = (pixel_size * 1.3).ceil() as i32 + 2;
    let width = left_room + (pixel_size * 1.9).ceil() as i32 + 4;
    let height = top_room + (pixel_size * 0.7).ceil() as i32 + 2;
    let (Ok(w), Ok(h)) = (u16::try_from(width), u16::try_from(height)) else {
        return empty;
    };

    let mut context = vello_cpu::RenderContext::new(w, h);
    context.set_paint(peniko::color::palette::css::WHITE);
    let offset = f32::from(key.subpixel) / SUBPIXELS as f32;
    context
        .glyph_run(font)
        .font_size(pixel_size)
        .hint(key.hint)
        .normalized_coords(coords)
        .fill_glyphs(
            [Glyph {
                id: key.glyph,
                x: left_room as f32 + offset,
                y: top_room as f32,
            }]
            .into_iter(),
        );
    context.flush();
    let mut pixmap = vello_cpu::Pixmap::new(w, h);
    context.render_to_pixmap(&mut pixmap);

    // The box around what was drawn.
    let data = pixmap.data_as_u8_slice();
    let stride = usize::from(w) * 4;
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for (y, row) in data.chunks_exact(stride).enumerate() {
        for (x, pixel) in row.chunks_exact(4).enumerate() {
            if pixel[3] != 0 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x == usize::MAX {
        return empty;
    }
    let (cw, ch) = (max_x - min_x + 1, max_y - min_y + 1);
    let mut cropped = Vec::with_capacity(cw * ch * 4);
    for y in min_y..=max_y {
        let start = y * stride + min_x * 4;
        cropped.extend_from_slice(&data[start..start + cw * 4]);
    }
    let image = ImageData {
        data: Blob::new(Arc::new(cropped)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::AlphaPremultiplied,
        width: cw as u32,
        height: ch as u32,
    };
    CachedGlyph {
        image: Some(ImageBrush {
            image,
            sampler: ImageSampler {
                // Drawn on whole pixels: no filtering.
                quality: ImageQuality::Low,
                ..ImageSampler::default()
            },
        }),
        left: min_x as i32 - left_room,
        top: min_y as i32 - top_room,
        width: cw as u32,
        height: ch as u32,
    }
}
