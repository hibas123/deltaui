//! Video in the browser: a `<video>` element that is never in the page. The browser decodes
//! (every codec it has, HLS where it knows it, sound included); each new picture is drawn to a
//! canvas and read back into the [`VideoSurface`].
//!
//! The read-back costs a copy per picture (a few milliseconds at 1080p), which is why the
//! pictures are scaled to at most 1920 pixels on the long side. Cross-origin video can only be
//! read when the server sends CORS headers (the element asks with `crossorigin=anonymous`);
//! without them the browser plays it but the canvas is tainted, which ends in an error here
//! instead of a black picture.
//!
//! Playing needs a user gesture on most browsers: call [`Video::play`](super::Video::play) from
//! a click handler (a refused `play()` leaves the video paused).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use deltaui_reactive::UiSender;
use js_sys::{Function, Object, Reflect};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlVideoElement};

use super::player::{Backend, Event, Inert, VideoCaps, VideoError, VideoSource, VideoState};
use super::{VideoFrame, VideoSurface};

/// The longest side of the pictures read back.
const MAX_SIDE: u32 = 1920;

struct Shared {
    video: HtmlVideoElement,
    canvas: HtmlCanvasElement,
    context: CanvasRenderingContext2d,
    surface: VideoSurface,
    events: UiSender<Event>,
    /// The app asked to play (a refused or interrupted `play()` does not change that).
    wanted_playing: Cell<bool>,
    ready: Cell<bool>,
    live: Cell<bool>,
    ended: Cell<bool>,
    failed: Cell<bool>,
    stopped: Cell<bool>,
    size: Cell<(u32, u32)>,
    /// The position of the last picture read (the animation frame loop reads only a new one).
    last_time: Cell<f64>,
    /// A `blob:` address made for [`VideoSource::Bytes`], revoked at the end.
    blob_url: RefCell<Option<String>>,
    /// The listeners, kept alive with the element.
    listeners: RefCell<Vec<(&'static str, Closure<dyn FnMut()>)>>,
    /// The `requestVideoFrameCallback` / animation frame callback, kept alive.
    frame_callback: RefCell<Option<Closure<dyn FnMut(f64, JsValue)>>>,
}

impl Shared {
    fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn fail(&self, error: VideoError) {
        self.failed.set(true);
        self.send(Event::State(VideoState::Error(error)));
    }

    /// The end of the buffered range around the position.
    fn buffered_to(&self) -> Duration {
        let at = self.video.current_time();
        let ranges = self.video.buffered();
        let mut best = at;
        for i in 0..ranges.length() {
            if let (Ok(start), Ok(end)) = (ranges.start(i), ranges.end(i))
                && start <= at + 0.1
                && end >= best
            {
                best = end;
            }
        }
        seconds(best)
    }

    fn position(&self) {
        self.send(Event::Position(seconds(self.video.current_time())));
        self.send(Event::Buffered(self.buffered_to()));
    }

    fn metadata(&self) {
        let (w, h) = (self.video.video_width(), self.video.video_height());
        if w > 0 && h > 0 {
            self.size.set((w, h));
            self.send(Event::Size(w, h));
        }
        let duration = self.video.duration();
        // A live stream has an infinite duration.
        let live = duration.is_infinite();
        self.live.set(live);
        self.send(Event::Live(live));
        self.send(Event::Duration(
            (duration.is_finite() && duration >= 0.0).then(|| seconds(duration)),
        ));
        let seekable = self.video.seekable().length() > 0;
        self.send(Event::Caps(VideoCaps {
            seekable,
            // The page can't tell whether a track has sound; the volume works either way.
            has_audio: true,
            rate_control: seekable && !live,
        }));
        if !self.ready.get() {
            self.ready.set(true);
            self.send(Event::State(
                if self.wanted_playing.get() && !self.video.paused() {
                    VideoState::Playing
                } else {
                    VideoState::Paused
                },
            ));
        }
    }

