//! SVG icons and images.
//!
//! SVGs are parsed once (with `usvg`) and drawn as vector paths, so they stay sharp at any
//! size and scale factor, on desktop and on the web. `currentColor` takes the current text
//! color, so icons follow the theme and states like hover or disabled. SVGs with filters, masks,
//! patterns, embedded images or blend modes are drawn into an image on the CPU, at the window's
//! real resolution, with the same Vello renderer. Filters are drawn when they are a chain of
//! `feGaussianBlur`, `feDropShadow`, `feOffset` and `feFlood`; others are left out.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # const LOGO: &str = "<svg/>";
//! # fn main() { let _ = {
//! const SAVE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"/>"#;
//! let save = button(row((svg_icon(SAVE), text("Save"))));
//! let logo = svg(LOGO).alt("Company logo").style(|s| s.width(160.0));
//! # }; }
//! ```

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use accesskit::Role;
use imaging::record::{self, Scene};
use imaging::{ClipRef, Composite, Filter, GroupRef, MaskMode, Painter};
use kurbo::{Affine, BezPath, Cap, Join, Rect, Size, Stroke};
use peniko::{
    BlendMode, Blob, Brush, Color, Compose, Extend, Fill, Gradient, ImageAlphaType, ImageBrush,
    ImageData, ImageFormat, ImageQuality, Mix,
};

use crate::tree::*;
use crate::view::{Element, bind};
use taffy::NodeId;

/// `currentColor` is replaced by this color before parsing, then recognized when drawing.
const CURRENT: (u8, u8, u8) = (1, 2, 3);
const CURRENT_HEX: &str = "#010203";

/// Why an SVG couldn't be used.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgError(String);

impl std::fmt::Display for SvgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid SVG: {}", self.0)
    }
}

impl std::error::Error for SvgError {}

/// Pixel size and `currentColor` of a rasterized SVG.
type RasterKey = (u32, u32, [u8; 4]);

struct SvgData {
    tree: usvg::Tree,
    /// Everything can be drawn as paths.
    vector: bool,
    /// Pixel fallback: (width, height, color) → image.
    raster: RefCell<Option<(RasterKey, ImageBrush)>>,
}

/// A parsed SVG, cheap to clone and compare. Create it with [`SvgSource::parse`] or from a
/// `&'static str` (e.g. `include_str!`), which is parsed once and cached.
#[derive(Clone)]
pub struct SvgSource(Option<Rc<SvgData>>);

impl PartialEq for SvgSource {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl std::fmt::Debug for SvgSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(data) => write!(f, "SvgSource({:?})", data.tree.size()),
            None => f.write_str("SvgSource(invalid)"),
        }
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<(usize, usize), SvgSource>> = RefCell::new(HashMap::new());
    /// Fonts for text in SVGs, with the number of registered fonts it includes.
    static FONTS: RefCell<[Option<(usize, Arc<usvg::fontdb::Database>)>; 2]> = const { RefCell::new([None, None]) };
}

