//! Video on Android: `dev.hibas.deltaui.DeltauiVideo` (Java), one framework `MediaPlayer` per
//! video drawing into an `ImageReader`. Java hands the YUV planes of every picture to
//! [`native_frame`], which converts them to RGBA for the [`VideoSurface`]; state changes arrive
//! through [`native_event`]. No library beyond the framework (no AndroidX, no ExoPlayer).
//!
//! `MediaPlayer` plays files, bytes (through a file in the app's cache), HTTP(S) and HLS, and
//! RTSP; not DASH. Request headers go with HTTP requests.

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use deltaui_reactive::UiSender;
use jni::JNIEnv;
use jni::NativeMethod;
use jni::objects::{JByteBuffer, JClass, JString};
use jni::sys::{jint, jlong};

use super::player::{Backend, Event, VideoCaps, VideoError, VideoSource, VideoState};
use super::yuv::{Plane, yuv420_to_rgba};
use super::{VideoFrame, VideoSurface};
use crate::android::calls::class;

const CLASS: &str = "dev.hibas.deltaui.DeltauiVideo";

// What the Java player reports (kept in step with DeltauiVideo.java).
const READY: jint = 1;
const SIZE: jint = 2;
const PLAYING: jint = 3;
const PAUSED: jint = 4;
const BUFFERING: jint = 5;
const ENDED: jint = 6;
const POSITION: jint = 7;

/// Where the pictures and events of one player go.
struct Sink {
    surface: VideoSurface,
    events: UiSender<Event>,
}

fn sinks() -> &'static Mutex<HashMap<i64, Sink>> {
    static SINKS: OnceLock<Mutex<HashMap<i64, Sink>>> = OnceLock::new();
    SINKS.get_or_init(Mutex::default)
}

fn with_sink(id: i64, f: impl FnOnce(&Sink)) {
    if let Ok(map) = sinks().lock()
        && let Some(sink) = map.get(&id)
    {
        f(sink);
    }
}

fn millis(ms: i64) -> Duration {
    Duration::from_millis(ms.max(0) as u64)
}

extern "system" fn native_event(
    _: JNIEnv<'_>,
    _: JClass<'_>,
    id: jlong,
    kind: jint,
    a: jlong,
    b: jlong,
) {
    with_sink(id, |sink| {
        let send = |e: Event| {
            let _ = sink.events.send(e);
        };
        match kind {
            READY => {
                let live = a <= 0;
                let seekable = b == 1;
                send(Event::Live(live));
                send(Event::Duration((!live).then(|| millis(a))));
                send(Event::Caps(VideoCaps {
                    seekable,
                    // `MediaPlayer` does not say whether there is a sound track cheaply.
                    has_audio: true,
                    rate_control: seekable,
                }));
                send(Event::State(VideoState::Paused));
            }
            SIZE => send(Event::Size(a as u32, b as u32)),
            PLAYING => send(Event::State(VideoState::Playing)),
            PAUSED => send(Event::State(VideoState::Paused)),
            BUFFERING => send(Event::State(VideoState::Buffering)),
            ENDED => send(Event::State(VideoState::Ended)),
            POSITION => {
                send(Event::Position(millis(a)));
                send(Event::Buffered(millis(b)));
            }
            _ => {}
        }
    });
}

extern "system" fn native_error(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    id: jlong,
    message: JString<'_>,
) {
    let message = env
        .get_string(&message)
        .map(String::from)
        .unwrap_or_else(|_| "the video could not be played".into());
    with_sink(id, |sink| {
        let _ = sink
            .events
            .send(Event::State(VideoState::Error(VideoError::Failed(message))));
    });
}

#[allow(clippy::too_many_arguments)]
extern "system" fn native_frame(
    env: JNIEnv<'_>,
    _: JClass<'_>,
    id: jlong,
    width: jint,
    height: jint,
    y: JByteBuffer<'_>,
    y_row: jint,
    y_pixel: jint,
    u: JByteBuffer<'_>,
    u_row: jint,
    u_pixel: jint,
    v: JByteBuffer<'_>,
    v_row: jint,
    v_pixel: jint,
) {
    // The planes are only valid during this call: convert now.
    let slice = |buffer: &JByteBuffer<'_>| -> Option<&'static [u8]> {
        let ptr = env.get_direct_buffer_address(buffer).ok()?;
        let len = env.get_direct_buffer_capacity(buffer).ok()?;
        (!ptr.is_null()).then(|| unsafe { std::slice::from_raw_parts(ptr, len) })
    };
    let (Some(ys), Some(us), Some(vs)) = (slice(&y), slice(&u), slice(&v)) else {
        return;
    };
    let plane = |data, row: jint, pixel: jint| Plane {
        data,
        row_stride: row.max(1) as usize,
        pixel_stride: pixel.max(1) as usize,
    };
    let Some(rgba) = yuv420_to_rgba(
        width.max(0) as usize,
        height.max(0) as usize,
        &plane(ys, y_row, y_pixel),
        &plane(us, u_row, u_pixel),
        &plane(vs, v_row, v_pixel),
    ) else {
        return;
    };
    with_sink(id, |sink| {
        sink.surface.push_frame(VideoFrame {
            width: width as u32,
            height: height as u32,
            rgba,
        });
    });
}

