//! Non-interactive views: images, selectable text, custom drawing.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use deltaui_reactive::{Effect, Signal};
use kurbo::{Rect, Size};
use peniko::{Color, ImageAlphaType, ImageBrush, ImageData, ImageFormat};

use crate::tree::*;
use crate::view::{Element, IntoText, View, ViewExt};
use crate::widgets::controls::{custom_leaf, redraw_on};

crate::view::element_view!(
    /// What [`selectable_text`] returns.
    SelectableTextView
);

/// Text that can be selected and copied (but not edited).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     selectable_text("Order #12345")
/// }
/// # }; }
/// ```
pub fn selectable_text(text: impl IntoText + 'static) -> SelectableTextView {
    SelectableTextView::new(move || selectable_with(text.into_text(), None, false))
}

/// Selectable text at a given size (`None`: the theme's), optionally monospace.
pub(crate) fn selectable_with(
    source: crate::view::TextSource,
    size: Option<f32>,
    mono: bool,
) -> Element {
    let value = Signal::new(source.get());
    if let crate::view::TextSource::Dynamic(f) = source {
        Effect::new(move || {
            let t = f();
            deltaui_reactive::untrack(|| value.set_if_changed(t));
        });
    }
    let mut cfg = crate::widgets::editor::EditorConfig::new(value.into());
    cfg.multiline = true;
    cfg.read_only = true;
    cfg.font_size = size;
    cfg.mono = mono;
    crate::widgets::editor::build_editor(cfg)
}

// --- MARK: Images

/// Decoded image pixels (RGBA8, unpremultiplied).
#[derive(Clone)]
pub struct ImageSource(ImageBrush);

/// The longest side an image keeps. The GPU renderer keeps images in atlas textures of 4096 px
/// and panics on a larger one (a 50 megapixel photo from a phone's camera), and the pixels
/// would be 200 MB. Larger images are scaled down, keeping their proportions.
pub const MAX_IMAGE_SIDE: u32 = 4000;

impl ImageSource {
    /// Pixels in RGBA8 (4 bytes per pixel, row by row, unpremultiplied). An image with a side
    /// longer than [`MAX_IMAGE_SIDE`] is scaled down to it.
    /// Invalid buffers produce a transparent pixel. Use [`Self::try_from_rgba8`]
    /// to handle errors explicitly.
    pub fn from_rgba8(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        Self::try_from_rgba8(width, height, pixels).unwrap_or_else(|error| {
            tracing::warn!("invalid {width} x {height} RGBA image: {error}");
            Self::rgba(1, 1, vec![0; 4])
        })
    }

    /// Builds an image from exactly four bytes per pixel. Rejects empty images,
    /// overflowing dimensions and incorrectly sized buffers before resizing.
    pub fn try_from_rgba8(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, ImageError> {
        let bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4));
        if pixels.is_empty() || bytes != Some(pixels.len()) {
            return Err(ImageError(
                "invalid RGBA dimensions or buffer length".into(),
            ));
        }
        let (width, height, pixels) = if width.max(height) > MAX_IMAGE_SIDE {
            let image = image::RgbaImage::from_raw(width, height, pixels)
                .ok_or_else(|| ImageError("invalid RGBA buffer".into()))?;
            let (width, height) = fit_side(width, height);
            let scaled = image::imageops::resize(
                &image,
                width,
                height,
                image::imageops::FilterType::Triangle,
            );
            (width, height, scaled.into_raw())
        } else {
            (width, height, pixels)
        };
        Ok(Self::rgba(width, height, pixels))
    }

    fn rgba(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        Self(ImageBrush::new(ImageData {
            data: peniko::Blob::new(Arc::new(pixels)),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width,
            height,
        }))
    }
}

/// `width` x `height` scaled to fit [`MAX_IMAGE_SIDE`] with the same proportions.
fn fit_side(width: u32, height: u32) -> (u32, u32) {
    let scale = f64::from(MAX_IMAGE_SIDE) / f64::from(width.max(height));
    let scaled = |side: u32| ((f64::from(side) * scale).round() as u32).clamp(1, MAX_IMAGE_SIDE);
    (scaled(width), scaled(height))
}

/// Why an image couldn't be decoded or loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageError(pub String);

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ImageError {}