/// Parsing options and the fonts for text in the SVG (`None` without text): system fonts on
/// desktop, plus the fonts registered with `App::font`, built once.
fn options(svg: &str) -> (usvg::Options, Option<Arc<usvg::fontdb::Database>>) {
    let options = usvg::Options::default();
    if !svg.contains("<text") {
        return (options, None);
    }
    // The system fonts (a scan of /system/fonts on Android) are only loaded when the SVG
    // names a family the registered fonts don't have.
    let own = font_database(false);
    let covered = svg_families(svg).iter().all(|name| {
        own.faces()
            .any(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
    });
    let fonts = if covered && !svg_families(svg).is_empty() {
        own
    } else {
        font_database(true)
    };
    (options, Some(fonts))
}

/// The family names written in `font-family` attributes and style declarations of `svg`
/// (generic names such as `sans-serif` are left out).
fn svg_families(svg: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = svg;
    while let Some(i) = rest.find("font-family") {
        rest = &rest[i + "font-family".len()..];
        let value = rest.trim_start_matches([' ', '=', ':']);
        let Some(quote) = value.chars().next() else {
            break;
        };
        let (value, end): (&str, &[char]) = if quote == '"' || quote == '\'' {
            (&value[1..], &['"', '\''][..])
        } else {
            (value, &[';', '"', '\'', '}'][..])
        };
        let value = &value[..value.find(end).unwrap_or(value.len())];
        for name in value.split(',') {
            let name = name.trim().trim_matches(['"', '\'', '&', ';']).trim();
            let generic = matches!(
                name,
                "serif" | "sans-serif" | "monospace" | "cursive" | "fantasy" | ""
            );
            if !generic {
                names.push(name.to_string());
            }
        }
    }
    names
}

fn font_database(system: bool) -> Arc<usvg::fontdb::Database> {
    let registered = crate::text::registered_fonts();
    FONTS.with(|fonts| {
        let mut fonts = fonts.borrow_mut();
        if let Some((count, db)) = fonts[system as usize].as_ref()
            && *count == registered.len()
        {
            return db.clone();
        }
        let mut db = usvg::fontdb::Database::new();
        #[cfg(not(target_arch = "wasm32"))]
        if system {
            db.load_system_fonts();
            // The library knows no folder of Android's.
            #[cfg(target_os = "android")]
            db.load_fonts_dir("/system/fonts");
        }
        for data in &registered {
            db.load_font_data(data.bytes().to_vec());
        }
        // Generic families: a common sans font if there's no Arial (fontdb's default).
        let has = |name: &str| {
            db.faces()
                .any(|f| f.families.iter().any(|(n, _)| n == name))
        };
        if !has("Arial") {
            let preferred = [
                "Noto Sans",
                "DejaVu Sans",
                "Liberation Sans",
                "Cantarell",
                "Segoe UI",
                "Roboto",
            ];
            let fallback = preferred
                .iter()
                .find(|name| has(name))
                .map(|name| name.to_string())
                .or_else(|| {
                    db.faces()
                        .next()
                        .and_then(|f| f.families.first())
                        .map(|(n, _)| n.clone())
                });
            if let Some(family) = fallback {
                db.set_sans_serif_family(family.clone());
                db.set_serif_family(family);
            }
        }
        let db = Arc::new(db);
        fonts[system as usize] = Some((registered.len(), db.clone()));
        db
    })
}

impl SvgSource {
    /// Parses an SVG document.
    pub fn parse(svg: &str) -> Result<Self, SvgError> {
        let text = svg
            .replace("currentColor", CURRENT_HEX)
            .replace("currentcolor", CURRENT_HEX);
        let (options, fonts) = options(&text);
        let resolver = fonts.map(|db| usvg::FontdbResolver::new(move || db));
        let mut resolvers = usvg::Resolvers::default();
        if let Some(resolver) = &resolver {
            resolvers.font = resolver;
        }
        let tree = usvg::Tree::from_str(&text, &options, &resolvers)
            .map_err(|e| SvgError(e.to_string()))?;
        let vector = vector_ok(tree.root());
        Ok(Self(Some(Rc::new(SvgData {
            tree,
            vector,
            raster: RefCell::new(None),
        }))))
    }

    /// The size the SVG declares (`width`/`height`, or its view box), in logical pixels.
    pub fn size(&self) -> Size {
        self.0.as_ref().map_or(Size::ZERO, |d| {
            let size = d.tree.size();
            Size::new(size.width() as f64, size.height() as f64)
        })
    }

    /// Whether the SVG is drawn as vector paths (`false`: rendered to pixels).
    pub fn is_vector(&self) -> bool {
        self.0.as_ref().is_some_and(|d| d.vector)
    }
}

/// Parsed once per string; invalid SVGs are logged and draw nothing.
impl From<&'static str> for SvgSource {
    fn from(svg: &'static str) -> Self {
        let key = (svg.as_ptr() as usize, svg.len());
        if let Some(source) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
            return source;
        }
        let source = SvgSource::parse(svg).unwrap_or_else(|e| {
            tracing::error!("{e}");
            SvgSource(None)
        });
        CACHE.with(|c| c.borrow_mut().insert(key, source.clone()));
        source
    }
}

/// Invalid SVGs are logged and draw nothing.
impl From<String> for SvgSource {
    fn from(svg: String) -> Self {
        SvgSource::parse(&svg).unwrap_or_else(|e| {
            tracing::error!("{e}");
            SvgSource(None)
        })
    }
}

// --- MARK: Rendering

/// How SVG colors are used.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ColorMode {
    /// `currentColor` and black (the SVG default fill) take the text color.
    Icon,
    /// Only `currentColor` takes the text color.
    Original,
}

/// Draws `source` fitted (aspect ratio kept, centered) into `rect`.
pub(crate) fn paint_svg(
    painter: &mut Painter<'_>,
    source: &SvgSource,
    rect: Rect,
    current: Color,
    mode: ColorMode,
    scale_factor: f64,
) {
    let Some(data) = &source.0 else { return };
    let size = source.size();
    if size.width <= 0.0 || size.height <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let scale = (rect.width() / size.width).min(rect.height() / size.height);
    let fitted = Size::new(size.width * scale, size.height * scale);
    let origin = rect.center() - fitted.to_vec2() / 2.0;
    let colors = Colors { current, mode };
    if data.vector {
        let base = Affine::translate(origin.to_vec2()) * Affine::scale(scale);
        draw_group(painter, data.tree.root(), base, &colors);
    } else {
        paint_raster(
            painter,
            data,
            Rect::from_origin_size(origin, fitted),
            &colors,
            scale_factor,
        );
    }
}

