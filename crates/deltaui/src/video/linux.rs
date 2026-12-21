//! Video on Linux: GStreamer's `playbin3`, with an `appsink` that hands the pictures (RGBA) to
//! the [`VideoSurface`].
//!
//! GStreamer is loaded when the first video opens (`dlopen`, like a plugin), not linked: an app
//! built with the `video` feature still starts on a machine without it, and a video there ends in
//! [`VideoError::Unsupported`]. What plays depends on the installed plugins (`gst-plugins-good`,
//! `-bad`, `-libav`); sound goes to whatever `autoaudiosink` picks (PipeWire, PulseAudio, ALSA).
//!
//! One thread per video owns the pipeline: it takes commands, reads the bus and pulls the
//! pictures. Everything it learns goes to the UI as [`Event`]s.

#![allow(non_camel_case_types, clippy::missing_safety_doc)]

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use deltaui_reactive::UiSender;
use libloading::Library;

use super::player::{Backend, Event, VideoCaps, VideoError, VideoSource, VideoState};
use super::{VideoFrame, VideoSurface};

type gboolean = c_int;
type gpointer = *mut c_void;

const GST_FORMAT_TIME: c_int = 3;

const GST_STATE_NULL: c_int = 1;
const GST_STATE_PAUSED: c_int = 3;
const GST_STATE_PLAYING: c_int = 4;

const GST_STATE_CHANGE_FAILURE: c_int = 0;
const GST_STATE_CHANGE_NO_PREROLL: c_int = 3;

const GST_SEEK_FLAG_FLUSH: c_uint = 1;
const GST_SEEK_FLAG_ACCURATE: c_uint = 2;
const GST_SEEK_TYPE_NONE: c_int = 0;
const GST_SEEK_TYPE_SET: c_int = 1;

const GST_MESSAGE_EOS: c_uint = 1;
const GST_MESSAGE_ERROR: c_uint = 1 << 1;
const GST_MESSAGE_BUFFERING: c_uint = 1 << 5;
const GST_MESSAGE_DURATION_CHANGED: c_uint = 1 << 18;
const GST_MESSAGE_ASYNC_DONE: c_uint = 1 << 21;
/// `GST_MESSAGE_EXTENDED + 4`
const GST_MESSAGE_STREAM_COLLECTION: c_uint = (1 << 31) + 4;
const GST_STREAM_TYPE_AUDIO: c_uint = 1 << 1;

/// `G_TYPE_STRING`: the fundamental type 16, shifted by the two bits GLib keeps for flags.
const G_TYPE_STRING: usize = 16 << 2;

/// The start of a `GError`, which is all that is read.
#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *const c_char,
}

/// The start of a `GstMiniObject` and the type that follows it in a `GstMessage`: what
/// `GST_MESSAGE_TYPE` reads (it is a macro, there is no function for it).
#[repr(C)]
struct GstMessageHead {
    gtype: usize,
    refcount: c_int,
    lockstate: c_int,
    flags: c_uint,
    copy: usize,
    dispose: usize,
    free: usize,
    priv_uint: c_uint,
    priv_pointer: usize,
    kind: c_uint,
}

macro_rules! api {
    ($( $lib:ident = $file:literal { $( $name:ident : $ty:ty ),* $(,)? } )*) => {
        /// The GStreamer functions this uses, resolved once.
        struct Api {
            _libs: Vec<Library>,
            $( $( $name: $ty, )* )*
        }

        impl Api {
            fn load() -> Result<Api, String> {
                let mut libs = Vec::new();
                $(
                    let $lib = unsafe { Library::new($file) }
                        .map_err(|e| format!("{}: {e}", $file))?;
                )*
                let api = Api {
                    $( $(
                        $name: unsafe {
                            *$lib
                                .get::<$ty>(concat!(stringify!($name), "\0").as_bytes())
                                .map_err(|e| format!("{}: {e}", stringify!($name)))?
                        },
                    )* )*
                    _libs: {
                        $( libs.push($lib); )*
                        libs
                    },
                };
                Ok(api)
            }
        }
    };
}

