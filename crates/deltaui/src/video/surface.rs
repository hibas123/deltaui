//! [`VideoSurface`]: the latest picture of a video, written from any thread, drawn by the
//! [`video`](super::video) view.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use deltaui_reactive::{UiReceiver, UiSender, ui_channel};
use peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

use crate::ImageSource;

/// The longest side of a picture a surface keeps: 4K UHD (3840 x 2160). Larger pictures are
/// scaled down to it when pushed.
pub const MAX_VIDEO_SIDE: u32 = 3840;

pub(super) fn frame_size(width: u32, height: u32) -> (u32, u32) {
    let long = width.max(height);
    if long <= MAX_VIDEO_SIDE {
        return (width.max(1), height.max(1));
    }
    let scale = f64::from(MAX_VIDEO_SIDE) / f64::from(long);
    let scaled = |side| ((f64::from(side) * scale).round() as u32).max(1);
    (scaled(width), scaled(height))
}

/// Scale with nearest neighbour, keeping the aspect ratio.
fn shrink(frame: VideoFrame) -> VideoFrame {
    let (w, h) = frame_size(frame.width, frame.height);
    if (w, h) == (frame.width, frame.height) {
        return frame;
    }
    let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        let sy = (u64::from(y) * u64::from(frame.height) / u64::from(h)) as usize;
        let row = &frame.rgba[sy * frame.width as usize * 4..][..frame.width as usize * 4];
        for x in 0..w {
            let sx = (u64::from(x) * u64::from(frame.width) / u64::from(w)) as usize;
            rgba.extend_from_slice(&row[sx * 4..sx * 4 + 4]);
        }
    }
    VideoFrame {
        width: w,
        height: h,
        rgba,
    }
}