struct Colors {
    current: Color,
    mode: ColorMode,
}

impl Colors {
    fn color(&self, c: usvg::Color, opacity: f32) -> Color {
        let rgb = (c.red, c.green, c.blue);
        let use_current = rgb == CURRENT || (self.mode == ColorMode::Icon && rgb == (0, 0, 0));
        let color = if use_current {
            self.current
        } else {
            Color::from_rgb8(c.red, c.green, c.blue)
        };
        color.multiply_alpha(opacity)
    }

    /// A filter's flood or shadow color (float components).
    fn filter_color(&self, c: usvg::filtra_types::Color, opacity: f32) -> Color {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let rgb = (byte(c.r), byte(c.g), byte(c.b));
        let use_current = rgb == CURRENT || (self.mode == ColorMode::Icon && rgb == (0, 0, 0));
        let color = if use_current {
            self.current
        } else {
            Color::from_rgb8(rgb.0, rgb.1, rgb.2)
        };
        color.multiply_alpha(c.a.clamp(0.0, 1.0) * opacity)
    }

    /// The brush of `paint` and its transform in the shape's space; `transform` is the shape's
    /// (a pattern's tile is rendered at its resolution).
    fn brush(
        &self,
        paint: &usvg::Paint,
        opacity: f32,
        transform: Affine,
    ) -> (Brush, Option<Affine>) {
        let stops = |stops: &[usvg::Stop]| -> Vec<(f32, Color)> {
            stops
                .iter()
                .map(|s| {
                    (
                        s.offset().get(),
                        self.color(s.color(), s.opacity().get() * opacity),
                    )
                })
                .collect()
        };
        let extend = |spread: usvg::SpreadMethod| match spread {
            usvg::SpreadMethod::Pad => Extend::Pad,
            usvg::SpreadMethod::Reflect => Extend::Reflect,
            usvg::SpreadMethod::Repeat => Extend::Repeat,
        };
        match paint {
            usvg::Paint::Color(c) => (Brush::Solid(self.color(*c, opacity)), None),
            usvg::Paint::LinearGradient(g) => {
                let gradient = Gradient::new_linear(
                    (g.x1() as f64, g.y1() as f64),
                    (g.x2() as f64, g.y2() as f64),
                )
                .with_extend(extend(g.spread_method()))
                .with_stops(stops(g.stops()).as_slice());
                (Brush::Gradient(gradient), Some(affine(g.transform())))
            }
            usvg::Paint::RadialGradient(g) => {
                let gradient = Gradient::new_two_point_radial(
                    (g.fx() as f64, g.fy() as f64),
                    g.fr().get(),
                    (g.cx() as f64, g.cy() as f64),
                    g.r().get(),
                )
                .with_extend(extend(g.spread_method()))
                .with_stops(stops(g.stops()).as_slice());
                (Brush::Gradient(gradient), Some(affine(g.transform())))
            }
            usvg::Paint::Pattern(pattern) => match self.pattern(pattern, opacity, transform) {
                Some((image, at)) => (Brush::Image(image), Some(at)),
                None => (Brush::Solid(Color::TRANSPARENT), None),
            },
        }
    }

    /// A pattern as a repeating image: its tile rendered at the scale it is drawn at (as resvg
    /// does), and the tile's transform in the shape's space.
    fn pattern(
        &self,
        pattern: &usvg::Pattern,
        opacity: f32,
        transform: Affine,
    ) -> Option<(ImageBrush, Affine)> {
        let [a, b, c, d, _, _] = (transform * affine(pattern.transform())).as_coeffs();
        let (sx, sy) = (a.hypot(b), c.hypot(d));
        let rect = pattern.rect();
        let width = (f64::from(rect.width()) * sx).round() as u32;
        let height = (f64::from(rect.height()) * sy).round() as u32;
        if width == 0 || height == 0 || width.max(height) > crate::widgets::MAX_IMAGE_SIDE {
            return None;
        }
        // The tile is drawn at the scale that fills its whole pixels (as resvg does).
        let (sx, sy) = (
            f64::from(width) / f64::from(rect.width()),
            f64::from(height) / f64::from(rect.height()),
        );
        let mut scene = Scene::new();
        draw_group(
            &mut Painter::new(&mut scene).as_dyn(),
            pattern.root(),
            Affine::scale_non_uniform(sx, sy),
            self,
        );
        let mut image = rasterize(&scene, width, height)?;
        image.sampler.x_extend = Extend::Repeat;
        image.sampler.y_extend = Extend::Repeat;
        image.sampler.alpha = opacity;
        let at = affine(pattern.transform())
            * Affine::translate((f64::from(rect.x()), f64::from(rect.y())))
            * Affine::scale_non_uniform(1.0 / sx, 1.0 / sy);
        Some((image, at))
    }
}

