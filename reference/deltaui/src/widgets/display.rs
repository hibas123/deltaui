//! Non-interactive views: indicators, images, dividers, selectable text, custom drawing.

use std::sync::Arc;

use deltaui_reactive::Signal;
use masonry::core::NewWidget;
use masonry::imaging::Painter;
use masonry::kurbo::Size;
use masonry::peniko::{ImageAlphaType, ImageBrush, ImageData, ImageFormat};
use masonry::widgets::{
    Badge, Canvas, CanvasSizeChanged, Divider, Image, ProgressBar, Prose, TextArea,
};

use crate::bridge::{self, LazyId, bind_widget};
use crate::view::{Element, IntoText, View, ViewExt};

/// A progress bar. `None` shows an indeterminate bar; `Some(0.0..=1.0)` the progress.
///
/// ```ignore
/// ui! {
///     column {
///         progress(move || Some(done.get() as f64 / total as f64)),
///         progress(|| None), // indeterminate
///     }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// column((progress(move || Some(done.get() as f64 / total as f64)), progress(|| None)))
/// ```
pub fn progress(value: impl Fn() -> Option<f64> + 'static) -> Element {
    // The percentage text sits in the middle of the bar, and the bar's fill passes through it:
    // the bar paints it twice, in the color for the track and in the one for the fill, each
    // where its background is. The colors are the ones that read on those backgrounds.
    let colors = || crate::theme::theme_with(|t| (t.text_on(t.control), t.text_on(t.accent)));
    let id = LazyId::new();
    let initial = bind_widget::<ProgressBar, _>(&id, value, ProgressBar::set_progress);
    let widget = NewWidget::new(ProgressBar::new(initial));
    id.set(widget.id());
    let (off_bar, on_bar) = bridge::bind(colors, move |(off_bar, on_bar)| {
        bridge::queue_edit::<ProgressBar>(widget_id_of(&id), move |mut bar| {
            ProgressBar::set_label_colors(&mut bar, off_bar, on_bar);
        });
    });
    bridge::queue_edit::<ProgressBar>(widget.id(), move |mut bar| {
        ProgressBar::set_label_colors(&mut bar, off_bar, on_bar);
    });
    Element::new(widget)
}

fn widget_id_of(id: &LazyId) -> masonry::core::WidgetId {
    id.get().expect("the progress bar was built")
}

/// A loading spinner.
/// It only animates while visible.
///
/// ```ignore
/// ui! {
///     row { spinner(), text("Loading…") }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// row((spinner(), text("Loading…")))
/// ```
pub fn spinner() -> Element {
    Element::new(NewWidget::new(crate::widgets::SpinnerWidget::default()))
}

/// A horizontal separator line.
///
/// ```ignore
/// ui! {
///     column { text("Above"), divider(), text("Below") }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// column((text("Above"), divider(), text("Below")))
/// ```
pub fn divider() -> Element {
    Element::new(NewWidget::new(Divider::horizontal()))
}

/// A vertical separator line.
///
/// ```ignore
/// ui! {
///     row { text("One"), vertical_divider(), text("Two") }
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// row((text("One"), vertical_divider(), text("Two")))
/// ```
pub fn vertical_divider() -> Element {
    Element::new(NewWidget::new(Divider::vertical()))
}

/// A small pill with text, e.g. a counter.
///
/// ```ignore
/// ui! {
///     badge("3")
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// badge("3")
/// ```
pub fn badge(text: impl IntoText) -> Element {
    let id = LazyId::new();
    let initial = text.into_text().bind({
        let id = id.clone();
        move |t| {
            if let Some(id) = id.get() {
                // The label keeps its style, and it is changed in place: replacing the child
                // twice before the tree took the first new one panicked ("child not found").
                bridge::queue_edit::<Badge>(id, move |mut w| {
                    let mut child = Badge::child_mut(&mut w);
                    if let Some(mut label) = child.try_downcast::<masonry::widgets::Label>() {
                        masonry::widgets::Label::set_text(&mut label, t);
                    }
                });
            }
        }
    });
    let widget = NewWidget::new(Badge::with_text(initial));
    id.set(widget.id());
    Element::new(widget)
}