/// One picture: RGBA8 (4 bytes per pixel, row by row, upright).
#[derive(Clone, Debug)]
pub struct VideoFrame {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

/// The picture a video shows now. Cloning it shares it.
///
/// The player backends write into it with [`push_frame`](Self::push_frame), from their own
/// threads; an app that decodes frames itself (a screen capture, its own protocol) does the
/// same and plays them with [`VideoSource::Frames`](super::VideoSource::Frames). The
/// [`video`](super::video) view draws the latest one. Only the newest picture is kept: a view
/// that is slower than the video skips pictures instead of falling behind.
///
/// The GPU renderer keeps one texture per surface and writes each new picture into it, instead
/// of making a texture for every picture the way [`image`](crate::image()) does.
#[derive(Clone)]
pub struct VideoSurface {
    inner: Arc<Inner>,
}

struct Inner {
    /// Tells the renderer which texture belongs to the pictures of this surface.
    stream: u64,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    latest: Option<(ImageSource, u64)>,
    frames: u64,
    subscribers: Vec<Subscriber>,
}

/// A view that wants to know about new pictures: one pending notice at most, so a slow UI does
/// not queue one per picture.
struct Subscriber {
    tx: UiSender<()>,
    pending: Arc<AtomicBool>,
}

/// What a view waits on; see [`VideoSurface::subscribe`].
pub(crate) struct Changes {
    rx: UiReceiver<()>,
    pending: Arc<AtomicBool>,
}

impl Changes {
    /// Waits for a picture newer than the last one seen. `None` when the surface is gone.
    pub(crate) async fn next(&mut self) -> Option<()> {
        let got = self.rx.recv().await;
        self.pending.store(false, Ordering::Release);
        got
    }
}

/// Blob ids of the latest picture of each surface, with the surface's stream id. One entry per
/// surface: the renderer looks a picture up here to learn that it belongs to a video.
static LATEST: Mutex<Option<HashMap<u64, u64>>> = Mutex::new(None);

/// The stream a picture (by the id of its pixel data) is the latest of, if it belongs to one.
pub(crate) fn stream_of(blob_id: u64) -> Option<u64> {
    LATEST.lock().ok()?.as_ref()?.get(&blob_id).copied()
}

fn register(blob_id: u64, stream: u64, replaces: Option<u64>) {
    if let Ok(mut map) = LATEST.lock() {
        let map = map.get_or_insert_with(HashMap::new);
        if let Some(old) = replaces {
            map.remove(&old);
        }
        map.insert(blob_id, stream);
    }
}

fn unregister(blob_id: u64) {
    if let Ok(mut map) = LATEST.lock()
        && let Some(map) = map.as_mut()
    {
        map.remove(&blob_id);
    }
}

impl Default for VideoSurface {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoSurface {
    /// An empty surface: the view draws nothing until the first picture.
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            inner: Arc::new(Inner {
                stream: NEXT.fetch_add(1, Ordering::Relaxed),
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// Shows `frame` from now on. Callable from any thread. A frame with a zero side or a
    /// wrong number of pixels is dropped; one with a side above [`MAX_VIDEO_SIDE`] (4K) is
    /// scaled down to it.
    ///
    /// Returns whether the frame was accepted.
    pub fn push_frame(&self, frame: VideoFrame) -> bool {
        let valid = frame.width > 0
            && frame.height > 0
            && (frame.width as usize)
                .checked_mul(frame.height as usize)
                .and_then(|n| n.checked_mul(4))
                == Some(frame.rgba.len());
        if !valid {
            return false;
        }
        let VideoFrame {
            width,
            height,
            rgba,
        } = shrink(frame);
        let data = ImageData {
            data: Blob::new(Arc::new(rgba)),
            format: ImageFormat::Rgba8,
            // Pictures of a video are opaque; this also spares the renderer a premultiply.
            alpha_type: ImageAlphaType::AlphaPremultiplied,
            width,
            height,
        };
        let blob_id = data.data.id();
        let image = ImageSource::from_image_data(data);
        let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let replaces = state.latest.replace((image, blob_id)).map(|(_, id)| id);
        register(blob_id, self.inner.stream, replaces);
        state.frames = state.frames.saturating_add(1);
        state.subscribers.retain(|s| {
            // A notice is already on its way: the view will pick up this picture with it.
            if s.pending.swap(true, Ordering::AcqRel) {
                return true;
            }
            s.tx.send(()).is_ok()
        });
        true
    }

    /// Removes the picture (the view draws nothing again).
    pub fn clear(&self) {
        let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, id)) = state.latest.take() {
            unregister(id);
        }
        state.subscribers.retain(|s| {
            if s.pending.swap(true, Ordering::AcqRel) {
                return true;
            }
            s.tx.send(()).is_ok()
        });
    }

    /// The latest picture, if there is one.
    pub fn image(&self) -> Option<ImageSource> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .latest
            .as_ref()
            .map(|(i, _)| i.clone())
    }

    /// The size of the latest picture.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .latest
            .as_ref()
            .map(|(i, _)| i.size())
    }

    /// How many pictures were pushed so far.
    pub fn frame_count(&self) -> u64 {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .frames
    }

    /// Notices of new pictures, for the view. Must be awaited on the UI thread.
    pub(crate) fn subscribe(&self) -> Changes {
        let (tx, rx) = ui_channel::<()>();
        let pending = Arc::new(AtomicBool::new(false));
        self.inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .subscribers
            .push(Subscriber {
                tx,
                pending: pending.clone(),
            });
        Changes { rx, pending }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Ok(state) = self.state.get_mut()
            && let Some((_, id)) = state.latest.take()
        {
            unregister(id);
        }
    }
}

impl std::fmt::Debug for VideoSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        write!(
            f,
            "VideoSurface({:?}, {} frames)",
            state.latest.as_ref().map(|(i, _)| i.size()),
            state.frames
        )
    }
}

impl From<&VideoSurface> for VideoSurface {
    fn from(surface: &VideoSurface) -> Self {
        surface.clone()
    }
}
