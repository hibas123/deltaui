//! Video playback (feature `video`).
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! use deltaui::video::{Video, VideoSource, video};
//! let movie = Video::open(VideoSource::file("clip.mp4"));
//! movie.play();
//! video(&movie).style(|s| s.fill_width().aspect_ratio(16.0 / 9.0))
//! # }; }
//! ```
//!
//! A [`Video`] is the player: commands (play, pause, seek, volume, speed, loop) and signals
//! (state, position, duration, how much is loaded, size, what the source can do). The
//! [`video`](video()) view draws its pictures, which live in a [`VideoSurface`].
//!
//! # The player widget
//!
//! [`video_player`] is a finished player around a [`Video`]: a play button in the middle, a bar
//! with play/pause, skip back and forward, the time, a seek bar, a settings menu (speed, quality,
//! loop) and full screen; a live badge for live streams. It hides its controls while playing.
//! Gestures: a double tap on the left or right third skips (repeated taps add up), press and
//! hold plays at double speed, a sideways drag seeks, a tap shows or hides the controls; keys
//! (space or `k`, `j`/`l`, arrows, digits, `m`, `f`, `<`, `>`) work while the pointer is over it.
//!
//! The app decides what is there with [`Features`], a set of flags: `Features::ALL` (the
//! default), `MINIMAL`, `NONE`, or any combination.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! use deltaui::video::{Features, Video, VideoQuality, VideoSource, video_player};
//! let movie = Video::open_qualities(vec![
//!     VideoQuality::new("1080p", VideoSource::url("https://example.com/1080.mp4")),
//!     VideoQuality::new("480p", VideoSource::url("https://example.com/480.mp4")),
//! ]);
//! video_player(&movie)
//!     .title("Trailer")
//!     .features(Features::ALL - Features::FULLSCREEN - Features::HOLD_SPEED)
//! # }; }
//! ```
//!
//! Quality is a choice between sources the app offers (usually the same video in several
//! sizes); switching keeps the position, the play state, the volume and the speed. Streams'
//! own adaptive tracks (HLS renditions) are not offered yet.
//!
//! Sources are [`VideoSource`]s: a file, bytes, a URL (a file or a live stream), pictures the
//! app pushes itself ([`VideoSource::Frames`]), and a generated [`TestPattern`].
//!
//! | Platform | Player | Notes |
//! |---|---|---|
//! | Linux | GStreamer (`playbin3`), loaded at run time | Nothing to link at build time. Without GStreamer a video ends in [`VideoError::Unsupported`]. What plays depends on the installed plugins. Sound goes to PipeWire, PulseAudio or ALSA. URLs take request headers (HTTP) and HLS, DASH and RTSP where the plugins are there. `Bytes` are written to a temporary file for the time of playback. |
//! | Web | a `<video>` element | The browser decodes. Pictures are read back through a canvas (at most 1920 px on the long side; other platforms 3840 px, see [`MAX_VIDEO_SIDE`]), so a cross-origin URL needs CORS headers. Request headers are not possible. `File` is not available: read the file into `Bytes`. Start playing from a click. |
//! | Android | the framework's `MediaPlayer` (no AndroidX) into an `ImageReader` | `DeltauiVideo.java` ships with deltaui's Java part. Files (absolute paths), `Bytes` (through a file in the app's cache), HTTP(S) and HLS, RTSP, request headers; not DASH. Pictures arrive as YUV and are converted on the CPU. Rotation metadata is not applied. An app with R8 needs deltaui's proguard rules. |
//! | Windows | Media Foundation's media engine (`IMFMediaEngine`, frame-server mode) | Decodes, plays sound and keeps it in step; pictures go through a Direct3D 11 texture into the surface (at most 3840 px, 4K, on the long side). Files, `Bytes` (the container is guessed from the first bytes), URLs; what plays is what Windows has codecs for (H.264 and AAC always; WebM, HEVC and the like need the codec extensions). No request headers; `has_audio` is always `true`. Tried under Wine only. |
//! | macOS, iOS | none yet | files, bytes and URLs end in [`VideoError::Unsupported`] |
//! | all | [`TestPattern`] and [`VideoSource::Frames`] | no decoder needed |
//!
//! Every picture is copied to the GPU as RGBA (the zero-copy paths of the platforms are not
//! used yet), which is fine up to 1080p and costs more above it.

#[cfg(target_os = "android")]
mod android;
mod features;
#[cfg(all(target_os = "linux", not(target_os = "android")))]
mod linux;
mod player;
mod seekbar;
mod surface;
mod test_pattern;
mod ui;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(any(target_os = "android", test))]
mod yuv;

pub use features::Features;
pub use player::{Video, VideoCaps, VideoError, VideoQuality, VideoSource, VideoState};
pub use surface::{MAX_VIDEO_SIDE, VideoFrame, VideoSurface};
pub use test_pattern::TestPattern;
pub use ui::{VideoPlayer, video_player};

pub(crate) use surface::stream_of;

use deltaui_reactive::{Signal, spawn_local};

use crate::ImageSource;

/// The view of a video: its latest picture, fitted into the box like an [`image`](crate::image())
/// (so [`fit`](crate::ImageView::fit), [`alt`](crate::ImageView::alt) and the style work the
/// same). Without a size in the style it is as large as the pictures. Takes a [`Video`] or a
/// [`VideoSurface`].
pub fn video(source: impl Into<VideoSurface>) -> crate::ImageView {
    let surface = source.into();
    let tick = Signal::new(0u64);
    let mut changes = surface.subscribe();
    // Ends with the component, and with it the subscription.
    spawn_local(async move {
        while changes.next().await.is_some() {
            tick.update(|t| *t += 1);
        }
    });
    crate::image(move || {
        tick.get();
        surface.image().unwrap_or_else(nothing)
    })
}

/// What the view shows before the first picture: a transparent pixel.
fn nothing() -> ImageSource {
    ImageSource::from_rgba8(1, 1, vec![0, 0, 0, 0])
}