/// Draws `scene` on the CPU into an image of `width` × `height` pixels.
fn rasterize(scene: &Scene, width: u32, height: u32) -> Option<ImageBrush> {
    let mut pixels = Vec::new();
    if let Err(error) =
        crate::render::CpuRenderer::new().render_into(scene, width, height, &mut pixels)
    {
        tracing::warn!("SVG: {error}");
        return None;
    }
    Some(ImageBrush::new(ImageData {
        data: Blob::new(Arc::new(pixels)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    }))
}

fn affine(t: usvg::Transform) -> Affine {
    Affine::new([
        t.sx as f64,
        t.ky as f64,
        t.kx as f64,
        t.sy as f64,
        t.tx as f64,
        t.ty as f64,
    ])
}

fn bez_path(path: &usvg::tiny_skia_path::Path) -> BezPath {
    use usvg::tiny_skia_path::{PathSegment, Point};
    let mut out = BezPath::new();
    let pt = |p: Point| (p.x as f64, p.y as f64);
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => out.move_to(pt(p)),
            PathSegment::LineTo(p) => out.line_to(pt(p)),
            PathSegment::QuadTo(a, b) => out.quad_to(pt(a), pt(b)),
            PathSegment::CubicTo(a, b, c) => out.curve_to(pt(a), pt(b), pt(c)),
            PathSegment::Close => out.close_path(),
        }
    }
    out
}

/// Whether everything below `group` can be drawn as paths straight into the window's scene.
/// Otherwise the SVG is drawn on the CPU into an image: masks and filters are not drawn by
/// every renderer.
fn vector_ok(group: &usvg::Group) -> bool {
    group.filters().is_empty()
        && group.mask().is_none()
        && group.blend_mode() == usvg::BlendMode::Normal
        && group.clip_path().is_none_or(clip_ok)
        && group.children().iter().all(|node| match node {
            usvg::Node::Group(g) => vector_ok(g),
            usvg::Node::Path(p) => {
                let pattern = |paint: &usvg::Paint| matches!(paint, usvg::Paint::Pattern(_));
                !p.fill().is_some_and(|f| pattern(f.paint()))
                    && !p.stroke().is_some_and(|s| pattern(s.paint()))
            }
            usvg::Node::Image(_) => false,
            usvg::Node::Text(t) => vector_ok(t.flattened()),
        })
}

/// Clip paths made of plain paths (no nested clips, masks or text).
fn clip_ok(clip: &usvg::ClipPath) -> bool {
    fn plain(group: &usvg::Group) -> bool {
        group.clip_path().is_none()
            && group.mask().is_none()
            && group.filters().is_empty()
            && group.children().iter().all(|node| match node {
                usvg::Node::Group(g) => plain(g),
                usvg::Node::Path(_) => true,
                _ => false,
            })
    }
    clip.clip_path().is_none() && plain(clip.root())
}

/// The union of a clip path's shapes (text included), in window coordinates. `transform` is
/// the user space of the element the clip applies to.
fn clip_shape(clip: &usvg::ClipPath, transform: Affine) -> BezPath {
    fn collect(group: &usvg::Group, transform: Affine, out: &mut BezPath) {
        let transform = transform * affine(group.transform());
        for node in group.children() {
            match node {
                usvg::Node::Group(g) => collect(g, transform, out),
                usvg::Node::Text(t) => collect(t.flattened(), transform, out),
                usvg::Node::Path(p) if p.is_visible() => {
                    let mut shape = bez_path(p.data());
                    shape.apply_affine(transform);
                    out.extend(shape);
                }
                _ => {}
            }
        }
    }
    let mut out = BezPath::new();
    collect(clip.root(), transform * affine(clip.transform()), &mut out);
    out
}

