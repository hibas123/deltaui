//! [`Video`]: the player handle the app holds, and what its backends report.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use deltaui_reactive::{Signal, TaskHandle, UiSender, spawn_local, ui_channel};

use super::VideoSurface;
use super::test_pattern::TestPattern;

/// What a [`Video`] plays.
#[derive(Clone, Debug)]
pub enum VideoSource {
    /// A network address: a file over HTTP(S), or a stream (HLS, DASH, RTSP) where the
    /// platform's player knows it. `headers` go with every request (authorization, user agent).
    Url {
        /// The address.
        url: String,
        /// Request headers.
        headers: Vec<(String, String)>,
    },
    /// A file on disk.
    File(PathBuf),
    /// A whole file in memory.
    Bytes(Arc<[u8]>),
    /// Pictures the app decodes and pushes itself. There is no player behind this: no sound, no
    /// clock, nothing to seek; [`Video::state`] is `Playing` and the controls do nothing.
    Frames(VideoSurface),
    /// A generated picture with a moving bar. It plays on every platform without a decoder, so
    /// it is what the tests and the examples of the controls use.
    TestPattern(TestPattern),
}

impl VideoSource {
    /// A network address without request headers.
    pub fn url(url: impl Into<String>) -> Self {
        Self::Url {
            url: url.into(),
            headers: Vec::new(),
        }
    }

    /// A file on disk.
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::File(path.into())
    }

    /// A whole file in memory.
    pub fn bytes(bytes: impl Into<Arc<[u8]>>) -> Self {
        Self::Bytes(bytes.into())
    }

    /// Adds a request header (only a [`Url`](Self::Url) has them).
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        if let Self::Url { headers, .. } = &mut self {
            headers.push((name.into(), value.into()));
        }
        self
    }
}

/// Why a video does not play.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoError {
    /// This platform has no player for this kind of source (yet).
    Unsupported,
    /// The source could not be opened (no such file, no connection, a format the player does
    /// not know).
    Failed(String),
}

impl std::fmt::Display for VideoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VideoError::Unsupported => f.write_str("This video can't be played on this platform"),
            VideoError::Failed(why) => write!(f, "Video error: {why}"),
        }
    }
}

impl std::error::Error for VideoError {}

/// Where a [`Video`] is in its life.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum VideoState {
    /// Opening the source: the size and duration are not known yet.
    #[default]
    Opening,
    /// Stopped for want of data (a slow network, or after a seek); it goes on by itself.
    Buffering,
    /// Playing.
    Playing,
    /// Paused: by [`Video::pause`], or because nothing asked to play yet.
    Paused,
    /// Reached the end (and does not loop). [`Video::play`] starts over.
    Ended,
    /// Does not play.
    Error(VideoError),
}

/// What the source can do; the controls hide what it can't.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct VideoCaps {
    /// [`Video::seek`] works. A live stream often can't (or only inside a window of recent
    /// minutes), a file can.
    pub seekable: bool,
    /// The source has sound, so [`Video::set_volume`] does something.
    pub has_audio: bool,
    /// [`Video::set_rate`] works.
    pub rate_control: bool,
}

/// What a backend tells the UI. Sent from any thread; applied to the signals in order.
#[derive(Clone, Debug)]
pub(crate) enum Event {
    State(VideoState),
    Position(Duration),
    Duration(Option<Duration>),
    /// How far ahead the data is loaded, as a position.
    Buffered(Duration),
    Size(u32, u32),
    Caps(VideoCaps),
    Live(bool),
}

/// The commands a platform player takes. Called on the UI thread; the player answers with
/// [`Event`]s and pushes its pictures into the [`VideoSurface`].
pub(crate) trait Backend {
    fn play(&mut self);
    fn pause(&mut self);
    fn seek(&mut self, to: Duration);
    fn seek_to_live(&mut self);
    fn set_volume(&mut self, volume: f32);
    fn set_rate(&mut self, rate: f32);
    fn set_looping(&mut self, looping: bool);
}

/// A backend that does nothing: for sources without a player.
pub(super) struct Inert;

impl Backend for Inert {
    fn play(&mut self) {}
    fn pause(&mut self) {}
    fn seek(&mut self, _: Duration) {}
    fn seek_to_live(&mut self) {}
    fn set_volume(&mut self, _: f32) {}
    fn set_rate(&mut self, _: f32) {}
    fn set_looping(&mut self, _: bool) {}
}