impl ImageSource {
    /// Decodes PNG, JPEG, WebP or GIF (first frame) data. PNG always works; the others need the
    /// `image-jpeg`, `image-webp` and `image-gif` features (on by default).
    pub fn decode(bytes: &[u8]) -> Result<Self, ImageError> {
        let mut decoded = image::load_from_memory(bytes).map_err(|e| ImageError(e.to_string()))?;
        // Scaled down before the (four byte per pixel) conversion, which saves memory.
        if decoded.width().max(decoded.height()) > MAX_IMAGE_SIDE {
            decoded = decoded.resize(
                MAX_IMAGE_SIDE,
                MAX_IMAGE_SIDE,
                image::imageops::FilterType::Triangle,
            );
        }
        let rgba = decoded.into_rgba8();
        let (width, height) = rgba.dimensions();
        Self::try_from_rgba8(width, height, rgba.into_raw())
    }

    /// Reads and decodes an image file (on a background thread).
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn load(path: impl Into<std::path::PathBuf>) -> Result<Self, ImageError> {
        let path = path.into();
        deltaui_reactive::try_unblock(move || {
            let bytes =
                std::fs::read(&path).map_err(|e| ImageError(format!("{}: {e}", path.display())))?;
            Self::decode(&bytes)
        })
        .await
        .map_err(|e| ImageError(e.to_string()))?
    }

    /// Decodes a file the user dropped or picked (desktop: on a background thread).
    pub async fn from_file(file: &crate::DroppedFile) -> Result<Self, ImageError> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = file.path() {
            return Self::load(path.to_path_buf()).await;
        }
        let bytes = file.read().await.map_err(ImageError)?;
        Self::decode(&bytes)
    }

    /// An image over pixels that are already RGBA8 and not larger than [`MAX_IMAGE_SIDE`]
    /// (nothing is copied or scaled).
    #[cfg(feature = "video")]
    pub(crate) fn from_image_data(data: ImageData) -> Self {
        Self(ImageBrush::new(data))
    }

    pub(crate) fn brush(&self) -> &ImageBrush {
        &self.0
    }

    /// The pixels as a one-color shape: the transparency is kept, the colors become `color`. Done
    /// on the pixels, not with a blend mode at paint time (the GPU renderer ignores that).
    fn tinted(&self, color: Color) -> ImageBrush {
        let [r, g, b, a] = color.to_rgba8().to_u8_array();
        let mut pixels = self.0.image.data.data().to_vec();
        for px in pixels.as_chunks_mut::<4>().0 {
            px[0] = r;
            px[1] = g;
            px[2] = b;
            px[3] = (u16::from(px[3]) * u16::from(a) / 255) as u8;
        }
        ImageBrush::new(ImageData {
            data: peniko::Blob::new(Arc::new(pixels)),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: self.0.image.width,
            height: self.0.image.height,
        })
    }

    /// Width and height in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.0.image.width, self.0.image.height)
    }
}

impl std::fmt::Debug for ImageSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (w, h) = self.size();
        write!(f, "ImageSource({w}×{h})")
    }
}

impl PartialEq for ImageSource {
    fn eq(&self, other: &Self) -> bool {
        self.0.image.data.id() == other.0.image.data.id()
    }
}

/// How an image fills its box: `Contain` (default), `Cover`, `Stretch`, `FitWidth`,
/// `FitHeight`, `ScaleDown`, `None`.
pub use crate::properties::ObjectFit as Fit;

/// An image. The source can change reactively.
///
/// Without a size in its style the image is as large as its pixels, one pixel per logical pixel
/// (shrunk to the width on offer). Give it a size to draw it at another one; `fit` decides how it
/// fills that box. This holds for [`image_async`] too.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let photo: Signal<ImageSource> = todo!();
/// ui! {
///     image(move || photo.get(), fit: Fit::Cover, alt: "A mountain", style: { size: (160.0, 120.0) })
/// }
/// # }; }
/// ```
pub fn image(source: impl Fn() -> ImageSource + 'static) -> ImageView {
    ImageView {
        mods: Default::default(),
        source: Box::new(source),
        alt: None,
        fit: None,
        tint: None,
    }
}

/// An image; see [`image()`](crate::image()).
pub struct ImageView {
    source: Box<dyn Fn() -> ImageSource>,
    alt: Option<String>,
    fit: Option<Fit>,
    tint: Option<Box<dyn Fn() -> Color>>,
    mods: crate::view::Mods,
}

impl ImageView {
    /// Draws the image as a one-color shape: its transparency is kept, its colors are replaced
    /// by `color` (monochrome icons that follow the color scheme).
    pub fn tint(self, color: Color) -> Self {
        self.tint_with(move || color)
    }

    /// Like [`tint`](Self::tint) with a color that follows signals. A changed color repaints the
    /// image; the pixels are not decoded or uploaded again.
    pub fn tint_with(mut self, color: impl Fn() -> Color + 'static) -> Self {
        self.tint = Some(Box::new(color));
        self
    }

    /// Description for screen readers.
    pub fn alt(mut self, alt: impl Into<String>) -> Self {
        self.alt = Some(alt.into());
        self
    }