/// Text that can be selected and copied (but not edited).
///
/// ```ignore
/// ui! {
///     selectable_text("Order #12345")
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// selectable_text("Order #12345")
/// ```
pub fn selectable_text(text: impl IntoText) -> Element {
    let id = LazyId::new();
    let initial = text.into_text().bind({
        let id = id.clone();
        move |t| {
            if let Some(id) = id.get() {
                bridge::queue_edit::<Prose>(id, move |mut w| {
                    let mut area = Prose::text_mut(&mut w);
                    TextArea::reset_text(&mut area, &t);
                });
            }
        }
    });
    let widget = NewWidget::new(Prose::new(&initial));
    id.set(widget.id());
    Element::new(widget)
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
    pub fn from_rgba8(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        assert_eq!(
            pixels.len(),
            (width as usize) * (height as usize) * 4,
            "pixel buffer has wrong size"
        );
        let (width, height, pixels) = if width.max(height) > MAX_IMAGE_SIDE {
            let image = image::RgbaImage::from_raw(width, height, pixels)
                .expect("the size was checked above");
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
        Self(ImageBrush::new(ImageData {
            data: masonry::peniko::Blob::new(Arc::new(pixels)),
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
        Ok(Self::from_rgba8(width, height, rgba.into_raw()))
    }

    /// Reads and decodes an image file (on a background thread).
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn load(path: impl Into<std::path::PathBuf>) -> Result<Self, ImageError> {
        let path = path.into();
        deltaui_reactive::unblock(move || {
            let bytes =
                std::fs::read(&path).map_err(|e| ImageError(format!("{}: {e}", path.display())))?;
            Self::decode(&bytes)
        })
        .await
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

    pub(crate) fn brush(&self) -> &ImageBrush {
        &self.0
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
pub use masonry::properties::ObjectFit as Fit;

/// An image. The source can change reactively.
///
/// ```ignore
/// ui! {
///     image(move || photo.get(), fit: Fit::Cover, alt: "A mountain", style: { size: (160.0, 120.0) })
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// image(move || photo.get()).fit(Fit::Cover).alt("A mountain").style(|s| s.size(160.0, 120.0))
/// ```
pub fn image(source: impl Fn() -> ImageSource + 'static) -> ImageView {
    ImageView {
        source: Box::new(source),
        alt: None,
        fit: None,
    }
}

/// An image; see [`image()`](crate::image()).
pub struct ImageView {
    source: Box<dyn Fn() -> ImageSource>,
    alt: Option<String>,
    fit: Option<Fit>,
}

impl ImageView {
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

impl View for ImageView {
    fn build(self) -> Element {
        let id = LazyId::new();
        let initial = bind_widget::<Image, _>(&id, self.source, |w, s: ImageSource| {
            Image::set_image_data(w, s.0)
        });
        let mut image = Image::new(initial.0);
        image = match self.alt {
            Some(alt) => image.with_alt_text(alt),
            None => image.decorative(true),
        };
        let mut widget = NewWidget::new(image);
        if let Some(fit) = self.fit {
            widget = widget.with_props(masonry::core::PropertySet::one(fit));
        }
        id.set(widget.id());
        Element::new(widget)
    }
}

/// The state of an [`image_async`].
#[derive(Clone, Debug, PartialEq)]
enum Loading {
    Pending,
    Ready(ImageSource),
    Failed(String),
}

/// An image that loads asynchronously, with a placeholder meanwhile.
///
/// ```ignore
/// ui! {
///     image_async(move || ImageSource::load(path.clone()), fit: Fit::Cover, style: { size: (160.0, 120.0) })
///         .placeholder(|| container(spinner()))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// image_async(move || ImageSource::load(path.clone()))
///     .placeholder(|| container(spinner()))
///     .fit(Fit::Cover)
///     .style(|s| s.size(160.0, 120.0))
/// ```
pub fn image_async<F>(load: impl FnOnce() -> F + 'static) -> AsyncImageView
where
    F: std::future::Future<Output = Result<ImageSource, ImageError>> + 'static,
{
    AsyncImageView {
        load: Box::new(move || Box::pin(load())),
        placeholder: None,
        error: None,
        alt: None,
        fit: None,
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
}

impl AsyncImageView {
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

impl View for AsyncImageView {
    fn build(self) -> Element {
        let state = Signal::new(Loading::Pending);
        let load = self.load;
        deltaui_reactive::spawn_local(async move {
            let result = load().await;
            state.set(match result {
                Ok(image) => Loading::Ready(image),
                Err(e) => Loading::Failed(e.0),
            });
        });
        let (placeholder, error, alt, fit) = (self.placeholder, self.error, self.alt, self.fit);
        crate::control::dynamic(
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
                    view.into_any()
                }
                Loading::Failed(e) => match &error {
                    Some(view) => view(e),
                    None => crate::widgets::empty().into_any(),
                },
            },
        )
        .build()
    }
}

// --- MARK: Canvas

/// Custom drawing. `draw` re-runs when a signal it reads changes or the size changes.
///
/// ```ignore
/// ui! {
///     canvas(move |p, size| {
///         p.fill_rect(Rect::from_origin_size((0.0, 0.0), size), theme().accent);
///     })
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// canvas(move |p, size| {
///     p.fill_rect(Rect::from_origin_size((0.0, 0.0), size), theme().accent);
/// })
/// ```
pub fn canvas(draw: impl Fn(&mut Painter<'_>, Size) + 'static) -> Element {
    let size = Signal::new(Size::ZERO);
    let widget = NewWidget::new(Canvas::default());
    let id = widget.id();
    let draw = std::rc::Rc::new(draw);
    deltaui_reactive::Effect::new(move || {
        let size = size.get();
        // Record the drawing now (tracking signals), replay it into the canvas later.
        let mut recording = masonry::imaging::record::Scene::new();
        {
            let mut painter = Painter::new(&mut recording);
            draw(&mut painter.as_dyn(), size);
        }
        bridge::queue_edit::<Canvas>(id, move |mut w| {
            Canvas::update_scene(&mut w, move |_, scene, _| {
                Painter::new(scene).replay(&recording)
            });
        });
    });
    bridge::on_typed_action::<CanvasSizeChanged>(id, move |changed| {
        size.set_if_changed(changed.size)
    });
    Element::new(widget)
}