/// The filters of a group as a chain the renderers draw (`feGaussianBlur`, `feDropShadow`,
/// `feOffset` and `feFlood`, each taking the previous result), and the offset of the content;
/// `None` for anything else, which is then drawn unfiltered.
///
/// Offsets become a translation of the content (a translation commutes with blurs and shadows,
/// and a flood ignores its input) and consecutive blurs one blur, so most chains are a single
/// filter: Vello draws one primitive per layer, and nested filter layers lose what moves out of
/// their content's bounds.
fn filter_chain(
    filters: &[Arc<usvg::filter::Filter>],
    colors: &Colors,
) -> Option<(Vec<Filter>, (f32, f32))> {
    use usvg::filtra_types::{Input, Primitive};
    let mut chain: Vec<Filter> = Vec::new();
    let mut offset = (0.0, 0.0);
    for filter in filters {
        // The index of the node whose result came last: the source first.
        let mut previous: Option<usize> = None;
        for (index, node) in filter.nodes().iter().enumerate() {
            // The input must be what came before: the source first, then the last result.
            let chained = match (node.inputs.first(), previous) {
                (Some(Input::SourceGraphic), None) => true,
                (Some(Input::Result(i)), Some(last)) => *i == last,
                _ => false,
            };
            match &node.primitive {
                Primitive::GaussianBlur(blur) if chained => {
                    let (x, y) = (blur.std_dev_x, blur.std_dev_y);
                    if let Some(Filter::Blur {
                        std_deviation_x,
                        std_deviation_y,
                        ..
                    }) = chain.last_mut()
                    {
                        *std_deviation_x = std_deviation_x.hypot(f64::from(x));
                        *std_deviation_y = std_deviation_y.hypot(f64::from(y));
                    } else {
                        chain.push(Filter::blur_xy(f64::from(x), f64::from(y)));
                    }
                }
                Primitive::DropShadow(shadow) if chained => {
                    chain.push(Filter::DropShadow {
                        dx: f64::from(shadow.dx),
                        dy: f64::from(shadow.dy),
                        std_deviation_x: f64::from(shadow.std_dev_x),
                        std_deviation_y: f64::from(shadow.std_dev_y),
                        color: colors.filter_color(shadow.color, shadow.opacity),
                    });
                }
                Primitive::Offset(o) if chained => {
                    offset.0 += o.dx;
                    offset.1 += o.dy;
                }
                Primitive::Flood(flood) => {
                    // What came before is replaced, the offset included.
                    chain.clear();
                    offset = (0.0, 0.0);
                    chain.push(Filter::Flood {
                        color: colors.filter_color(flood.color, flood.opacity),
                    });
                }
                _ => return None,
            }
            previous = Some(index);
        }
    }
    Some((chain, offset))
}

fn blend_mode(mode: usvg::BlendMode) -> BlendMode {
    use usvg::BlendMode as B;
    let mix = match mode {
        B::PlusLighter => {
            return BlendMode::new(Mix::Normal, Compose::PlusLighter);
        }
        B::Normal => Mix::Normal,
        B::Multiply => Mix::Multiply,
        B::Screen => Mix::Screen,
        B::Overlay => Mix::Overlay,
        B::Darken => Mix::Darken,
        B::Lighten => Mix::Lighten,
        B::ColorDodge => Mix::ColorDodge,
        B::ColorBurn => Mix::ColorBurn,
        B::HardLight => Mix::HardLight,
        B::SoftLight => Mix::SoftLight,
        B::Difference => Mix::Difference,
        B::Exclusion => Mix::Exclusion,
        B::Hue => Mix::Hue,
        B::Saturation => Mix::Saturation,
        B::Color => Mix::Color,
        B::Luminosity => Mix::Luminosity,
    };
    BlendMode::new(mix, Compose::SrcOver)
}

/// The mask of a group (and the masks of that mask), recorded in window coordinates.
fn record_masks(
    mask: &usvg::Mask,
    transform: Affine,
    colors: &Colors,
    out: &mut Vec<record::Mask>,
) {
    let mode = match mask.kind() {
        usvg::MaskType::Luminance => MaskMode::Luminance {
            color_space: imaging::MaskColorSpace::Srgb,
        },
        usvg::MaskType::Alpha => MaskMode::Alpha,
    };
    out.push(Painter::<Scene>::record_mask(mode, |p| {
        let region = mask.rect().to_rect();
        let region = Rect::new(
            f64::from(region.left()),
            f64::from(region.top()),
            f64::from(region.right()),
            f64::from(region.bottom()),
        );
        p.with_fill_clip_transformed(region, transform, |p| {
            draw_group(&mut p.as_dyn(), mask.root(), transform, colors);
        });
    }));
    if let Some(inner) = mask.mask() {
        record_masks(inner, transform, colors, out);
    }
}