api! {
    gstreamer = "libgstreamer-1.0.so.0" {
        gst_init_check: unsafe extern "C" fn(*mut c_int, *mut gpointer, *mut *mut GError) -> gboolean,
        gst_element_factory_make: unsafe extern "C" fn(*const c_char, *const c_char) -> gpointer,
        gst_element_set_state: unsafe extern "C" fn(gpointer, c_int) -> c_int,
        gst_element_get_bus: unsafe extern "C" fn(gpointer) -> gpointer,
        gst_bus_pop_filtered: unsafe extern "C" fn(gpointer, c_uint) -> gpointer,
        gst_mini_object_unref: unsafe extern "C" fn(gpointer),
        gst_object_ref: unsafe extern "C" fn(gpointer) -> gpointer,
        gst_object_unref: unsafe extern "C" fn(gpointer),
        gst_element_query_position: unsafe extern "C" fn(gpointer, c_int, *mut i64) -> gboolean,
        gst_element_query_duration: unsafe extern "C" fn(gpointer, c_int, *mut i64) -> gboolean,
        gst_element_query: unsafe extern "C" fn(gpointer, gpointer) -> gboolean,
        gst_query_new_seeking: unsafe extern "C" fn(c_int) -> gpointer,
        gst_query_parse_seeking: unsafe extern "C" fn(gpointer, *mut c_int, *mut gboolean, *mut i64, *mut i64),
        gst_query_new_buffering: unsafe extern "C" fn(c_int) -> gpointer,
        gst_query_get_n_buffering_ranges: unsafe extern "C" fn(gpointer) -> c_uint,
        gst_query_parse_nth_buffering_range: unsafe extern "C" fn(gpointer, c_uint, *mut i64, *mut i64) -> gboolean,
        gst_element_seek: unsafe extern "C" fn(gpointer, f64, c_int, c_uint, c_int, i64, c_int, i64) -> gboolean,
        gst_caps_from_string: unsafe extern "C" fn(*const c_char) -> gpointer,
        gst_sample_get_buffer: unsafe extern "C" fn(gpointer) -> gpointer,
        gst_sample_get_caps: unsafe extern "C" fn(gpointer) -> gpointer,
        gst_caps_get_structure: unsafe extern "C" fn(gpointer, c_uint) -> gpointer,
        gst_structure_get_int: unsafe extern "C" fn(gpointer, *const c_char, *mut c_int) -> gboolean,
        gst_buffer_get_size: unsafe extern "C" fn(gpointer) -> usize,
        gst_buffer_extract: unsafe extern "C" fn(gpointer, usize, gpointer, usize) -> usize,
        gst_message_parse_error: unsafe extern "C" fn(gpointer, *mut *mut GError, *mut *mut c_char),
        gst_message_parse_buffering: unsafe extern "C" fn(gpointer, *mut c_int),
        gst_message_parse_stream_collection: unsafe extern "C" fn(gpointer, *mut gpointer),
        gst_stream_collection_get_size: unsafe extern "C" fn(gpointer) -> c_uint,
        gst_stream_collection_get_stream: unsafe extern "C" fn(gpointer, c_uint) -> gpointer,
        gst_stream_get_stream_type: unsafe extern "C" fn(gpointer) -> c_uint,
        gst_structure_new_empty: unsafe extern "C" fn(*const c_char) -> gpointer,
        gst_structure_set: unsafe extern "C" fn(gpointer, *const c_char, ...),
        gst_structure_free: unsafe extern "C" fn(gpointer),
        gst_filename_to_uri: unsafe extern "C" fn(*const c_char, *mut *mut GError) -> *mut c_char,
    }
    gstapp = "libgstapp-1.0.so.0" {
        gst_app_sink_try_pull_sample: unsafe extern "C" fn(gpointer, u64) -> gpointer,
        gst_app_sink_try_pull_preroll: unsafe extern "C" fn(gpointer, u64) -> gpointer,
    }
    gobject = "libgobject-2.0.so.0" {
        g_object_set: unsafe extern "C" fn(gpointer, *const c_char, ...),
        g_signal_connect_data: unsafe extern "C" fn(gpointer, *const c_char, gpointer, gpointer, gpointer, c_uint) -> usize,
    }
    glib = "libglib-2.0.so.0" {
        g_error_free: unsafe extern "C" fn(*mut GError),
        g_free: unsafe extern "C" fn(gpointer),
    }
}