    /// Reads the current picture into the surface.
    fn capture(&self) {
        if self.stopped.get() || self.failed.get() {
            return;
        }
        let (mut w, mut h) = (self.video.video_width(), self.video.video_height());
        if w == 0 || h == 0 || self.video.ready_state() < 2 {
            return;
        }
        let long = w.max(h);
        if long > MAX_SIDE {
            let scale = f64::from(MAX_SIDE) / f64::from(long);
            w = ((f64::from(w) * scale).round() as u32).max(1);
            h = ((f64::from(h) * scale).round() as u32).max(1);
        }
        if self.canvas.width() != w || self.canvas.height() != h {
            self.canvas.set_width(w);
            self.canvas.set_height(h);
        }
        if self
            .context
            .draw_image_with_html_video_element_and_dw_and_dh(
                &self.video,
                0.0,
                0.0,
                f64::from(w),
                f64::from(h),
            )
            .is_err()
        {
            return;
        }
        match self
            .context
            .get_image_data(0.0, 0.0, f64::from(w), f64::from(h))
        {
            Ok(data) => {
                let frame = VideoFrame {
                    width: w,
                    height: h,
                    rgba: data.data().0,
                };
                if self.surface.push_frame(frame) && self.size.get() != (w, h) {
                    self.size.set((w, h));
                    self.send(Event::Size(w, h));
                }
            }
            Err(_) => {
                // A tainted canvas: the picture plays (with sound) but can't be read.
                self.fail(VideoError::Failed(
                    "the browser does not let the page read this video (a server on another \
                     origin must send CORS headers)"
                        .into(),
                ));
                self.stopped.set(true);
            }
        }
    }
}

fn seconds(s: f64) -> Duration {
    if s.is_finite() && s > 0.0 {
        Duration::from_secs_f64(s)
    } else {
        Duration::ZERO
    }
}

pub(super) struct Handle(Rc<Shared>);

pub(super) fn open(
    source: VideoSource,
    surface: &VideoSurface,
    events: UiSender<Event>,
) -> Box<dyn Backend> {
    match create(source, surface, &events) {
        Ok(handle) => Box::new(handle),
        Err(error) => {
            let _ = events.send(Event::State(VideoState::Error(error)));
            Box::new(Inert)
        }
    }
}

fn create(
    source: VideoSource,
    surface: &VideoSurface,
    events: &UiSender<Event>,
) -> Result<Handle, VideoError> {
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or(VideoError::Unsupported)?;
    let make = |tag: &str| {
        document
            .create_element(tag)
            .map_err(|_| VideoError::Unsupported)
    };
    let video: HtmlVideoElement = make("video")?.unchecked_into();
    let canvas: HtmlCanvasElement = make("canvas")?.unchecked_into();
    let options = Object::new();
    let _ = Reflect::set(&options, &"willReadFrequently".into(), &true.into());
    let context: CanvasRenderingContext2d = canvas
        .get_context_with_context_options("2d", &options)
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into().ok())
        .ok_or(VideoError::Unsupported)?;
    let _ = video.set_attribute("playsinline", "");
    video.set_preload("auto");

    let mut blob_url = None;
    let address = match source {
        VideoSource::Url { url, headers: _ } => {
            // Needed to read the pictures back; a server without CORS makes this a failed load.
            video.set_cross_origin(Some("anonymous"));
            url
        }
        VideoSource::Bytes(bytes) => {
            let array = js_sys::Uint8Array::from(&bytes[..]);
            let parts = js_sys::Array::of1(&array);
            let blob = web_sys::Blob::new_with_u8_array_sequence(&parts)
                .map_err(|e| VideoError::Failed(format!("{e:?}")))?;
            let url = web_sys::Url::create_object_url_with_blob(&blob)
                .map_err(|e| VideoError::Failed(format!("{e:?}")))?;
            blob_url = Some(url.clone());
            url
        }
        // A browser has no files to open by path: the app reads them (a file picker) into bytes.
        VideoSource::File(_) | VideoSource::Frames(_) | VideoSource::TestPattern(_) => {
            return Err(VideoError::Unsupported);
        }
    };

    let shared = Rc::new(Shared {
        video: video.clone(),
        canvas,
        context,
        surface: surface.clone(),
        events: events.clone(),
        wanted_playing: Cell::new(false),
        ready: Cell::new(false),
        live: Cell::new(false),
        ended: Cell::new(false),
        failed: Cell::new(false),
        stopped: Cell::new(false),
        size: Cell::new((0, 0)),
        last_time: Cell::new(-1.0),
        blob_url: RefCell::new(blob_url),
        listeners: RefCell::new(Vec::new()),
        frame_callback: RefCell::new(None),
    });

    let listen = |name: &'static str, f: Box<dyn FnMut()>| {
        let closure = Closure::wrap(f);
        let _ = video.add_event_listener_with_callback(name, closure.as_ref().unchecked_ref());
        shared.listeners.borrow_mut().push((name, closure));
    };
    // Weak: the listeners live in `shared` themselves.
    let weak = |shared: &Rc<Shared>| Rc::downgrade(shared);
    macro_rules! on {
        ($name:literal, |$s:ident| $body:expr) => {{
            let w = weak(&shared);
            listen(
                $name,
                Box::new(move || {
                    if let Some($s) = w.upgrade() {
                        $body
                    }
                }),
            );
        }};
    }
    on!("loadedmetadata", |s| s.metadata());
    on!("durationchange", |s| {
        if s.ready.get() {
            s.metadata();
        }
    });
    // The first picture, and the one after each seek.
    on!("loadeddata", |s| s.capture());
    on!("seeked", |s| {
        s.ended.set(false);
        s.capture();
        s.position();
    });
    on!("timeupdate", |s| s.position());
    on!("progress", |s| s.send(Event::Buffered(s.buffered_to())));
    on!("playing", |s| {
        s.ended.set(false);
        s.send(Event::State(VideoState::Playing));
    });
    on!("waiting", |s| {
        if s.wanted_playing.get() && !s.video.paused() {
            s.send(Event::State(VideoState::Buffering));
        }
    });
    on!("pause", |s| {
        if s.ready.get() && !s.video.ended() {
            s.send(Event::State(VideoState::Paused));
        }
    });
    on!("ended", |s| {
        s.ended.set(true);
        s.wanted_playing.set(false);
        s.position();
        s.send(Event::State(VideoState::Ended));
    });
    on!("error", |s| {
        let why = s
            .video
            .error()
            .map(|e| {
                let message = e.message();
                if message.is_empty() {
                    format!("media error {}", e.code())
                } else {
                    message
                }
            })
            .unwrap_or_else(|| "the video could not be loaded".into());
        s.fail(VideoError::Failed(why));
    });

    start_frame_loop(&shared);
    video.set_src(&address);
    video.load();
    Ok(Handle(shared))
}