/// Starts the player for `source`.
fn open_backend(
    source: VideoSource,
    surface: &VideoSurface,
    events: UiSender<Event>,
) -> Box<dyn Backend> {
    match source {
        VideoSource::Frames(_) => {
            let _ = events.send(Event::State(VideoState::Playing));
            Box::new(Inert)
        }
        VideoSource::TestPattern(pattern) => super::test_pattern::open(pattern, surface, events),
        // The platform players come here, one by one.
        #[cfg(all(target_os = "linux", not(target_os = "android")))]
        source @ (VideoSource::Url { .. } | VideoSource::File(_) | VideoSource::Bytes(_)) => {
            super::linux::open(source, surface, events)
        }
        #[cfg(target_os = "windows")]
        source @ (VideoSource::Url { .. } | VideoSource::File(_) | VideoSource::Bytes(_)) => {
            super::windows::open(source, surface, events)
        }
        #[cfg(target_os = "android")]
        source @ (VideoSource::Url { .. } | VideoSource::File(_) | VideoSource::Bytes(_)) => {
            super::android::open(source, surface, events)
        }
        #[cfg(target_arch = "wasm32")]
        source @ (VideoSource::Url { .. } | VideoSource::File(_) | VideoSource::Bytes(_)) => {
            super::web::open(source, surface, events)
        }
        #[cfg(not(any(
            all(target_os = "linux", not(target_os = "android")),
            target_arch = "wasm32",
            target_os = "android",
            target_os = "windows"
        )))]
        VideoSource::Url { .. } | VideoSource::File(_) | VideoSource::Bytes(_) => {
            let _ = events.send(Event::State(VideoState::Error(VideoError::Unsupported)));
            Box::new(Inert)
        }
    }
}

/// A video: what it plays, whether it is playing, where it is. Cloning shares it.
///
/// Open it where a component is being built (it owns signals and a task, which end with the
/// component), start it with [`play`](Self::play) and show it with [`video`](super::video()):
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// use deltaui::video::{Video, VideoSource, video};
/// let movie = Video::open(VideoSource::url("https://example.com/clip.mp4"));
/// movie.play();
/// column((
///     video(&movie).fit(Fit::Contain).style(|s| s.fill_width().aspect_ratio(16.0 / 9.0)),
///     button("Play/pause").on_click({ let movie = movie.clone(); move || movie.toggle() }),
///     text(move || format!("{:?}", movie.position().get())),
/// ))
/// # }; }
/// ```
///
/// The state is in signals (read them in views and effects). The commands are asks: the source
/// decides whether and when they take effect, and the signals tell what happened. When the last
/// clone is dropped the player stops.
#[derive(Clone)]
pub struct Video {
    inner: Rc<Inner>,
}

/// One way to get the same video: a picture size or bit rate the viewer can pick, such as
/// "1080p" and "480p". The source of each is a whole video of its own (another file or URL).
#[derive(Clone, Debug)]
pub struct VideoQuality {
    /// What the viewer reads, such as "1080p".
    pub label: String,
    /// Where this quality comes from.
    pub source: VideoSource,
}

impl VideoQuality {
    /// A quality called `label` that plays `source`.
    pub fn new(label: impl Into<String>, source: VideoSource) -> Self {
        Self {
            label: label.into(),
            source,
        }
    }
}

struct Inner {
    surface: VideoSurface,
    state: Signal<VideoState>,
    position: Signal<Duration>,
    duration: Signal<Option<Duration>>,
    buffered: Signal<Duration>,
    size: Signal<Option<(u32, u32)>>,
    volume: Signal<f32>,
    rate: Signal<f32>,
    looping: Signal<bool>,
    caps: Signal<VideoCaps>,
    live: Signal<bool>,
    backend: RefCell<Box<dyn Backend>>,
    /// Applies the backend's events; replaced together with the backend.
    pump: RefCell<Option<TaskHandle>>,
    qualities: Vec<VideoQuality>,
    quality: Signal<usize>,
    /// The component the video was opened in: the tasks of a new player belong to it, also when
    /// the switch comes from an event handler.
    owner: Option<deltaui_reactive::Owner>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(pump) = self.pump.get_mut().take() {
            pump.abort();
        }
    }
}

/// What a new player takes over from the one it replaces (a quality switch).
struct Resume {
    position: Duration,
    playing: bool,
}

impl Video {
    /// Opens `source`. It starts paused; call [`play`](Self::play). A source that can't be
    /// played ends in [`VideoState::Error`], not here.
    pub fn open(source: VideoSource) -> Self {
        Self::create(source, Vec::new())
    }

    /// Opens a video that exists in several qualities, the first of them to start with (put the
    /// one to start with first). The viewer's choice is [`set_quality`](Self::set_quality); the
    /// new source takes over where the old one was, playing or paused, with the same volume,
    /// speed and looping. An empty list ends in [`VideoState::Error`].
    pub fn open_qualities(qualities: Vec<VideoQuality>) -> Self {
        match qualities.first() {
            Some(first) => Self::create(first.source.clone(), qualities),
            None => {
                let video = Self::create(VideoSource::TestPattern(TestPattern::live()), Vec::new());
                video.inner.state.set(VideoState::Error(VideoError::Failed(
                    "no quality to play".into(),
                )));
                *video.inner.backend.borrow_mut() = Box::new(Inert);
                if let Some(pump) = video.inner.pump.borrow_mut().take() {
                    pump.abort();
                }
                video
            }
        }
    }