/// GStreamer, or why it is not there. Started once, for the life of the process.
fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| {
        let api = Api::load()?;
        let mut error = std::ptr::null_mut();
        if unsafe { (api.gst_init_check)(std::ptr::null_mut(), std::ptr::null_mut(), &mut error) }
            == 0
        {
            let why = take_error(&api, error);
            return Err(format!("GStreamer did not start: {why}"));
        }
        Ok(api)
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// The text of a `GError` (freeing it).
fn take_error(api: &Api, error: *mut GError) -> String {
    if error.is_null() {
        return "unknown error".into();
    }
    unsafe {
        let text = CStr::from_ptr((*error).message)
            .to_string_lossy()
            .into_owned();
        (api.g_error_free)(error);
        text
    }
}

enum Command {
    Play,
    Pause,
    Seek(Duration),
    Volume(f32),
    Rate(f32),
    Looping(bool),
    Quit,
}

struct Handle {
    commands: Sender<Command>,
}

impl Backend for Handle {
    fn play(&mut self) {
        let _ = self.commands.send(Command::Play);
    }
    fn pause(&mut self) {
        let _ = self.commands.send(Command::Pause);
    }
    fn seek(&mut self, to: Duration) {
        let _ = self.commands.send(Command::Seek(to));
    }
    fn seek_to_live(&mut self) {}
    fn set_volume(&mut self, volume: f32) {
        let _ = self.commands.send(Command::Volume(volume));
    }
    fn set_rate(&mut self, rate: f32) {
        let _ = self.commands.send(Command::Rate(rate));
    }
    fn set_looping(&mut self, looping: bool) {
        let _ = self.commands.send(Command::Looping(looping));
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // The thread stops the pipeline and cleans up on its own; the UI does not wait for it.
        let _ = self.commands.send(Command::Quit);
    }
}

pub(super) fn open(
    source: VideoSource,
    surface: &VideoSurface,
    events: UiSender<Event>,
) -> Box<dyn Backend> {
    let (commands, rx) = channel();
    let surface = surface.clone();
    let spawned = std::thread::Builder::new()
        .name("deltaui-video".into())
        .spawn({
            let events = events.clone();
            move || {
                let fail = |error: VideoError| {
                    let _ = events.send(Event::State(VideoState::Error(error)));
                };
                let api = match api() {
                    Ok(api) => api,
                    Err(why) => {
                        eprintln!("deltaui video: GStreamer is not available: {why}");
                        return fail(VideoError::Unsupported);
                    }
                };
                match Player::new(api, source, surface, events.clone(), rx) {
                    Ok(mut player) => player.run(),
                    Err(why) => fail(VideoError::Failed(why)),
                }
            }
        });
    if spawned.is_err() {
        let _ = events.send(Event::State(VideoState::Error(VideoError::Failed(
            "could not start the video thread".into(),
        ))));
    }
    Box::new(Handle { commands })
}

/// What a source needs besides its address.
struct Prepared {
    uri: CString,
    headers: Vec<(CString, CString)>,
    /// A file made for a [`VideoSource::Bytes`], removed at the end.
    temp: Option<PathBuf>,
    /// Plays from disk (the whole length is "buffered").
    local: bool,
}

fn prepare(api: &Api, source: VideoSource) -> Result<Prepared, String> {
    let c = |s: &str| CString::new(s).map_err(|_| "a NUL byte in the address".to_string());
    let file_uri = |path: &std::path::Path| -> Result<CString, String> {
        let path = std::fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = c(&path.to_string_lossy())?;
        let mut error = std::ptr::null_mut();
        let uri = unsafe { (api.gst_filename_to_uri)(name.as_ptr(), &mut error) };
        if uri.is_null() {
            return Err(take_error(api, error));
        }
        let text = unsafe { CStr::from_ptr(uri) }.to_owned();
        unsafe { (api.g_free)(uri.cast()) };
        Ok(text)
    };
    match source {
        VideoSource::Url { url, headers } => {
            if !url.contains("://") {
                return Err(format!("not an address: {url}"));
            }
            let headers = headers
                .iter()
                .map(|(n, v)| Ok((c(n)?, c(v)?)))
                .collect::<Result<Vec<_>, String>>()?;
            let local = url.starts_with("file://");
            Ok(Prepared {
                uri: c(&url)?,
                headers,
                temp: None,
                local,
            })
        }
        VideoSource::File(path) => Ok(Prepared {
            uri: file_uri(&path)?,
            headers: Vec::new(),
            temp: None,
            local: true,
        }),
        VideoSource::Bytes(bytes) => {
            static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("deltaui-video-{}-{n}.bin", std::process::id()));
            std::fs::write(&path, &bytes[..]).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(Prepared {
                uri: file_uri(&path)?,
                headers: Vec::new(),
                temp: Some(path),
                local: true,
            })
        }
        VideoSource::Frames(_) | VideoSource::TestPattern(_) => {
            Err("not a source for the player".into())
        }
    }
}