/// Calls `capture` for every picture the browser shows: `requestVideoFrameCallback` where there
/// is one (it also fires for the picture after a seek), the animation frame loop otherwise.
fn start_frame_loop(shared: &Rc<Shared>) {
    let has_rvfc =
        Reflect::has(&shared.video, &"requestVideoFrameCallback".into()).unwrap_or(false);
    let weak = Rc::downgrade(shared);
    let callback: Closure<dyn FnMut(f64, JsValue)> =
        Closure::new(move |_now: f64, _meta: JsValue| {
            let Some(s) = weak.upgrade() else { return };
            if s.stopped.get() {
                return;
            }
            // Without rVFC the loop runs every animation frame: only a new position is a new picture.
            let at = s.video.current_time();
            if has_rvfc || at != s.last_time.get() {
                s.last_time.set(at);
                s.capture();
            }
            if let Some(cb) = s.frame_callback.borrow().as_ref() {
                schedule(&s, cb, has_rvfc);
            }
        });
    *shared.frame_callback.borrow_mut() = Some(callback);
    if let Some(cb) = shared.frame_callback.borrow().as_ref() {
        schedule(shared, cb, has_rvfc);
    }
}

fn schedule(shared: &Shared, callback: &Closure<dyn FnMut(f64, JsValue)>, has_rvfc: bool) {
    let function: &Function = callback.as_ref().unchecked_ref();
    if has_rvfc {
        if let Ok(request) = Reflect::get(&shared.video, &"requestVideoFrameCallback".into())
            && let Some(request) = request.dyn_ref::<Function>()
        {
            let _ = request.call1(&shared.video, function);
        }
    } else if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(function);
    }
}

impl Backend for Handle {
    fn play(&mut self) {
        let s = &self.0;
        s.wanted_playing.set(true);
        if s.failed.get() {
            return;
        }
        if let Ok(promise) = s.video.play() {
            // A refused play (no user gesture yet) leaves the video paused.
            let weak = Rc::downgrade(&self.0);
            wasm_bindgen_futures::spawn_local(async move {
                if wasm_bindgen_futures::JsFuture::from(promise).await.is_err()
                    && let Some(s) = weak.upgrade()
                {
                    s.wanted_playing.set(false);
                    web_sys::console::warn_1(
                        &"deltaui video: the browser did not allow playing (call play from a click)"
                            .into(),
                    );
                    if s.ready.get() {
                        s.send(Event::State(VideoState::Paused));
                    }
                }
            });
        }
    }

    fn pause(&mut self) {
        self.0.wanted_playing.set(false);
        let _ = self.0.video.pause();
    }

    fn seek(&mut self, to: Duration) {
        self.0.video.set_current_time(to.as_secs_f64());
    }

    fn seek_to_live(&mut self) {
        let ranges = self.0.video.seekable();
        let n = ranges.length();
        if n > 0
            && let Ok(end) = ranges.end(n - 1)
        {
            self.0.video.set_current_time(end);
        }
    }

    fn set_volume(&mut self, volume: f32) {
        self.0.video.set_volume(f64::from(volume));
    }

    fn set_rate(&mut self, rate: f32) {
        self.0.video.set_playback_rate(f64::from(rate));
    }

    fn set_looping(&mut self, looping: bool) {
        self.0.video.set_loop(looping);
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let s = &self.0;
        s.stopped.set(true);
        let _ = s.video.pause();
        for (name, closure) in s.listeners.borrow_mut().drain(..) {
            let _ = s
                .video
                .remove_event_listener_with_callback(name, closure.as_ref().unchecked_ref());
        }
        s.frame_callback.borrow_mut().take();
        // Lets the browser drop the connection and the decoder.
        s.video.remove_attribute("src").ok();
        s.video.load();
        if let Some(url) = s.blob_url.borrow_mut().take() {
            let _ = web_sys::Url::revoke_object_url(&url);
        }
    }
}