    fn create(source: VideoSource, qualities: Vec<VideoQuality>) -> Self {
        let surface = match &source {
            VideoSource::Frames(surface) => surface.clone(),
            _ => VideoSurface::new(),
        };
        let video = Self {
            inner: Rc::new(Inner {
                state: Signal::new(VideoState::Opening),
                position: Signal::new(Duration::ZERO),
                duration: Signal::new(None),
                buffered: Signal::new(Duration::ZERO),
                size: Signal::new(surface.size()),
                volume: Signal::new(1.0),
                rate: Signal::new(1.0),
                looping: Signal::new(false),
                caps: Signal::new(VideoCaps::default()),
                live: Signal::new(false),
                backend: RefCell::new(Box::new(Inert)),
                pump: RefCell::new(None),
                qualities,
                quality: Signal::new(0),
                owner: deltaui_reactive::Owner::current(),
                surface,
            }),
        };
        video.start(source, None);
        video
    }

    /// Starts a player for `source`, replacing the one there is. With `resume` the new player
    /// is brought to where the old one was as soon as it is open.
    fn start(&self, source: VideoSource, mut resume: Option<Resume>) {
        let (tx, mut rx) = ui_channel::<Event>();
        let weak = Rc::downgrade(&self.inner);
        let i = &self.inner;
        let (state, position, duration, buffered, size, caps, live) = (
            i.state, i.position, i.duration, i.buffered, i.size, i.caps, i.live,
        );
        let pump = spawn_local(async move {
            while let Some(event) = rx.recv().await {
                match event {
                    Event::State(s) => {
                        let open = matches!(
                            s,
                            VideoState::Playing | VideoState::Paused | VideoState::Ended
                        );
                        if open && let Some(r) = resume.take() {
                            if let Some(inner) = weak.upgrade() {
                                let mut backend = inner.backend.borrow_mut();
                                backend.set_volume(inner.volume.get_untracked());
                                backend.set_looping(inner.looping.get_untracked());
                                let caps = inner.caps.get_untracked();
                                if caps.rate_control {
                                    backend.set_rate(inner.rate.get_untracked());
                                }
                                if caps.seekable && r.position > Duration::ZERO {
                                    backend.seek(r.position);
                                }
                                if r.playing {
                                    backend.play();
                                }
                            }
                            if r.playing && s == VideoState::Paused {
                                // Playing follows: no flash of "paused" in between.
                                continue;
                            }
                        }
                        state.set_if_changed(s);
                    }
                    Event::Position(p) => position.set_if_changed(p),
                    Event::Duration(d) => duration.set_if_changed(d),
                    Event::Buffered(b) => buffered.set_if_changed(b),
                    Event::Size(w, h) => size.set_if_changed(Some((w, h))),
                    Event::Caps(c) => caps.set_if_changed(c),
                    Event::Live(l) => live.set_if_changed(l),
                }
            }
        });
        // The old pump stops first, so nothing the old player still says reaches the signals.
        if let Some(old) = self.inner.pump.borrow_mut().replace(pump) {
            old.abort();
        }
        let backend = open_backend(source, &self.inner.surface, tx);
        *self.inner.backend.borrow_mut() = backend;
    }

    /// The qualities given to [`open_qualities`](Self::open_qualities); empty for a video opened
    /// with [`open`](Self::open).
    pub fn qualities(&self) -> &[VideoQuality] {
        &self.inner.qualities
    }

    /// The index in [`qualities`](Self::qualities) that plays now.
    pub fn quality(&self) -> Signal<usize> {
        self.inner.quality
    }

    /// Switches to quality `index` of [`qualities`](Self::qualities). It takes over where the
    /// current one is (position, playing or paused, volume, speed, looping); the last picture
    /// stays up and the state is `Buffering` until the new source is open. Does nothing for an
    /// unknown index or the quality that plays already.
    pub fn set_quality(&self, index: usize) {
        let Some(quality) = self.inner.qualities.get(index) else {
            return;
        };
        if index == self.inner.quality.get_untracked() {
            return;
        }
        let (position, playing) = match self.inner.state.get_untracked() {
            VideoState::Playing | VideoState::Buffering => {
                (self.inner.position.get_untracked(), true)
            }
            VideoState::Ended => (Duration::ZERO, false),
            _ => (self.inner.position.get_untracked(), false),
        };
        self.inner.quality.set(index);
        self.inner.state.set_if_changed(VideoState::Buffering);
        let source = quality.source.clone();
        let resume = Some(Resume { position, playing });
        match self.inner.owner {
            Some(owner) if !owner.is_disposed() => {
                deltaui_reactive::run_handler(owner, || self.start(source, resume));
            }
            _ => self.start(source, resume),
        }
    }

