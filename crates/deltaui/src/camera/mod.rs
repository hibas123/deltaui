//! The camera and a QR scanner (feature `camera`, which includes `qr` and `permission`).
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn pair_with(text: String) {}
//! # fn main() { let _ = {
//! spawn_local(async move {
//!     match deltaui::camera::scan_code().await {
//!         Ok(Some(text)) => pair_with(text),
//!         Ok(None) => {}                          // the user closed the scanner
//!         Err(e) => toast(Toast::error(e.to_string())),
//!     }
//! });
//! # }; }
//! ```
//!
//! [`scan_code`] asks for the camera permission, shows a full-window modal with the live
//! picture and a cancel button, and resolves with the first QR code it reads. For your own
//! picture handling use [`open`](fn@open), which delivers [`Frame`]s from another thread.
//!
//! | Platform | Backend |
//! |---|---|
//! | Android | NDK Camera2 (`libcamera2ndk`) and `AImageReader`; needs `<uses-permission android:name="android.permission.CAMERA"/>` in the manifest and API level 24 |
//! | Web | `getUserMedia` (needs HTTPS or `localhost`) |
//! | Linux | video4linux2 (`/dev/video*`, YUYV or MJPEG), the first capture device; the picture is mirrored for [`Facing::Front`] |
//! | Windows | Media Foundation (the first camera, converted to RGB32 by the source reader) |
//! | macOS | AVFoundation (`AVCaptureSession`, the default video device); a bundled app needs `NSCameraUsageDescription` in its Info.plist |
//! | Other | [`open`](fn@open) returns [`CameraError::Unsupported`] |
//!
//! The picture is turned upright for a phone held in portrait; it does not follow the device
//! rotation.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use deltaui_reactive::{Owner, Signal, spawn_local, ui_channel};

use crate::permission::{self, Permission};
use crate::prelude::*;
use crate::widgets::{Fit, ImageSource};

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
use android as backend;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
use web as backend;

#[cfg(all(target_os = "linux", not(target_os = "android")))]
mod linux;
#[cfg(all(target_os = "linux", not(target_os = "android")))]
use linux as backend;

// BGRA pictures, which Windows and macOS deliver (also compiled for the tests).
#[cfg(any(target_os = "windows", target_os = "macos", test))]
mod bgra;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as backend;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as backend;

#[cfg(not(any(
    target_os = "android",
    target_arch = "wasm32",
    target_os = "linux",
    target_os = "windows",
    target_os = "macos"
)))]
mod backend {
    use super::*;

    pub(super) struct Handle;

    pub(super) fn open(
        _facing: Facing,
        _on_frame: Box<dyn Fn(Frame) + Send + Sync>,
    ) -> Result<Handle, CameraError> {
        Err(CameraError::Unsupported)
    }
}

/// Which camera to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Facing {
    /// The camera on the back (the default), or the only one there is.
    #[default]
    Back,
    /// The selfie camera, shown mirrored.
    Front,
}

/// One picture of the camera: RGBA8 (4 bytes per pixel, row by row), upright.
#[derive(Clone)]
pub struct Frame {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels.
    pub rgba: Vec<u8>,
}

impl Frame {
    /// The picture as an image for [`image`](crate::image()).
    pub fn to_image(&self) -> ImageSource {
        ImageSource::from_rgba8(self.width, self.height, self.rgba.clone())
    }

    /// The picture at half the size in each direction (averaging 2x2 pixels): a quarter of the
    /// data to copy and upload, which is all a live preview needs.
    pub fn to_half_image(&self) -> ImageSource {
        let (w, h) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        let at = |x: u32, y: u32, c: usize| {
            let (x, y) = (x.min(self.width - 1), y.min(self.height - 1));
            u32::from(self.rgba[((y * self.width + x) * 4) as usize + c])
        };
        for y in 0..h {
            for x in 0..w {
                for c in 0..4 {
                    let sum = at(2 * x, 2 * y, c)
                        + at(2 * x + 1, 2 * y, c)
                        + at(2 * x, 2 * y + 1, c)
                        + at(2 * x + 1, 2 * y + 1, c);
                    out.push((sum / 4) as u8);
                }
            }
        }
        ImageSource::from_rgba8(w, h, out)
    }

    /// The texts of the QR codes in the picture.
    pub fn qr_codes(&self) -> Vec<String> {
        crate::qr::decode_rgba(self.width, self.height, &self.rgba)
    }
}

/// Why the camera could not be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CameraError {
    /// The user did not allow the camera.
    PermissionDenied,
    /// There is no camera, or it is used by another app.
    NoCamera,
    /// This platform has no camera backend yet.
    Unsupported,
    /// The system reported an error.
    Failed(String),
}

