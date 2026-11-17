//! The system clipboard: text, and images ([`write_image`], [`read_image`]).
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn paste_into_document(text: String) {}
//! # fn main() { let _ = {
//! # let url = String::from("https://example.org");
//! let m = menu().item("Copy link", move || clipboard::write_text(url.clone()));
//!
//! spawn_local(async move {
//!     if let Some(text) = clipboard::read_text().await {
//!         paste_into_document(text);
//!     }
//! });
//! # }; }
//! ```
//!
//! On the web, reading needs the user's permission (browsers ask, or only allow it during
//! a paste shortcut).

use std::cell::RefCell;

thread_local! {
    /// Used when there's no system clipboard (tests, or no clipboard service).
    static MEMORY: RefCell<Option<String>> = const { RefCell::new(None) };
}

thread_local! {
    /// The image, when there's no system clipboard (or it takes no images).
    static IMAGE_MEMORY: RefCell<Option<ClipboardImage>> = const { RefCell::new(None) };
}

/// An image on the clipboard: `width × height` pixels of RGBA, 8 bits per channel, not
/// premultiplied, row by row from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl ClipboardImage {
    /// An image from RGBA pixels; `None` if `rgba` isn't `width * height * 4` bytes.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        (rgba.len() as u64 == u64::from(width) * u64::from(height) * 4).then_some(Self {
            width,
            height,
            rgba,
        })
    }

    /// Decodes a PNG file.
    pub fn from_png(bytes: &[u8]) -> Option<Self> {
        let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
        let rgba = image.to_rgba8();
        Some(Self {
            width: rgba.width(),
            height: rgba.height(),
            rgba: rgba.into_raw(),
        })
    }

    /// Encodes the image as PNG.
    pub fn to_png(&self) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        if let Some(image) = image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone())
        {
            let _ = image.write_to(&mut out, image::ImageFormat::Png);
        }
        out.into_inner()
    }
}

/// Puts an image on the clipboard (other apps get it as PNG). On Wayland this needs a
/// compositor with the data-control protocol (wlroots compositors, Hyprland, KDE); on X11,
/// Windows, macOS and in browsers it works as is. On Android the image stays inside the app
/// for now.
pub fn write_image(image: ClipboardImage) {
    if !backend::write_image(&image) {
        IMAGE_MEMORY.with(|m| *m.borrow_mut() = Some(image));
    }
}

/// The image on the clipboard, if there is one (a PNG, or on Windows and macOS any image the
/// system can convert). On the web the browser asks the person first.
pub async fn read_image() -> Option<ClipboardImage> {
    match backend::read_image().await {
        Some(result) => result,
        None => IMAGE_MEMORY.with(|m| m.borrow().clone()),
    }
}

/// Puts `text` on the clipboard.
pub fn write_text(text: impl Into<String>) {
    let text = text.into();
    if !backend::write(&text) {
        MEMORY.with(|m| *m.borrow_mut() = Some(text));
    }
}

/// The text on the clipboard, if any.
pub async fn read_text() -> Option<String> {
    match backend::read().await {
        Some(result) => result,
        None => MEMORY.with(|m| m.borrow().clone()),
    }
}

/// Puts `text` on the primary selection: on Linux, selected text is pasted with the middle
/// button. Elsewhere this does nothing.
pub(crate) fn write_primary(text: &str) {
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    backend::write_primary(text);
    #[cfg(not(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    )))]
    let _ = text;
}

/// The text of the primary selection (Linux; `None` elsewhere).
pub(crate) async fn read_primary() -> Option<String> {
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    return backend::read_primary();
    #[cfg(not(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    )))]
    None
}