    /// How the image fills its box (default: [`Fit::Contain`]).
    pub fn fit(mut self, fit: Fit) -> Self {
        self.fit = Some(fit);
        self
    }
}

impl crate::view::Widget for ImageView {
    fn build_node(self) -> Element {
        let current = Rc::new(RefCell::new(None::<ImageSource>));
        let (measure_current, draw_current) = (current.clone(), current.clone());
        let fit = self.fit.unwrap_or_default();
        let tint = self.tint.map(|f| {
            let current = Rc::new(Cell::new(Color::TRANSPARENT));
            (f, current)
        });
        let draw_tint = tint.as_ref().map(|(_, c)| c.clone());
        let tint_cache = RefCell::new(None::<((u64, [u8; 4]), ImageBrush)>);
        let id = custom_leaf(
            Some(Rc::new(move |max_w| {
                // The natural size, shrunk to fit the width on offer.
                let (w, h) = measure_current
                    .borrow()
                    .as_ref()
                    .map(|i| i.size())
                    .unwrap_or((0, 0));
                let (w, h) = (w as f32, h as f32);
                match max_w {
                    Some(m) if w > m && w > 0.0 => (m, h * m / w),
                    _ => (w, h),
                }
            })),
            false,
            move |p, size, _| {
                if let Some(image) = draw_current.borrow().as_ref() {
                    let (iw, ih) = image.size();
                    let content = Rect::from_origin_size((0.0, 0.0), size);
                    let transform = fit.affine(content, Rect::new(0.0, 0.0, iw as f64, ih as f64));
                    p.with_fill_clip(content, |p| match &draw_tint {
                        None => p.draw_image(image.brush(), transform),
                        Some(color) => {
                            // Tinted pixels, made again only for another image or color.
                            let key = (
                                image.brush().image.data.id(),
                                color.get().to_rgba8().to_u8_array(),
                            );
                            let mut cache = tint_cache.borrow_mut();
                            if cache.as_ref().map(|(k, _)| *k) != Some(key) {
                                *cache = Some((key, image.tinted(color.get())));
                            }
                            p.draw_image(&cache.as_ref().unwrap().1, transform);
                        }
                    });
                }
            },
        );
        if let Some((color, current)) = tint {
            redraw_on(id, move || current.set(color()));
        }
        let source = self.source;
        Effect::new(move || {
            let image = source();
            // Another picture of the same size (a camera preview) only needs painting again.
            let same_size = current.borrow().as_ref().map(|i| i.size()) == Some(image.size());
            *current.borrow_mut() = Some(image);
            with_tree(|t| {
                if same_size {
                    t.invalidate(id);
                } else if t.exists(id) {
                    t.invalidate_layout(id);
                }
            });
        });
        with_tree(|t| {
            t.set_role(id, accesskit::Role::Image);
            if let Some(alt) = &self.alt {
                t.set_label(id, Some(Rc::from(alt.as_str())));
            }
        });
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget ImageView);

/// The state of an [`image_async`].
#[derive(Clone, Debug, PartialEq)]
enum Loading {
    Pending,
    Ready(ImageSource),
    Failed(String),
}

/// An image that loads asynchronously, with a placeholder meanwhile.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let path = String::from("photo.jpg");
/// ui! {
///     image_async(move || ImageSource::load(path.clone()), fit: Fit::Cover, style: { size: (160.0, 120.0) })
///         .placeholder(|| container(spinner()))
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let path = String::from("photo.jpg");
/// image_async(move || ImageSource::load(path.clone()))
///     .placeholder(|| container(spinner()))
///     .fit(Fit::Cover)
///     .style(|s| s.size(160.0, 120.0))
/// # }; }
/// ```
pub fn image_async<F>(load: impl FnOnce() -> F + 'static) -> AsyncImageView
where
    F: std::future::Future<Output = Result<ImageSource, ImageError>> + 'static,
{
    AsyncImageView {
        mods: Default::default(),
        load: Box::new(move || Box::pin(load())),
        placeholder: None,
        error: None,
        alt: None,
        fit: None,
        tint: None,
    }
}

type LoadImage = Box<
    dyn FnOnce() -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<ImageSource, ImageError>>>,
    >,
>;

/// An image that loads asynchronously; see [`image_async`].
pub struct AsyncImageView {
    load: LoadImage,
    placeholder: Option<Box<dyn Fn() -> crate::view::AnyView>>,
    error: Option<Box<dyn Fn(String) -> crate::view::AnyView>>,
    alt: Option<String>,
    fit: Option<Fit>,
    tint: Option<Rc<dyn Fn() -> Color>>,
    mods: crate::view::Mods,
}

impl AsyncImageView {
    /// Draws the image as a one-color shape; see [`ImageView::tint`].
    pub fn tint(self, color: Color) -> Self {
        self.tint_with(move || color)
    }

    /// Like [`tint`](Self::tint) with a color that follows signals; see [`ImageView::tint_with`].
    pub fn tint_with(mut self, color: impl Fn() -> Color + 'static) -> Self {
        self.tint = Some(Rc::new(color));
        self
    }

    /// Shown while loading (default: a spinner).
    pub fn placeholder<V: View>(mut self, view: impl Fn() -> V + 'static) -> Self {
        self.placeholder = Some(Box::new(move || view().into_any()));
        self
    }

    /// Shown if loading failed, with the error (default: nothing).
    pub fn on_error<V: View>(mut self, view: impl Fn(String) -> V + 'static) -> Self {
        self.error = Some(Box::new(move |e| view(e).into_any()));
        self
    }

    /// Description for screen readers.
    pub fn alt(mut self, alt: impl Into<String>) -> Self {
        self.alt = Some(alt.into());
        self
    }

    /// How the image fills its box.
    pub fn fit(mut self, fit: Fit) -> Self {
        self.fit = Some(fit);
        self
    }
}

impl crate::view::Widget for AsyncImageView {
    fn build_node(self) -> Element {
        let state = Signal::new(Loading::Pending);
        let load = self.load;
        deltaui_reactive::spawn_local(async move {
            let result = load().await;
            state.set(match result {
                Ok(image) => Loading::Ready(image),
                Err(e) => Loading::Failed(e.0),
            });
        });
        let (placeholder, error, alt, fit, tint) =
            (self.placeholder, self.error, self.alt, self.fit, self.tint);
        // A box of its own for the caller's size; what is shown (spinner, image, error) lives
        // inside it and can't grow it.
        crate::widgets::container(crate::control::dynamic(
            move || state.get(),
            move |loading| match loading {
                Loading::Pending => match &placeholder {
                    Some(view) => view(),
                    None => crate::widgets::center(crate::widgets::spinner()).into_any(),
                },
                Loading::Ready(source) => {
                    let mut view = image(move || source.clone());
                    if let Some(alt) = &alt {
                        view = view.alt(alt.clone());
                    }
                    if let Some(fit) = fit {
                        view = view.fit(fit);
                    }
                    if let Some(tint) = tint.clone() {
                        view = view.tint_with(move || tint());
                    }
                    // The box the caller sized is the image's box: it fills it and may shrink
                    // below the picture's natural size (a tall photo in a wide box), so the fit
                    // decides what shows.
                    let element = crate::view::ViewExt::style(view, |s| {
                        s.fill_width().fill_height().min_width(0.0).min_height(0.0)
                    })
                    .build();
                    // An image doesn't shrink on its own (its natural size is its minimum).
                    with_tree(|t| t.set_base(element.id, |b| b.flex_shrink = 1.0));
                    element.into_any()
                }
                Loading::Failed(e) => match &error {
                    Some(view) => view(e),
                    None => crate::widgets::empty().into_any(),
                },
            },
        ))
        .clip()
        .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget AsyncImageView);

// --- MARK: Canvas

crate::view::element_view!(
    /// What [`canvas`] returns.
    CanvasView
);

/// Custom drawing. `draw` re-runs when a signal it reads changes or the size changes.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # use deltaui::kurbo::Rect;
/// # fn main() { let _ = {
/// ui! {
///     canvas(move |p, size| {
///         p.fill_rect(Rect::from_origin_size((0.0, 0.0), size), theme().accent);
///     })
/// }
/// # }; }
/// ```
pub fn canvas(draw: impl Fn(&mut crate::draw::Painter<'_>, Size) + 'static) -> CanvasView {
    CanvasView::new(move || {
        let draw = Rc::new(draw);
        let last_size = Rc::new(Cell::new(Size::new(1.0, 1.0)));
        let (paint_draw, paint_size) = (draw.clone(), last_size.clone());
        let id = custom_leaf(None, false, move |p, size, _| {
            paint_size.set(size);
            paint_draw(&mut crate::draw::Painter::new(p.sink_mut()), size);
        });
        // Tracks the signals `draw` reads (with the last size) and repaints when they change.
        redraw_on(id, move || {
            let mut scratch = imaging::record::Scene::new();
            draw(
                &mut crate::draw::Painter::new(&mut scratch),
                last_size.get(),
            );
        });
        // A canvas without a size of its own has none; give it the room it is offered.
        with_tree(|t| t.set_base(id, |b| b.flex_grow = 0.0));
        Element::new(id)
    })
}