    /// Asks the video to play (to start over when it has ended).
    pub fn play(&self) {
        self.inner.backend.borrow_mut().play();
    }

    /// Asks the video to pause.
    pub fn pause(&self) {
        self.inner.backend.borrow_mut().pause();
    }

    /// Plays a paused video, pauses a playing one.
    pub fn toggle(&self) {
        match self.inner.state.get_untracked() {
            VideoState::Playing | VideoState::Buffering => self.pause(),
            _ => self.play(),
        }
    }

    /// Jumps to `to` (clamped to the duration, when it is known). Does nothing when the source
    /// is not [`seekable`](VideoCaps::seekable). [`position`](Self::position) follows when the
    /// player got there.
    pub fn seek(&self, to: Duration) {
        if !self.inner.caps.get_untracked().seekable {
            return;
        }
        let to = match self.inner.duration.get_untracked() {
            Some(d) => to.min(d),
            None => to,
        };
        self.inner.backend.borrow_mut().seek(to);
    }

    /// Jumps to the live edge of a live stream.
    pub fn seek_to_live(&self) {
        if self.inner.live.get_untracked() {
            self.inner.backend.borrow_mut().seek_to_live();
        }
    }

    /// Sets the volume, 0.0 (silent) to 1.0 (the source's own); other values are clamped.
    pub fn set_volume(&self, volume: f32) {
        let volume = if volume.is_nan() {
            1.0
        } else {
            volume.clamp(0.0, 1.0)
        };
        self.inner.volume.set_if_changed(volume);
        self.inner.backend.borrow_mut().set_volume(volume);
    }

    /// Sets the playback speed (1.0 is normal), clamped to 0.25 to 4.0. Does nothing when the
    /// source has no [`rate_control`](VideoCaps::rate_control).
    pub fn set_rate(&self, rate: f32) {
        if !self.inner.caps.get_untracked().rate_control {
            return;
        }
        let rate = if rate.is_nan() {
            1.0
        } else {
            rate.clamp(0.25, 4.0)
        };
        self.inner.rate.set_if_changed(rate);
        self.inner.backend.borrow_mut().set_rate(rate);
    }

    /// Starts over at the end instead of stopping.
    pub fn set_looping(&self, looping: bool) {
        self.inner.looping.set_if_changed(looping);
        self.inner.backend.borrow_mut().set_looping(looping);
    }

    /// The pictures; [`video`](super::video()) draws them.
    pub fn surface(&self) -> &VideoSurface {
        &self.inner.surface
    }

    /// Where the video is in its life. A signal: read it in views and effects.
    pub fn state(&self) -> Signal<VideoState> {
        self.inner.state
    }

    /// The playback position. Read it; the video writes it.
    pub fn position(&self) -> Signal<Duration> {
        self.inner.position
    }

    /// The length, once known; `None` for a live stream.
    pub fn duration(&self) -> Signal<Option<Duration>> {
        self.inner.duration
    }

    /// How far ahead of the position the data is loaded, as a position (a file on disk: its
    /// whole length). For the lighter part of a seek bar.
    pub fn buffered(&self) -> Signal<Duration> {
        self.inner.buffered
    }

    /// The size of the pictures in pixels, once known.
    pub fn size(&self) -> Signal<Option<(u32, u32)>> {
        self.inner.size
    }

    /// The volume set with [`set_volume`](Self::set_volume).
    pub fn volume(&self) -> Signal<f32> {
        self.inner.volume
    }

    /// The speed set with [`set_rate`](Self::set_rate).
    pub fn rate(&self) -> Signal<f32> {
        self.inner.rate
    }

    /// Whether it starts over at the end.
    pub fn looping(&self) -> Signal<bool> {
        self.inner.looping
    }

    /// What the source can do; known once it is open.
    pub fn caps(&self) -> Signal<VideoCaps> {
        self.inner.caps
    }

    /// Whether this is a live stream (no duration, seeking limited or none).
    pub fn is_live(&self) -> Signal<bool> {
        self.inner.live
    }
}

impl From<&Video> for VideoSurface {
    fn from(video: &Video) -> Self {
        video.inner.surface.clone()
    }
}

impl From<Video> for VideoSurface {
    fn from(video: Video) -> Self {
        video.inner.surface.clone()
    }
}

impl std::fmt::Debug for Video {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Video({:?} at {:?})",
            self.inner.state.get_untracked(),
            self.inner.position.get_untracked()
        )
    }
}
