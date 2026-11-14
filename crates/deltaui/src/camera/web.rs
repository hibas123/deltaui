//! Camera in the browser: `getUserMedia` into a hidden `<video>`, read back through a canvas about
//! thirty times a second. The browser asks for the permission when the stream starts, and only
//! on HTTPS (or `localhost`). A failure (denied, no camera) is logged; no frames arrive then.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use js_sys::{Array, Object, Reflect};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    CanvasRenderingContext2d, HtmlCanvasElement, HtmlVideoElement, MediaStream,
    MediaStreamConstraints, MediaStreamTrack,
};

use super::{CameraError, Facing, Frame};

/// The width the picture is scaled to before it is read: plenty for a QR code, cheap to copy.
const WIDTH: u32 = 640;

struct State {
    stream: RefCell<Option<MediaStream>>,
    timer: Cell<Option<i32>>,
    stopped: Cell<bool>,
    // Kept alive while the timer runs.
    tick: RefCell<Option<Closure<dyn FnMut()>>>,
}

pub(super) struct Handle(Rc<State>);

pub(super) fn open(
    facing: Facing,
    on_frame: Box<dyn Fn(Frame) + Send + Sync>,
) -> Result<Handle, CameraError> {
    let window = web_sys::window().ok_or(CameraError::Unsupported)?;
    let document = window.document().ok_or(CameraError::Unsupported)?;
    let devices = window
        .navigator()
        .media_devices()
        .map_err(|_| CameraError::Unsupported)?;
    let video: HtmlVideoElement = document
        .create_element("video")
        .map_err(|_| CameraError::Unsupported)?
        .unchecked_into();
    video.set_muted(true);
    let _ = video.set_attribute("playsinline", "");
    let canvas: HtmlCanvasElement = document
        .create_element("canvas")
        .map_err(|_| CameraError::Unsupported)?
        .unchecked_into();
    let state = Rc::new(State {
        stream: RefCell::new(None),
        timer: Cell::new(None),
        stopped: Cell::new(false),
        tick: RefCell::new(None),
    });

    let video_options = Object::new();
    let mode = match facing {
        Facing::Back => "environment",
        Facing::Front => "user",
    };
    let _ = Reflect::set(&video_options, &"facingMode".into(), &mode.into());
    let constraints = MediaStreamConstraints::new();
    constraints.set_video(&video_options);
    let promise = devices
        .get_user_media_with_constraints(&constraints)
        .map_err(|e| CameraError::Failed(format!("{e:?}")))?;

    let task_state = state.clone();
    spawn_local(async move {
        let stream: MediaStream = match JsFuture::from(promise).await {
            Ok(stream) => stream.unchecked_into(),
            Err(e) => {
                tracing::error!("camera: {e:?}");
                return;
            }
        };
        if task_state.stopped.get() {
            stop_tracks(&stream);
            return;
        }
        video.set_src_object(Some(&stream));
        *task_state.stream.borrow_mut() = Some(stream);
        if let Ok(played) = video.play() {
            let _ = JsFuture::from(played).await;
        }
        let mirror = facing == Facing::Front;
        let tick = Closure::<dyn FnMut()>::new(move || {
            if let Some(frame) = read(&video, &canvas, mirror) {
                on_frame(frame);
            }
        });
        if let Some(window) = web_sys::window()
            && let Ok(timer) = window.set_interval_with_callback_and_timeout_and_arguments_0(
                tick.as_ref().unchecked_ref(),
                33,
            )
        {
            task_state.timer.set(Some(timer));
        }
        *task_state.tick.borrow_mut() = Some(tick);
    });
    Ok(Handle(state))
}

fn read(video: &HtmlVideoElement, canvas: &HtmlCanvasElement, mirror: bool) -> Option<Frame> {
    let (vw, vh) = (video.video_width(), video.video_height());
    if vw == 0 || vh == 0 {
        return None;
    }
    let height = (u64::from(WIDTH) * u64::from(vh) / u64::from(vw)).max(1) as u32;
    canvas.set_width(WIDTH);
    canvas.set_height(height);
    let context: CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
    context
        .draw_image_with_html_video_element_and_dw_and_dh(
            video,
            0.0,
            0.0,
            f64::from(WIDTH),
            f64::from(height),
        )
        .ok()?;
    let data = context
        .get_image_data(0.0, 0.0, f64::from(WIDTH), f64::from(height))
        .ok()?
        .data()
        .0;
    let mut rgba = data;
    if mirror {
        for row in rgba.chunks_mut(WIDTH as usize * 4) {
            for x in 0..WIDTH as usize / 2 {
                let (a, b) = (x * 4, (WIDTH as usize - 1 - x) * 4);
                for k in 0..4 {
                    row.swap(a + k, b + k);
                }
            }
        }
    }
    Some(Frame {
        width: WIDTH,
        height,
        rgba,
    })
}

fn stop_tracks(stream: &MediaStream) {
    let tracks: Array = stream.get_tracks();
    for track in tracks.iter() {
        track.unchecked_into::<MediaStreamTrack>().stop();
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let state = &self.0;
        state.stopped.set(true);
        if let (Some(timer), Some(window)) = (state.timer.take(), web_sys::window()) {
            window.clear_interval_with_handle(timer);
        }
        if let Some(stream) = state.stream.borrow_mut().take() {
            stop_tracks(&stream);
        }
        state.tick.borrow_mut().take();
    }
}