impl fmt::Display for CameraError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CameraError::PermissionDenied => f.write_str("Camera access was denied"),
            CameraError::NoCamera => f.write_str("No camera available"),
            CameraError::Unsupported => f.write_str("The camera is not supported on this platform"),
            CameraError::Failed(why) => write!(f, "Camera error: {why}"),
        }
    }
}

impl std::error::Error for CameraError {}

/// Whether this platform has a camera backend (everything but iOS and the BSDs). Hide the scan button when it
/// is `false`.
pub const fn is_supported() -> bool {
    cfg!(any(
        target_os = "android",
        target_arch = "wasm32",
        target_os = "linux"
    ))
}

/// A running camera; it stops when dropped.
pub struct Camera {
    _handle: backend::Handle,
}

/// Starts the camera. `on_frame` is called for every picture on a thread of the camera backend
/// (about 30 times a second): keep it short, and hand work to the UI with
/// [`ui_channel`]. The permission must be granted already, see
/// [`request_permission`].
pub fn open(
    facing: Facing,
    on_frame: impl Fn(Frame) + Send + Sync + 'static,
) -> Result<Camera, CameraError> {
    backend::open(facing, Box::new(on_frame)).map(|_handle| Camera { _handle })
}

/// Asks for the camera permission (nothing to ask on the desktop and the web, where the
/// browser asks when the camera starts). Resolves with whether the camera may be used.
pub async fn request_permission() -> bool {
    try_request_permission().await.unwrap_or(false)
}

/// Like [`request_permission`], but a failure to ask (on Android: deltaui's Java part can't be
/// called, as when R8 removed it from a release build) is an error instead of a "no".
pub async fn try_request_permission() -> Result<bool, CameraError> {
    let (tx, mut rx) = ui_channel::<Result<bool, String>>();
    permission::try_request(Permission::Camera, move |answer| {
        let _ = tx.send(answer);
    });
    match rx.recv().await {
        Some(answer) => answer.map_err(CameraError::Failed),
        None => Ok(false),
    }
}

/// Shows the camera in a modal and resolves with the text of the first QR code it reads, or
/// `None` when the user closes it.
pub async fn scan_code() -> Result<Option<String>, CameraError> {
    if !try_request_permission().await? {
        return Err(CameraError::PermissionDenied);
    }
    // What the camera thread tells the UI: a picture to show, or a code it read.
    enum Event {
        Preview(Frame),
        Code(String),
    }
    let (tx, mut rx) = ui_channel::<Event>();
    let count = std::sync::atomic::AtomicUsize::new(0);
    let camera = open(Facing::Back, move |frame| {
        // The cameras deliver about 30 pictures a second. Decoding costs a few milliseconds: every
        // fourth picture (7 times a second) is plenty for a steady hand; every second is shown.
        let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if n.is_multiple_of(4)
            && let Some(code) = frame.qr_codes().into_iter().next()
        {
            let _ = tx.send(Event::Code(code));
        }
        if n.is_multiple_of(2) {
            let _ = tx.send(Event::Preview(frame));
        }
    })?;

    let owner = Owner::new_root();
    let picture = owner.with(|| Signal::new(None::<ImageSource>));
    let finish_slot: Rc<RefCell<Option<Rc<dyn Fn(Option<String>)>>>> = Rc::default();
    let slot = finish_slot.clone();
    let dialog = crate::widgets::show_modal(None::<String>, move |finish, focus| {
        *slot.borrow_mut() = Some(finish.clone());
        let cancel_label = crate::i18n::ui("cancel").get();
        let cancel = button(cancel_label).on_click(move || finish(None)).build();
        focus.set(Some(cancel.id));
        column((
            image(move || picture.get().unwrap_or_else(blank))
                .fit(Fit::Contain)
                .style(|s| s.fill_width().height(crate::space(420.0)).max_width(520.0)),
            cancel,
        ))
        .style(|s| s.gap(crate::space(12.0)).padding(crate::space(12.0)))
        .style(crate::widgets::dialog_style)
        .build()
    });
    spawn_local(async move {
        while let Some(event) = rx.recv().await {
            match event {
                Event::Preview(frame) => picture.set(Some(frame.to_half_image())),
                Event::Code(code) => {
                    if let Some(finish) = finish_slot.borrow().clone() {
                        finish(Some(code));
                    }
                    break;
                }
            }
        }
    });
    let result = dialog.await;
    // The camera stops here (dropping it ends the backend; the desktop has none).
    #[allow(clippy::drop_non_drop)]
    drop(camera);
    owner.dispose();
    Ok(result)
}

fn blank() -> ImageSource {
    ImageSource::from_rgba8(1, 1, vec![0, 0, 0, 255])
}