/// Registers the natives of `DeltauiVideo` (once; it needs the activity's class loader).
fn register_native() -> bool {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.load(Ordering::Acquire) {
        return true;
    }
    let ok = crate::android::with_activity(|env, activity| {
        let class = crate::android::calls::find_class(env, activity, CLASS)?;
        env.register_native_methods(
            &class,
            &[
                NativeMethod {
                    name: "nativeEvent".into(),
                    sig: "(JIJJ)V".into(),
                    fn_ptr: native_event as *mut c_void,
                },
                NativeMethod {
                    name: "nativeError".into(),
                    sig: "(JLjava/lang/String;)V".into(),
                    fn_ptr: native_error as *mut c_void,
                },
                NativeMethod {
                    name: "nativeFrame".into(),
                    sig: "(JIILjava/nio/ByteBuffer;IILjava/nio/ByteBuffer;IILjava/nio/ByteBuffer;II)V"
                        .into(),
                    fn_ptr: native_frame as *mut c_void,
                },
            ],
        )
    })
    .is_some();
    if ok {
        DONE.store(true, Ordering::Release);
    }
    ok
}

struct Handle {
    id: i64,
    /// A file made for [`VideoSource::Bytes`].
    temp: Option<PathBuf>,
}

impl Handle {
    fn call(&self, method: &str, args: impl crate::android::calls::JniArgs) {
        let _ = class(CLASS).call_void(method, args);
    }
}

impl Backend for Handle {
    fn play(&mut self) {
        self.call("play", (self.id,));
    }
    fn pause(&mut self) {
        self.call("pause", (self.id,));
    }
    fn seek(&mut self, to: Duration) {
        self.call("seek", (self.id, to.as_millis() as i64));
    }
    fn seek_to_live(&mut self) {}
    fn set_volume(&mut self, volume: f32) {
        self.call("volume", (self.id, f64::from(volume)));
    }
    fn set_rate(&mut self, rate: f32) {
        self.call("rate", (self.id, f64::from(rate)));
    }
    fn set_looping(&mut self, looping: bool) {
        self.call("looping", (self.id, looping));
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.call("close", (self.id,));
        if let Ok(mut map) = sinks().lock() {
            map.remove(&self.id);
        }
        if let Some(path) = &self.temp {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub(super) fn open(
    source: VideoSource,
    surface: &VideoSurface,
    events: UiSender<Event>,
) -> Box<dyn Backend> {
    let fail = |events: &UiSender<Event>, error: VideoError| {
        let _ = events.send(Event::State(VideoState::Error(error)));
        Box::new(super::player::Inert) as Box<dyn Backend>
    };
    if !register_native() {
        return fail(&events, VideoError::Unsupported);
    }
    static NEXT: AtomicI64 = AtomicI64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut temp = None;
    let (address, headers) = match source {
        VideoSource::Url { url, headers } => {
            let lines: Vec<String> = headers.iter().map(|(n, v)| format!("{n}: {v}")).collect();
            (url, lines.join("\n"))
        }
        VideoSource::File(path) => {
            if !path.is_absolute() {
                return fail(
                    &events,
                    VideoError::Failed(format!("{}: not an absolute path", path.display())),
                );
            }
            (path.to_string_lossy().into_owned(), String::new())
        }
        VideoSource::Bytes(bytes) => {
            let Some(dir) = class(CLASS).call_string("cacheDir", ()) else {
                return fail(&events, VideoError::Unsupported);
            };
            let path = PathBuf::from(dir).join(format!("deltaui-video-{id}.bin"));
            if let Err(e) = std::fs::write(&path, &bytes[..]) {
                return fail(
                    &events,
                    VideoError::Failed(format!("{}: {e}", path.display())),
                );
            }
            let address = path.to_string_lossy().into_owned();
            temp = Some(path);
            (address, String::new())
        }
        VideoSource::Frames(_) | VideoSource::TestPattern(_) => {
            return fail(&events, VideoError::Unsupported);
        }
    };
    if let Ok(mut map) = sinks().lock() {
        map.insert(
            id,
            Sink {
                surface: surface.clone(),
                events: events.clone(),
            },
        );
    }
    let handle = Handle { id, temp };
    if class(CLASS)
        .call_void("open", (id, address.as_str(), headers.as_str()))
        .is_none()
    {
        // Dropping the handle removes the sink again.
        drop(handle);
        return fail(
            &events,
            VideoError::Failed(
                "the Java video player is missing (an app that shrinks its release build needs \
                 deltaui's proguard rules)"
                    .into(),
            ),
        );
    }
    Box::new(handle)
}