/// `source-setup` of `playbin`: puts the request headers on the HTTP source.
unsafe extern "C" fn source_setup(_playbin: gpointer, source: gpointer, data: gpointer) {
    let Some(api) = api().ok() else { return };
    let headers = unsafe { &*(data as *const Vec<(CString, CString)>) };
    unsafe {
        let structure = (api.gst_structure_new_empty)(c"extra-headers".as_ptr());
        for (name, value) in headers {
            (api.gst_structure_set)(
                structure,
                name.as_ptr(),
                G_TYPE_STRING,
                value.as_ptr(),
                std::ptr::null::<c_char>(),
            );
        }
        (api.g_object_set)(
            source,
            c"extra-headers".as_ptr(),
            structure,
            std::ptr::null::<c_char>(),
        );
        (api.gst_structure_free)(structure);
    }
}

struct Player {
    api: &'static Api,
    playbin: gpointer,
    sink: gpointer,
    bus: gpointer,
    commands: Receiver<Command>,
    events: UiSender<Event>,
    surface: VideoSurface,
    prepared: Prepared,
    /// Kept alive while `source-setup` can run.
    #[allow(clippy::box_collection)]
    _headers: Box<Vec<(CString, CString)>>,
    live: bool,
    /// The source has an audio stream (from the stream collection).
    audio: bool,
    /// Preroll is done: size, duration and abilities are known.
    ready: bool,
    wanted_playing: bool,
    /// Paused by the buffering protocol (will resume at 100 %).
    buffering: bool,
    ended: bool,
    looping: bool,
    rate: f64,
    seekable: bool,
    duration: Option<Duration>,
    position: Duration,
    /// The size of the last picture shown, to tell the UI only when it changes.
    size: (u32, u32),
    /// The first picture has not come yet: asked for again until it does.
    want_picture: bool,
    /// When the video became ready, and how often the first picture was asked for again by
    /// seeking (a flushed sink has lost the preroll picture; seeking makes it preroll again).
    ready_at: Option<Instant>,
    picture_retries: u8,
}