/// Draws a group: `transform` is its parent's user space. Transforms are composed per group, as
/// resvg does.
fn draw_group(painter: &mut Painter<'_>, group: &usvg::Group, transform: Affine, colors: &Colors) {
    let transform = transform * affine(group.transform());
    // A mask without content hides the group.
    if group.mask().is_some_and(|m| m.root().children().is_empty()) {
        return;
    }
    // A clip path can have a clip path of its own, in the same user space: each is a clip.
    let mut clips = 0;
    let mut clip = group.clip_path();
    while let Some(c) = clip {
        painter.push_fill_clip(clip_shape(c, transform));
        clips += 1;
        clip = c.clip_path();
    }
    let filtered = (!group.filters().is_empty())
        .then(|| filter_chain(group.filters(), colors))
        .flatten();
    let content = match filtered {
        Some((_, (dx, dy))) => transform * Affine::translate((f64::from(dx), f64::from(dy))),
        None => transform,
    };
    let filters = filtered.map(|(chain, _)| chain);
    let mut masks = Vec::new();
    if let Some(mask) = group.mask() {
        record_masks(mask, transform, colors, &mut masks);
    }
    let blend = group.blend_mode();
    let opacity = group.opacity().get();
    let mut groups = 0;
    // The filter region clips the filtered result; it also gives the filter its user space.
    let region = filters.as_ref().map(|_| {
        let r = group.filters()[0].rect().to_rect();
        Rect::new(
            f64::from(r.left()),
            f64::from(r.top()),
            f64::from(r.right()),
            f64::from(r.bottom()),
        )
    });
    // SVG applies the filters to the content, then the clip and the mask, then opacity and
    // blending. The innermost group is applied first, so the filter group is pushed last.
    if opacity < 1.0 || blend != usvg::BlendMode::Normal {
        painter
            .push_group(GroupRef::new().with_composite(Composite::new(blend_mode(blend), opacity)));
        groups += 1;
    }
    for mask in &masks {
        painter.push_group(GroupRef::new().with_mask(mask.as_ref()));
        groups += 1;
    }
    if let (Some(filters), Some(region)) = (&filters, &region) {
        painter.push_group(
            GroupRef::new()
                .with_filters(filters)
                .with_clip(ClipRef::Fill {
                    transform,
                    shape: (*region).into(),
                    fill_rule: Fill::NonZero,
                }),
        );
        groups += 1;
    }
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => draw_group(painter, g, content, colors),
            usvg::Node::Path(p) => draw_path(painter, p, content, colors),
            usvg::Node::Text(t) => draw_group(painter, t.flattened(), content, colors),
            usvg::Node::Image(image) => draw_image(painter, image, content, colors),
        }
    }
    for _ in 0..groups {
        painter.pop_group();
    }
    for _ in 0..clips {
        painter.pop_clip();
    }
}

fn draw_path(painter: &mut Painter<'_>, path: &usvg::Path, transform: Affine, colors: &Colors) {
    if !path.is_visible() {
        return;
    }
    let shape = bez_path(path.data());
    let fill = |painter: &mut Painter<'_>| {
        if let Some(fill) = path.fill() {
            let (brush, brush_transform) =
                colors.brush(fill.paint(), fill.opacity().get(), transform);
            let rule = match fill.rule() {
                usvg::FillRule::NonZero => Fill::NonZero,
                usvg::FillRule::EvenOdd => Fill::EvenOdd,
            };
            painter
                .fill(&shape, &brush)
                .transform(transform)
                .fill_rule(rule)
                .brush_transform(brush_transform)
                .draw();
        }
    };
    let stroke = |painter: &mut Painter<'_>| {
        if let Some(s) = path.stroke() {
            let (brush, brush_transform) = colors.brush(s.paint(), s.opacity().get(), transform);
            let mut style = Stroke::new(s.width().get() as f64)
                .with_caps(match s.linecap() {
                    usvg::LineCap::Butt => Cap::Butt,
                    usvg::LineCap::Round => Cap::Round,
                    usvg::LineCap::Square => Cap::Square,
                })
                .with_join(match s.linejoin() {
                    usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => Join::Miter,
                    usvg::LineJoin::Round => Join::Round,
                    usvg::LineJoin::Bevel => Join::Bevel,
                })
                .with_miter_limit(s.miterlimit().get() as f64);
            if let Some(dashes) = s.dasharray() {
                style = style.with_dashes(s.dashoffset() as f64, dashes.iter().map(|d| *d as f64));
            }
            painter
                .stroke(&shape, &style, &brush)
                .transform(transform)
                .brush_transform(brush_transform)
                .draw();
        }
    };
    match path.paint_order() {
        usvg::PaintOrder::FillAndStroke => {
            fill(painter);
            stroke(painter);
        }
        usvg::PaintOrder::StrokeAndFill => {
            stroke(painter);
            fill(painter);
        }
    }
}