/// The system's `ClipboardManager` over JNI.
#[cfg(target_os = "android")]
pub(crate) mod backend {
    /// Nothing to connect: every call goes through JNI.
    pub(crate) fn init(_: &winit::window::Window) {}
    pub(crate) fn write(text: &str) -> bool {
        crate::android::app().is_some_and(|app| crate::android::clipboard_write(&app, text))
    }
    pub(crate) fn read_now() -> Option<Option<String>> {
        crate::android::app().map(|app| crate::android::clipboard_read(&app))
    }
    pub(crate) async fn read() -> Option<Option<String>> {
        read_now()
    }
    pub(crate) fn write_image(_: &super::ClipboardImage) -> bool {
        false
    }
    pub(crate) async fn read_image() -> Option<Option<super::ClipboardImage>> {
        None
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub(crate) mod backend {
    use std::cell::RefCell;

    use copypasta::ClipboardProvider;

    thread_local! {
        static SYSTEM: RefCell<Option<Box<dyn ClipboardProvider>>> = const { RefCell::new(None) };
        /// The primary selection (Linux).
        static PRIMARY: RefCell<Option<Box<dyn ClipboardProvider>>> = const { RefCell::new(None) };
        /// What was last put on the primary selection, for when there is no system one.
        static PRIMARY_MEMORY: RefCell<Option<String>> = const { RefCell::new(None) };
        /// Whether `SYSTEM` talks to Wayland directly (then reading tries the data-control
        /// protocol first).
        static WAYLAND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Connects to the system clipboard; called by the desktop host once a window exists.
    pub(crate) fn init(window: &winit::window::Window) {
        if SYSTEM.with(|s| s.borrow().is_some()) {
            return;
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        {
            use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
            if let Ok(handle) = window.display_handle()
                && let RawDisplayHandle::Wayland(display) = handle.as_raw()
            {
                // SAFETY: the display belongs to winit and outlives the event loop.
                let (primary, clipboard) = unsafe {
                    copypasta::wayland_clipboard::create_clipboards_from_external(
                        display.display.as_ptr(),
                    )
                };
                SYSTEM.with(|s| *s.borrow_mut() = Some(Box::new(clipboard)));
                PRIMARY.with(|s| *s.borrow_mut() = Some(Box::new(primary)));
                WAYLAND.with(|w| w.set(true));
                return;
            }
        }
        let _ = window;
        if let Ok(context) = copypasta::ClipboardContext::new() {
            SYSTEM.with(|s| *s.borrow_mut() = Some(Box::new(context)));
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        if let Ok(primary) = copypasta::x11_clipboard::X11ClipboardContext::<
            copypasta::x11_clipboard::Primary,
        >::new()
        {
            PRIMARY.with(|s| *s.borrow_mut() = Some(Box::new(primary)));
        }
    }

    /// Lets go of the system clipboard at the end of the event loop. A Wayland clipboard talks on
    /// winit's connection: dropping it later, in the thread-local destructors that run when the
    /// process exits (after that connection is closed), crashed every exit. It is leaked on
    /// purpose; the process is ending.
    pub(crate) fn shutdown() {
        if let Some(clipboard) = SYSTEM.with(|s| s.borrow_mut().take()) {
            std::mem::forget(clipboard);
        }
        if let Some(primary) = PRIMARY.with(|s| s.borrow_mut().take()) {
            std::mem::forget(primary);
        }
    }

    pub(crate) fn write(text: &str) -> bool {
        SYSTEM.with(|s| {
            s.borrow_mut()
                .as_mut()
                .is_some_and(|c| c.set_contents(text.to_owned()).is_ok())
        })
    }

    /// `None`: no system clipboard.
    pub(crate) fn read_now() -> Option<Option<String>> {
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        if WAYLAND.with(|w| w.get())
            && let Some(text) = read_data_control()
        {
            return Some(Some(text).filter(|t| !t.is_empty()));
        }
        SYSTEM.with(|s| {
            s.borrow_mut()
                .as_mut()
                .map(|c| c.get_contents().ok().filter(|t| !t.is_empty()))
        })
    }

    /// Some compositors (Hyprland) hand the selection only to one of an app's data devices,
    /// so the focus-based path often sees nothing. The data-control protocol has no such
    /// limit; compositors without it (GNOME) fall back to the focus-based path.
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    fn read_data_control() -> Option<String> {
        read_data_control_of(wl_clipboard_rs::paste::ClipboardType::Regular)
    }

    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    fn read_data_control_of(which: wl_clipboard_rs::paste::ClipboardType) -> Option<String> {
        use std::io::Read;

        use wl_clipboard_rs::paste::{MimeType, Seat, get_contents};
        let (mut pipe, _) = get_contents(which, Seat::Unspecified, MimeType::Text).ok()?;
        let mut text = String::new();
        pipe.read_to_string(&mut text).ok()?;
        Some(text)
    }

    pub(crate) async fn read() -> Option<Option<String>> {
        read_now()
    }

    thread_local! {
        /// Images on X11, Windows and macOS. Kept: on X11 the clipboard's content lives as
        /// long as its owner.
        static IMAGES: RefCell<Option<arboard::Clipboard>> = const { RefCell::new(None) };
    }

    fn with_images<R>(f: impl FnOnce(&mut arboard::Clipboard) -> R) -> Option<R> {
        IMAGES.with_borrow_mut(|c| {
            if c.is_none() {
                *c = arboard::Clipboard::new().ok();
            }
            c.as_mut().map(f)
        })
    }

    /// `false`: the system clipboard takes no images here.
    pub(crate) fn write_image(image: &super::ClipboardImage) -> bool {
        // No system clipboard at all (tests): keep it in memory, like text.
        if SYSTEM.with(|s| s.borrow().is_none()) {
            return false;
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        if WAYLAND.with(|w| w.get()) {
            use wl_clipboard_rs::copy::{MimeType, Options, Source};
            return Options::new()
                .copy(
                    Source::Bytes(image.to_png().into_boxed_slice()),
                    MimeType::Specific("image/png".into()),
                )
                .is_ok();
        }
        with_images(|c| {
            c.set_image(arboard::ImageData {
                width: image.width as usize,
                height: image.height as usize,
                bytes: std::borrow::Cow::Borrowed(&image.rgba),
            })
            .is_ok()
        })
        .unwrap_or(false)
    }

    /// `None`: no system clipboard (or none that takes images).
    pub(crate) async fn read_image() -> Option<Option<super::ClipboardImage>> {
        if SYSTEM.with(|s| s.borrow().is_none()) {
            return None;
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        if WAYLAND.with(|w| w.get()) {
            use std::io::Read;

            use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat, get_contents};
            return match get_contents(
                ClipboardType::Regular,
                Seat::Unspecified,
                MimeType::Specific("image/png"),
            ) {
                Ok((mut pipe, _)) => {
                    let mut bytes = Vec::new();
                    pipe.read_to_end(&mut bytes).ok()?;
                    Some(super::ClipboardImage::from_png(&bytes))
                }
                // Nothing or no image on it.
                Err(
                    wl_clipboard_rs::paste::Error::NoSeats
                    | wl_clipboard_rs::paste::Error::ClipboardEmpty
                    | wl_clipboard_rs::paste::Error::NoMimeType,
                ) => Some(None),
                // No data-control protocol: images aren't reachable.
                Err(_) => None,
            };
        }
        with_images(|c| {
            c.get_image().ok().and_then(|i| {
                super::ClipboardImage::new(i.width as u32, i.height as u32, i.bytes.into_owned())
            })
        })
    }

    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    pub(crate) fn write_primary(text: &str) {
        let written = PRIMARY.with(|s| {
            s.borrow_mut()
                .as_mut()
                .is_some_and(|c| c.set_contents(text.to_owned()).is_ok())
        });
        if !written {
            PRIMARY_MEMORY.with(|m| *m.borrow_mut() = Some(text.to_owned()));
        }
    }

    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    pub(crate) fn read_primary() -> Option<String> {
        if WAYLAND.with(|w| w.get())
            && let Some(text) = read_data_control_of(wl_clipboard_rs::paste::ClipboardType::Primary)
        {
            return Some(text).filter(|t| !t.is_empty());
        }
        let system = PRIMARY.with(|s| {
            s.borrow_mut()
                .as_mut()
                .map(|c| c.get_contents().ok().filter(|t| !t.is_empty()))
        });
        match system {
            Some(text) => text,
            None => PRIMARY_MEMORY.with(|m| m.borrow().clone()),
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) mod backend {
    use wasm_bindgen_futures::JsFuture;

    pub(crate) fn write(text: &str) -> bool {
        let Some(window) = web_sys::window() else {
            return false;
        };
        let _ = window.navigator().clipboard().write_text(text);
        true
    }

    pub(crate) fn write_image(image: &super::ClipboardImage) -> bool {
        use wasm_bindgen::JsCast;
        let Some(window) = web_sys::window() else {
            return false;
        };
        let png = image.to_png();
        let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(png.as_slice()));
        let options = web_sys::BlobPropertyBag::new();
        options.set_type("image/png");
        let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
        else {
            return false;
        };
        let record = js_sys::Object::new();
        if js_sys::Reflect::set(&record, &"image/png".into(), &blob).is_err() {
            return false;
        }
        let Ok(item) = web_sys::ClipboardItem::new_with_record_from_str_to_blob_promise(&record)
        else {
            return false;
        };
        let items = js_sys::Array::of1(item.unchecked_ref());
        let _ = window.navigator().clipboard().write(&items);
        true
    }

    pub(crate) async fn read_image() -> Option<Option<super::ClipboardImage>> {
        use wasm_bindgen::JsCast;
        let window = web_sys::window()?;
        let Ok(items) = JsFuture::from(window.navigator().clipboard().read()).await else {
            // Refused, or the browser can't: nothing to read.
            return Some(None);
        };
        for item in js_sys::Array::from(&items).iter() {
            let item: web_sys::ClipboardItem = item.unchecked_into();
            let has_png = item
                .types()
                .iter()
                .any(|t| t.as_string().as_deref() == Some("image/png"));
            if !has_png {
                continue;
            }
            let Ok(blob) = JsFuture::from(item.get_type("image/png")).await else {
                continue;
            };
            let blob: web_sys::Blob = blob.unchecked_into();
            let Ok(buffer) = JsFuture::from(blob.array_buffer()).await else {
                continue;
            };
            let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
            return Some(super::ClipboardImage::from_png(&bytes));
        }
        Some(None)
    }

    pub(crate) async fn read() -> Option<Option<String>> {
        let window = web_sys::window()?;
        let promise = window.navigator().clipboard().read_text();
        Some(
            JsFuture::from(promise)
                .await
                .ok()
                .and_then(|v| v.as_string()),
        )
    }
}