impl Player {
    fn new(
        api: &'static Api,
        source: VideoSource,
        surface: VideoSurface,
        events: UiSender<Event>,
        commands: Receiver<Command>,
    ) -> Result<Self, String> {
        let prepared = prepare(api, source)?;
        unsafe {
            let make =
                |factory: &CStr| (api.gst_element_factory_make)(factory.as_ptr(), std::ptr::null());
            let mut playbin = make(c"playbin3");
            if playbin.is_null() {
                playbin = make(c"playbin");
            }
            let sink = make(c"appsink");
            if playbin.is_null() || sink.is_null() {
                return Err("GStreamer's playbin or appsink plugin is missing".into());
            }
            // Pictures as RGBA, whatever the codec makes; only the newest is kept. `sync` makes the
            // sink hand them over at their time on the pipeline's clock.
            let caps = (api.gst_caps_from_string)(c"video/x-raw,format=RGBA".as_ptr());
            let none = std::ptr::null::<c_char>();
            (api.g_object_set)(
                sink,
                c"caps".as_ptr(),
                caps,
                c"emit-signals".as_ptr(),
                0 as c_int,
                c"sync".as_ptr(),
                1 as c_int,
                c"max-buffers".as_ptr(),
                2 as c_uint,
                c"drop".as_ptr(),
                1 as c_int,
                none,
            );
            (api.gst_mini_object_unref)(caps);
            (api.gst_object_ref)(sink);
            (api.g_object_set)(
                playbin,
                c"uri".as_ptr(),
                prepared.uri.as_ptr(),
                c"video-sink".as_ptr(),
                sink,
                none,
            );
            let headers = Box::new(prepared.headers.clone());
            if !headers.is_empty() {
                (api.g_signal_connect_data)(
                    playbin,
                    c"source-setup".as_ptr(),
                    source_setup as *mut c_void,
                    &*headers as *const Vec<(CString, CString)> as *mut c_void,
                    std::ptr::null_mut(),
                    0,
                );
            }
            let bus = (api.gst_element_get_bus)(playbin);
            let mut player = Player {
                api,
                playbin,
                sink,
                bus,
                commands,
                events,
                surface,
                prepared,
                _headers: headers,
                live: false,
                audio: false,
                ready: false,
                wanted_playing: false,
                buffering: false,
                ended: false,
                looping: false,
                rate: 1.0,
                seekable: false,
                duration: None,
                position: Duration::ZERO,
                size: (0, 0),
                want_picture: true,
                ready_at: None,
                picture_retries: 0,
            };
            // Paused: the pipeline prerolls (a first picture, the size, the duration) and waits.
            let change = (api.gst_element_set_state)(playbin, GST_STATE_PAUSED);
            if change == GST_STATE_CHANGE_FAILURE {
                let why = player
                    .pop_error()
                    .unwrap_or_else(|| "the source could not be opened".into());
                return Err(why);
            }
            if change == GST_STATE_CHANGE_NO_PREROLL {
                // A live source: nothing to wait for, nothing to seek.
                player.live = true;
                player.become_ready();
            }
            Ok(player)
        }
    }

    fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn run(&mut self) {
        let mut last_status = Instant::now();
        loop {
            while let Ok(command) = self.commands.try_recv() {
                if matches!(command, Command::Quit) {
                    return;
                }
                self.command(command);
            }
            if !self.bus_messages() {
                return;
            }
            // Pulling regular samples also clears appsink's preroll. While
            // paused this can discard the only picture before ASYNC_DONE.
            let sample = unsafe {
                if self.is_running() {
                    (self.api.gst_app_sink_try_pull_sample)(self.sink, 10_000_000)
                } else {
                    (self.api.gst_app_sink_try_pull_preroll)(self.sink, 30_000_000)
                }
            };
            if !sample.is_null() {
                self.show(sample);
            } else if self.want_picture
                && self.ready
                && self.seekable
                && self.picture_retries < 3
                && self
                    .ready_at
                    .is_some_and(|t| t.elapsed() >= Duration::from_millis(300))
            {
                // A flush can still lose the preroll. Seeking requests a new one.
                self.picture_retries += 1;
                self.ready_at = Some(Instant::now());
                self.seek_to(self.position);
            }
            if last_status.elapsed() >= Duration::from_millis(100) {
                last_status = Instant::now();
                self.status();
            }
        }
    }

    /// Pictures can arrive.
    fn is_running(&self) -> bool {
        self.ready && self.wanted_playing && !self.buffering && !self.ended
    }