/// An embedded image: an SVG is drawn as such, pixels are decoded with the formats deltaui
/// reads (PNG, and JPEG, WebP and GIF with their features) and drawn at their pixel size, which
/// usvg has already scaled into place.
fn draw_image(painter: &mut Painter<'_>, image: &usvg::Image, transform: Affine, colors: &Colors) {
    if !image.is_visible() {
        return;
    }
    let (bytes, format) = match image.kind() {
        usvg::ImageKind::SVG(tree) => {
            draw_group(painter, tree.root(), transform, colors);
            return;
        }
        usvg::ImageKind::PNG(data) => (data, image::ImageFormat::Png),
        usvg::ImageKind::JPEG(data) => (data, image::ImageFormat::Jpeg),
        usvg::ImageKind::WEBP(data) => (data, image::ImageFormat::WebP),
        usvg::ImageKind::GIF(data) => (data, image::ImageFormat::Gif),
    };
    let decoded = match image::load_from_memory_with_format(bytes, format) {
        Ok(decoded) => decoded.into_rgba8(),
        Err(error) => {
            tracing::warn!("SVG: an embedded {format:?} image can't be decoded: {error}");
            return;
        }
    };
    let (width, height) = decoded.dimensions();
    let mut brush = ImageBrush::new(ImageData {
        data: Blob::new(Arc::new(decoded.into_raw())),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    });
    brush.sampler.quality = match image.rendering_mode() {
        usvg::ImageRendering::OptimizeSpeed
        | usvg::ImageRendering::CrispEdges
        | usvg::ImageRendering::Pixelated => ImageQuality::Low,
        _ => ImageQuality::Medium,
    };
    painter.draw_image(&brush, transform);
}

/// Draws the SVG on the CPU at the real resolution (`scale_factor`), caches the image and draws
/// it: for SVGs with masks, filters, patterns, embedded images or blend modes.
fn paint_raster(
    painter: &mut Painter<'_>,
    data: &SvgData,
    rect: Rect,
    colors: &Colors,
    scale_factor: f64,
) {
    let width = (rect.width() * scale_factor).ceil() as u32;
    let height = (rect.height() * scale_factor).ceil() as u32;
    if width == 0 || height == 0 {
        return;
    }
    let rgba = colors.current.to_rgba8();
    let key = (width, height, [rgba.r, rgba.g, rgba.b, rgba.a]);
    let mut cache = data.raster.borrow_mut();
    if cache.as_ref().is_none_or(|(k, _)| *k != key) {
        // The GPU renderer takes no image with a side over 4096 px: a huge SVG is rasterized
        // smaller and drawn scaled up.
        let shrink =
            (f64::from(crate::widgets::MAX_IMAGE_SIDE) / f64::from(width.max(height))).min(1.0);
        let (raster_width, raster_height) = (
            ((f64::from(width) * shrink).round() as u32).max(1),
            ((f64::from(height) * shrink).round() as u32).max(1),
        );
        let size = data.tree.size();
        let mut scene = Scene::new();
        draw_group(
            &mut Painter::new(&mut scene).as_dyn(),
            data.tree.root(),
            Affine::scale_non_uniform(
                f64::from(raster_width) / f64::from(size.width()),
                f64::from(raster_height) / f64::from(size.height()),
            ),
            colors,
        );
        let Some(image) = rasterize(&scene, raster_width, raster_height) else {
            return;
        };
        *cache = Some((key, image));
    }
    if let Some((_, image)) = cache.as_ref() {
        let transform = Affine::translate(rect.origin().to_vec2())
            * Affine::scale(1.0 / scale_factor)
            * Affine::scale_non_uniform(
                f64::from(width) / f64::from(image.image.width),
                f64::from(height) / f64::from(image.image.height),
            );
        painter.draw_image(image, transform);
    }
}

// --- MARK: View

fn svg_node(source: SvgSource, alt: Option<String>) -> (NodeId, Rc<RefCell<SvgSource>>) {
    let shared = Rc::new(RefCell::new(source));
    let (s, s2) = (shared.clone(), shared.clone());
    let id = with_tree(|t| {
        let id = t.new_custom(Custom {
            measure: Some(Rc::new(move |max_w| {
                // The natural size, shrunk to fit the width on offer (as `image` does). A size
                // set with `.width(..)`/`.height(..)` or a style is a definite size and wins.
                let size = s2.borrow().size();
                let (w, h) = (size.width as f32, size.height as f32);
                match max_w {
                    Some(m) if w > m && w > 0.0 => (m, h * m / w),
                    _ => (w, h),
                }
            })),
            draw: Some(Rc::new(move |p, size, state| {
                paint_svg(
                    p,
                    &s.borrow(),
                    Rect::from_origin_size((0.0, 0.0), size),
                    state.color,
                    ColorMode::Original,
                    state.scale,
                )
            })),
            inherit: false,
        });
        t.set_role(id, Role::Image);
        t.set_tag(id, "svg");
        if let Some(alt) = alt {
            t.set_label(id, Some(Rc::from(alt.as_str())));
        }
        id
    });
    (id, shared)
}