    fn command(&mut self, command: Command) {
        let api = self.api;
        match command {
            Command::Play => {
                self.wanted_playing = true;
                if !self.ready {
                    // Plays as soon as the preroll is done.
                    unsafe { (api.gst_element_set_state)(self.playbin, GST_STATE_PLAYING) };
                    return;
                }
                if self.ended {
                    self.ended = false;
                    self.seek_to(Duration::ZERO);
                }
                if !self.buffering {
                    unsafe { (api.gst_element_set_state)(self.playbin, GST_STATE_PLAYING) };
                    self.send(Event::State(VideoState::Playing));
                }
            }
            Command::Pause => {
                self.wanted_playing = false;
                unsafe { (api.gst_element_set_state)(self.playbin, GST_STATE_PAUSED) };
                if self.ready && !self.ended {
                    self.send(Event::State(VideoState::Paused));
                }
            }
            Command::Seek(to) => {
                if self.ready && self.seekable {
                    self.seek_to(to);
                    if self.ended {
                        self.ended = false;
                        if !self.wanted_playing {
                            self.send(Event::State(VideoState::Paused));
                        }
                    }
                    if self.wanted_playing && !self.buffering {
                        unsafe { (api.gst_element_set_state)(self.playbin, GST_STATE_PLAYING) };
                    }
                }
            }
            Command::Volume(volume) => unsafe {
                (api.g_object_set)(
                    self.playbin,
                    c"volume".as_ptr(),
                    f64::from(volume),
                    std::ptr::null::<c_char>(),
                );
            },
            Command::Rate(rate) => {
                self.rate = f64::from(rate);
                if self.ready && self.seekable {
                    let at = self.query_position().unwrap_or(self.position);
                    self.seek_to(at);
                }
            }
            Command::Looping(looping) => self.looping = looping,
            Command::Quit => {}
        }
    }

    /// A flushing seek to `to` at the current rate.
    fn seek_to(&mut self, to: Duration) {
        let nanos = to.as_nanos().min(i64::MAX as u128) as i64;
        unsafe {
            (self.api.gst_element_seek)(
                self.playbin,
                self.rate,
                GST_FORMAT_TIME,
                GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_ACCURATE,
                GST_SEEK_TYPE_SET,
                nanos,
                GST_SEEK_TYPE_NONE,
                -1,
            );
        }
        self.position = to;
        self.send(Event::Position(to));
    }

    /// The bus: errors, the end, buffering, a finished preroll or seek, a new duration.
    /// `false` when the player cannot go on.
    fn bus_messages(&mut self) -> bool {
        let api = self.api;
        const WANTED: c_uint = GST_MESSAGE_EOS
            | GST_MESSAGE_ERROR
            | GST_MESSAGE_BUFFERING
            | GST_MESSAGE_DURATION_CHANGED
            | GST_MESSAGE_ASYNC_DONE
            | GST_MESSAGE_STREAM_COLLECTION;
        loop {
            // Messages of other kinds are dropped by the pop, which is what is wanted.
            let message = unsafe { (api.gst_bus_pop_filtered)(self.bus, WANTED) };
            if message.is_null() {
                return true;
            }
            let kind = unsafe { (*(message as *const GstMessageHead)).kind };
            match kind {
                GST_MESSAGE_ERROR => {
                    let why = self.error_text(message);
                    self.send(Event::State(VideoState::Error(VideoError::Failed(why))));
                    return false;
                }
                GST_MESSAGE_BUFFERING => {
                    let mut percent = 100;
                    unsafe { (api.gst_message_parse_buffering)(message, &mut percent) };
                    unsafe { (api.gst_mini_object_unref)(message) };
                    self.buffering_changed(percent);
                }
                GST_MESSAGE_DURATION_CHANGED => {
                    unsafe { (api.gst_mini_object_unref)(message) };
                    self.query_duration();
                }
                GST_MESSAGE_ASYNC_DONE => {
                    unsafe { (api.gst_mini_object_unref)(message) };
                    let first = !self.ready;
                    if first {
                        self.become_ready();
                    }
                    // Paused after a seek (or the preroll): this is the picture to show. The very
                    // first one can still be a moment away (a network source), so wait a little
                    // for it once: then the size is known soon after the video says it is open.
                    let preroll = unsafe { (api.gst_app_sink_try_pull_preroll)(self.sink, 0) };
                    if !preroll.is_null() {
                        self.show(preroll);
                    }
                }
                GST_MESSAGE_STREAM_COLLECTION => {
                    self.collection(message);
                    unsafe { (api.gst_mini_object_unref)(message) };
                }
                GST_MESSAGE_EOS => {
                    unsafe { (api.gst_mini_object_unref)(message) };
                    self.end_reached();
                }
                _ => unsafe { (api.gst_mini_object_unref)(message) },
            }
        }
    }

    /// The text of an error message (freeing it).
    fn error_text(&self, message: gpointer) -> String {
        unsafe {
            let mut error = std::ptr::null_mut();
            let mut debug = std::ptr::null_mut();
            (self.api.gst_message_parse_error)(message, &mut error, &mut debug);
            if !debug.is_null() {
                (self.api.g_free)(debug.cast());
            }
            (self.api.gst_mini_object_unref)(message);
            take_error(self.api, error)
        }
    }

    /// A pending error message, if the bus has one (other messages are dropped).
    fn pop_error(&self) -> Option<String> {
        let message = unsafe { (self.api.gst_bus_pop_filtered)(self.bus, GST_MESSAGE_ERROR) };
        (!message.is_null()).then(|| self.error_text(message))
    }

    fn buffering_changed(&mut self, percent: c_int) {
        if self.live {
            return;
        }
        let api = self.api;
        if percent < 100 && !self.buffering {
            self.buffering = true;
            // The protocol: hold the pipeline until the buffer is full.
            unsafe { (api.gst_element_set_state)(self.playbin, GST_STATE_PAUSED) };
            if self.ready && self.wanted_playing {
                self.send(Event::State(VideoState::Buffering));
            }
        } else if percent >= 100 && self.buffering {
            self.buffering = false;
            if self.wanted_playing {
                unsafe { (api.gst_element_set_state)(self.playbin, GST_STATE_PLAYING) };
                if self.ready {
                    self.send(Event::State(VideoState::Playing));
                }
            }
        }
    }

    fn end_reached(&mut self) {
        if self.looping && self.seekable {
            self.seek_to(Duration::ZERO);
            return;
        }
        self.ended = true;
        self.wanted_playing = false;
        unsafe { (self.api.gst_element_set_state)(self.playbin, GST_STATE_PAUSED) };
        if let Some(d) = self.duration {
            self.position = d;
            self.send(Event::Position(d));
        }
        self.send(Event::State(VideoState::Ended));
    }

    /// The preroll is done: tell the UI what the source is and can do.
    fn become_ready(&mut self) {
        self.ready = true;
        self.ready_at = Some(Instant::now());
        self.query_duration();
        self.seekable = !self.live && self.query_seekable();
        self.send(Event::Live(self.live));
        self.send_caps();
        self.send(Event::State(if self.wanted_playing && !self.buffering {
            VideoState::Playing
        } else if self.wanted_playing {
            VideoState::Buffering
        } else {
            VideoState::Paused
        }));
    }

    fn send_caps(&self) {
        self.send(Event::Caps(VideoCaps {
            seekable: self.seekable,
            has_audio: self.audio,
            rate_control: self.seekable,
        }));
    }

    /// A stream collection says what the source holds: here, only whether it has sound.
    fn collection(&mut self, message: gpointer) {
        let api = self.api;
        let audio = unsafe {
            let mut collection = std::ptr::null_mut();
            (api.gst_message_parse_stream_collection)(message, &mut collection);
            let mut audio = false;
            if !collection.is_null() {
                for i in 0..(api.gst_stream_collection_get_size)(collection) {
                    let stream = (api.gst_stream_collection_get_stream)(collection, i);
                    audio |= !stream.is_null()
                        && (api.gst_stream_get_stream_type)(stream) & GST_STREAM_TYPE_AUDIO != 0;
                }
                // The message gave a reference to the collection.
                (api.gst_object_unref)(collection);
            }
            audio
        };
        if audio != self.audio {
            self.audio = audio;
            if self.ready {
                self.send_caps();
            }
        }
    }

    fn query_duration(&mut self) {
        let mut nanos = 0i64;
        let known = !self.live
            && unsafe {
                (self.api.gst_element_query_duration)(self.playbin, GST_FORMAT_TIME, &mut nanos)
            } != 0
            && nanos >= 0;
        self.duration = known.then(|| Duration::from_nanos(nanos as u64));
        self.send(Event::Duration(self.duration));
    }