/// An SVG image in its own colors (`currentColor` takes the text color). It's as large as
/// the SVG declares, shrunk (aspect ratio kept) where less width is on offer; [`SvgView::width`]
/// or [`SvgView::height`] scale it with the aspect ratio kept. A style size fits the image into
/// that box (centered).
/// See [`svg_icon`](crate::svg_icon) for icons that follow the text color.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # const LOGO: &str = "<svg/>";
/// # fn main() { let _ = {
/// ui! {
///     svg(LOGO, height: 32.0, alt: "Logo")
/// }
/// # }; }
/// ```
///
/// It follows a closure: `svg(move || if dark.get() { LOGO_DARK.into() } else { LOGO_LIGHT.into() })`.
pub fn svg(source: impl IntoSvg) -> SvgView {
    SvgView {
        source: source.into_svg(),
        alt: None,
        scale_to: None,
        mods: Default::default(),
    }
}

/// What [`svg`] shows: SVG text (`&'static str`, `String`), an [`SvgSource`], or a closure
/// returning an `SvgSource` (the image follows it).
pub trait IntoSvg {
    #[doc(hidden)]
    fn into_svg(self) -> SourceKind;
}

impl IntoSvg for SvgSource {
    fn into_svg(self) -> SourceKind {
        SourceKind::Static(self)
    }
}

impl IntoSvg for &'static str {
    fn into_svg(self) -> SourceKind {
        SourceKind::Static(self.into())
    }
}

impl IntoSvg for String {
    fn into_svg(self) -> SourceKind {
        SourceKind::Static(self.into())
    }
}

impl<F: Fn() -> SvgSource + 'static> IntoSvg for F {
    fn into_svg(self) -> SourceKind {
        SourceKind::Dynamic(Box::new(self))
    }
}

/// An SVG that follows `f` (e.g. switching between two images).
#[deprecated(since = "0.1.0", note = "use `svg(f)`: it takes a closure too")]
pub fn svg_dynamic(f: impl Fn() -> SvgSource + 'static) -> SvgView {
    svg(f)
}

#[doc(hidden)]
pub enum SourceKind {
    Static(SvgSource),
    Dynamic(Box<dyn Fn() -> SvgSource>),
}

#[derive(Clone, Copy)]
enum ScaleAxis {
    Width,
    Height,
}

/// An SVG image; see [`svg`].
pub struct SvgView {
    source: SourceKind,
    alt: Option<String>,
    scale_to: Option<(ScaleAxis, f64)>,
    mods: crate::view::Mods,
}

impl SvgView {
    /// Scales the image to `px` wide (height follows the aspect ratio).
    pub fn width(mut self, px: f64) -> Self {
        self.scale_to = Some((ScaleAxis::Width, px));
        self
    }

    /// Scales the image to `px` high (width follows the aspect ratio).
    pub fn height(mut self, px: f64) -> Self {
        self.scale_to = Some((ScaleAxis::Height, px));
        self
    }

    /// Describes the image for screen readers. Without it, the image is decorative.
    pub fn alt(mut self, alt: impl Into<String>) -> Self {
        self.alt = Some(alt.into());
        self
    }
}

impl crate::view::Widget for SvgView {
    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }

    fn build_node(self) -> Element {
        let cell: Rc<RefCell<Option<Rc<RefCell<SvgSource>>>>> = Rc::default();
        let node: Rc<std::cell::Cell<Option<NodeId>>> = Rc::default();
        let source = match self.source {
            SourceKind::Static(source) => source,
            SourceKind::Dynamic(f) => {
                let (c2, n2) = (cell.clone(), node.clone());
                bind(f, move |source| {
                    if let (Some(shared), Some(id)) = (c2.borrow().as_ref(), n2.get()) {
                        *shared.borrow_mut() = source;
                        with_tree(|t| {
                            if t.exists(id) {
                                t.invalidate_layout(id);
                                t.invalidate(id);
                            }
                        });
                    }
                })
            }
        };
        let natural = source.size();
        let (id, shared) = svg_node(source, self.alt);
        *cell.borrow_mut() = Some(shared);
        node.set(Some(id));
        let element = Element::new(id);
        match self.scale_to {
            Some((axis, px)) if natural.width > 0.0 && natural.height > 0.0 => {
                let size = match axis {
                    ScaleAxis::Width => Size::new(px, px * natural.height / natural.width),
                    ScaleAxis::Height => Size::new(px * natural.width / natural.height, px),
                };
                element.style(move |s| s.size(size.width, size.height))
            }
            _ => element,
        }
    }
}
crate::view::modifiers!(widget SvgView);