    fn query_seekable(&self) -> bool {
        unsafe {
            let query = (self.api.gst_query_new_seeking)(GST_FORMAT_TIME);
            let (mut format, mut seekable, mut start, mut end) = (0, 0, 0i64, 0i64);
            let answered = (self.api.gst_element_query)(self.playbin, query) != 0;
            if answered {
                (self.api.gst_query_parse_seeking)(
                    query,
                    &mut format,
                    &mut seekable,
                    &mut start,
                    &mut end,
                );
            }
            (self.api.gst_mini_object_unref)(query);
            answered && seekable != 0
        }
    }

    fn query_position(&self) -> Option<Duration> {
        let mut nanos = 0i64;
        let ok = unsafe {
            (self.api.gst_element_query_position)(self.playbin, GST_FORMAT_TIME, &mut nanos)
        } != 0;
        (ok && nanos >= 0).then(|| Duration::from_nanos(nanos as u64))
    }

    /// How far the data is loaded, as a position.
    fn query_buffered(&self, at: Duration) -> Duration {
        if self.live {
            return at;
        }
        if self.prepared.local {
            return self.duration.unwrap_or(at);
        }
        unsafe {
            let query = (self.api.gst_query_new_buffering)(GST_FORMAT_TIME);
            let mut best = at;
            if (self.api.gst_element_query)(self.playbin, query) != 0 {
                for i in 0..(self.api.gst_query_get_n_buffering_ranges)(query) {
                    let (mut start, mut stop) = (0i64, 0i64);
                    if (self.api.gst_query_parse_nth_buffering_range)(
                        query, i, &mut start, &mut stop,
                    ) != 0
                        && start >= 0
                        && stop >= 0
                    {
                        let (start, stop) = (
                            Duration::from_nanos(start as u64),
                            Duration::from_nanos(stop as u64),
                        );
                        if start <= at && at <= stop {
                            best = best.max(stop);
                        }
                    }
                }
            }
            (self.api.gst_mini_object_unref)(query);
            best
        }
    }

    /// The position and the loaded range, a few times a second.
    fn status(&mut self) {
        if !self.ready || self.ended {
            return;
        }
        if let Some(position) = self.query_position() {
            self.position = position;
            self.send(Event::Position(position));
            let buffered = self.query_buffered(position);
            self.send(Event::Buffered(buffered));
        }
    }

    /// Takes a sample (and its reference): the picture goes to the surface.
    fn show(&mut self, sample: gpointer) {
        let api = self.api;
        unsafe {
            let buffer = (api.gst_sample_get_buffer)(sample);
            let caps = (api.gst_sample_get_caps)(sample);
            if !buffer.is_null() && !caps.is_null() {
                let structure = (api.gst_caps_get_structure)(caps, 0);
                let (mut w, mut h) = (0 as c_int, 0 as c_int);
                let sized = !structure.is_null()
                    && (api.gst_structure_get_int)(structure, c"width".as_ptr(), &mut w) != 0
                    && (api.gst_structure_get_int)(structure, c"height".as_ptr(), &mut h) != 0;
                let size = (api.gst_buffer_get_size)(buffer);
                if sized
                    && w > 0
                    && h > 0
                    && (w as usize)
                        .checked_mul(h as usize)
                        .and_then(|n| n.checked_mul(4))
                        == Some(size)
                {
                    let mut rgba = vec![0u8; size];
                    let got = (api.gst_buffer_extract)(buffer, 0, rgba.as_mut_ptr().cast(), size);
                    if got == size
                        && self.surface.push_frame(VideoFrame {
                            width: w as u32,
                            height: h as u32,
                            rgba,
                        })
                        && self.size != (w as u32, h as u32)
                    {
                        self.size = (w as u32, h as u32);
                        self.want_picture = false;
                        self.send(Event::Size(w as u32, h as u32));
                    }
                }
            }
            (api.gst_mini_object_unref)(sample);
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            (self.api.gst_element_set_state)(self.playbin, GST_STATE_NULL);
            (self.api.gst_object_unref)(self.bus);
            (self.api.gst_object_unref)(self.sink);
            (self.api.gst_object_unref)(self.playbin);
        }
        if let Some(path) = &self.prepared.temp {
            let _ = std::fs::remove_file(path);
        }
    }
}
