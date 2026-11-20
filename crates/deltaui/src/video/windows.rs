//! Video on Windows: Media Foundation's media engine (`IMFMediaEngine`, the engine behind
//! the `<video>` element of Edge) in frame-server mode. It decodes, plays the sound, keeps
//! audio and picture in step and does seeking, speed, volume and looping; each new picture is
//! copied by `TransferVideoFrame` into a Direct3D 11 texture and read back for the
//! [`VideoSurface`] (at most 3840 px on the long side).
//!
//! What plays is what Windows has codecs for (H.264, HEVC and VP9 with the right extensions,
//! AAC, MP3; WebM only with VP8/VP9 support installed). Request headers are not possible
//! with the media engine. One thread per video owns the engine, so COM and Media Foundation
//! never cross threads.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use deltaui_reactive::UiSender;
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice,
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFAttributes, IMFDXGIDeviceManager, IMFMediaEngine,
    IMFMediaEngineClassFactory, IMFMediaEngineEx, IMFMediaEngineNotify, IMFMediaEngineNotify_Impl,
    MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_DXGI_MANAGER, MF_MEDIA_ENGINE_EVENT_BUFFERINGENDED,
    MF_MEDIA_ENGINE_EVENT_BUFFERINGSTARTED, MF_MEDIA_ENGINE_EVENT_DURATIONCHANGE,
    MF_MEDIA_ENGINE_EVENT_ENDED, MF_MEDIA_ENGINE_EVENT_ERROR, MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA,
    MF_MEDIA_ENGINE_EVENT_PAUSE, MF_MEDIA_ENGINE_EVENT_PLAYING, MF_MEDIA_ENGINE_EVENT_PROGRESS,
    MF_MEDIA_ENGINE_EVENT_SEEKED, MF_MEDIA_ENGINE_EVENT_TIMEUPDATE, MF_MEDIA_ENGINE_EVENT_WAITING,
    MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_VERSION, MFCreateAttributes, MFCreateDXGIDeviceManager,
    MFCreateMFByteStreamOnStream, MFSTARTUP_FULL, MFShutdown, MFStartup,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{BSTR, Interface, implement};

use super::player::{Backend, Event, VideoCaps, VideoError, VideoSource, VideoState};
use super::{VideoFrame, VideoSurface};

/// The longest side of the pictures read back.
const MAX_SIDE: u32 = super::MAX_VIDEO_SIDE;

/// What the worker thread takes: commands from the UI and notices from the engine.
enum Msg {
    Play,
    Pause,
    Seek(Duration),
    Volume(f32),
    Rate(f32),
    Looping(bool),
    Engine(u32, usize, u32),
    Quit,
}

struct Handle {
    tx: Sender<Msg>,
}

impl Backend for Handle {
    fn play(&mut self) {
        let _ = self.tx.send(Msg::Play);
    }
    fn pause(&mut self) {
        let _ = self.tx.send(Msg::Pause);
    }
    fn seek(&mut self, to: Duration) {
        let _ = self.tx.send(Msg::Seek(to));
    }
    fn seek_to_live(&mut self) {}
    fn set_volume(&mut self, volume: f32) {
        let _ = self.tx.send(Msg::Volume(volume));
    }
    fn set_rate(&mut self, rate: f32) {
        let _ = self.tx.send(Msg::Rate(rate));
    }
    fn set_looping(&mut self, looping: bool) {
        let _ = self.tx.send(Msg::Looping(looping));
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Quit);
    }
}

/// The engine's callback: forwards every event to the worker thread (it is called on a thread
/// of Media Foundation's).
#[implement(IMFMediaEngineNotify)]
struct Notify {
    tx: Mutex<Sender<Msg>>,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, param1: usize, param2: u32) -> windows::core::Result<()> {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(Msg::Engine(event, param1, param2));
        }
        Ok(())
    }
}

pub(super) fn open(
    source: VideoSource,
    surface: &VideoSurface,
    events: UiSender<Event>,
) -> Box<dyn Backend> {
    let (tx, rx) = channel();
    let surface = surface.clone();
    let worker_tx = tx.clone();
    let spawned = std::thread::Builder::new()
        .name("deltaui-video".into())
        .spawn({
            let events = events.clone();
            move || {
                // SAFETY: COM and Media Foundation start and end on this thread, and everything
                // that uses them is dropped before they end.
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    if MFStartup(MF_VERSION, MFSTARTUP_FULL).is_ok() {
                        match Worker::new(source, surface, events.clone(), worker_tx, rx) {
                            Ok(mut worker) => worker.run(),
                            Err(error) => {
                                let _ = events.send(Event::State(VideoState::Error(error)));
                            }
                        }
                        let _ = MFShutdown();
                    } else {
                        let _ =
                            events.send(Event::State(VideoState::Error(VideoError::Unsupported)));
                    }
                    CoUninitialize();
                }
            }
        });
    if spawned.is_err() {
        let _ = events.send(Event::State(VideoState::Error(VideoError::Failed(
            "could not start the video thread".into(),
        ))));
    }
    Box::new(Handle { tx })
}

/// The file extension for the container the bytes start like (`bin` if unknown).
fn container_extension(bytes: &[u8]) -> &'static str {
    let at = |offset: usize, tag: &[u8]| bytes.get(offset..offset + tag.len()) == Some(tag);
    if at(4, b"ftyp") {
        "mp4"
    } else if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) {
        "webm"
    } else if at(0, b"RIFF") && at(8, b"AVI ") {
        "avi"
    } else if at(0, b"OggS") {
        "ogg"
    } else if at(0, b"ID3") || at(0, &[0xFF, 0xFB]) {
        "mp3"
    } else if at(0, &[0, 0, 1, 0xBA]) {
        "mpg"
    } else {
        "bin"
    }
}

fn failed(what: &str, e: windows::core::Error) -> VideoError {
    VideoError::Failed(format!("{what}: {e}"))
}

struct Worker {
    engine: IMFMediaEngine,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    /// The texture the engine draws into and the one the CPU reads, at `size`.
    target: Option<(ID3D11Texture2D, ID3D11Texture2D, (u32, u32))>,
    rx: Receiver<Msg>,
    events: UiSender<Event>,
    surface: VideoSurface,
    wanted_playing: bool,
    ready: bool,
    ended: bool,
    live: bool,
    last_size: (u32, u32),
    /// Keeps the manager alive as long as the engine.
    _manager: IMFDXGIDeviceManager,
}

impl Worker {
    unsafe fn new(
        source: VideoSource,
        surface: VideoSurface,
        events: UiSender<Event>,
        tx: Sender<Msg>,
        rx: Receiver<Msg>,
    ) -> Result<Self, VideoError> {
        unsafe {
            // The device the engine draws on (the hardware one, or the software rasterizer).
            let create = |driver| {
                let mut device = None;
                let mut context = None;
                D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
                .map(|()| (device.unwrap(), context.unwrap()))
            };
            let (device, context) = create(D3D_DRIVER_TYPE_HARDWARE)
                .or_else(|_| create(D3D_DRIVER_TYPE_WARP))
                .map_err(|e| failed("no Direct3D 11 device", e))?;
            // The engine uses the device from its own threads.
            if let Ok(multithread) = device.cast::<ID3D10Multithread>() {
                let _ = multithread.SetMultithreadProtected(true);
            }
            let (mut token, mut manager) = (0u32, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)
                .map_err(|e| failed("the DXGI device manager", e))?;
            let manager = manager.ok_or(VideoError::Unsupported)?;
            manager
                .ResetDevice(&device, token)
                .map_err(|e| failed("the DXGI device manager", e))?;

            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 3).map_err(|e| failed("attributes", e))?;
            let attributes: IMFAttributes = attributes.ok_or(VideoError::Unsupported)?;
            let notify: IMFMediaEngineNotify = Notify { tx: Mutex::new(tx) }.into();
            attributes
                .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)
                .map_err(|e| failed("the callback", e))?;
            attributes
                .SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)
                .map_err(|e| failed("the device manager", e))?;
            attributes
                .SetUINT32(
                    &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
                    DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
                )
                .map_err(|e| failed("the output format", e))?;
            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|_| VideoError::Unsupported)?;
            let engine = factory
                .CreateInstance(0, &attributes)
                .map_err(|e| failed("the media engine", e))?;

            match source {
                VideoSource::File(path) => {
                    let path = std::fs::canonicalize(&path)
                        .map_err(|e| VideoError::Failed(format!("{}: {e}", path.display())))?;
                    // `\\?\C:\x` from canonicalize: the engine wants the plain path.
                    let text = path.to_string_lossy();
                    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
                    engine
                        .SetSource(&BSTR::from(text))
                        .map_err(|e| failed("the source", e))?;
                }
                VideoSource::Url { url, headers: _ } => {
                    engine
                        .SetSource(&BSTR::from(url.as_str()))
                        .map_err(|e| failed("the source", e))?;
                }
                VideoSource::Bytes(bytes) => {
                    let stream =
                        SHCreateMemStream(Some(&bytes[..])).ok_or(VideoError::Unsupported)?;
                    let byte_stream = MFCreateMFByteStreamOnStream(&stream)
                        .map_err(|e| failed("the bytes", e))?;
                    // The name is a hint for the source resolver, which picks the container by
                    // its extension first: made from the first bytes.
                    let hint = BSTR::from(format!("video.{}", container_extension(&bytes)));
                    engine
                        .cast::<IMFMediaEngineEx>()
                        .and_then(|ex| ex.SetSourceFromByteStream(&byte_stream, &hint))
                        .map_err(|e| failed("the source", e))?;
                }
                VideoSource::Frames(_) | VideoSource::TestPattern(_) => {
                    return Err(VideoError::Unsupported);
                }
            }
            Ok(Worker {
                engine,
                device,
                context,
                target: None,
                rx,
                events,
                surface,
                wanted_playing: false,
                ready: false,
                ended: false,
                live: false,
                last_size: (0, 0),
                _manager: manager,
            })
        }
    }

    fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn run(&mut self) {
        let mut ticks = 0u32;
        loop {
            // The loop's clock: a message, or a tick for the pictures.
            match self.rx.recv_timeout(Duration::from_millis(8)) {
                Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(msg) => self.message(msg),
                Err(RecvTimeoutError::Timeout) => {}
            }
            while let Ok(msg) = self.rx.try_recv() {
                if matches!(msg, Msg::Quit) {
                    self.shutdown();
                    return;
                }
                self.message(msg);
            }
            if self.ready {
                self.picture();
                ticks += 1;
                if ticks.is_multiple_of(12) {
                    self.status();
                }
            }
        }
        self.shutdown();
    }

    fn shutdown(&mut self) {
        // SAFETY: the engine is shut down once, before it is dropped.
        unsafe {
            let _ = self.engine.Pause();
            let _ = self.engine.Shutdown();
        }
    }

    fn message(&mut self, msg: Msg) {
        // SAFETY: the engine is used on this thread only.
        unsafe {
            match msg {
                Msg::Play => {
                    self.wanted_playing = true;
                    if self.ended {
                        self.ended = false;
                        let _ = self.engine.SetCurrentTime(0.0);
                    }
                    let _ = self.engine.Play();
                }
                Msg::Pause => {
                    self.wanted_playing = false;
                    let _ = self.engine.Pause();
                }
                Msg::Seek(to) => {
                    let _ = self.engine.SetCurrentTime(to.as_secs_f64());
                }
                Msg::Volume(v) => {
                    let _ = self.engine.SetVolume(f64::from(v));
                }
                Msg::Rate(r) => {
                    let _ = self.engine.SetPlaybackRate(f64::from(r));
                }
                Msg::Looping(l) => {
                    let _ = self.engine.SetLoop(l);
                }
                Msg::Engine(event, param1, param2) => self.engine_event(event, param1, param2),
                Msg::Quit => {}
            }
        }
    }

    fn engine_event(&mut self, event: u32, param1: usize, param2: u32) {
        let is =
            |e: windows::Win32::Media::MediaFoundation::MF_MEDIA_ENGINE_EVENT| e.0 as u32 == event;
        if is(MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA) {
            self.metadata();
        } else if is(MF_MEDIA_ENGINE_EVENT_DURATIONCHANGE) {
            if self.ready {
                self.metadata();
            }
        } else if is(MF_MEDIA_ENGINE_EVENT_PLAYING) {
            self.ended = false;
            self.send(Event::State(VideoState::Playing));
        } else if is(MF_MEDIA_ENGINE_EVENT_PAUSE) {
            if self.ready && !self.ended {
                self.send(Event::State(VideoState::Paused));
            }
        } else if is(MF_MEDIA_ENGINE_EVENT_ENDED) {
            self.ended = true;
            self.wanted_playing = false;
            self.status();
            self.send(Event::State(VideoState::Ended));
        } else if is(MF_MEDIA_ENGINE_EVENT_WAITING) || is(MF_MEDIA_ENGINE_EVENT_BUFFERINGSTARTED) {
            if self.wanted_playing {
                self.send(Event::State(VideoState::Buffering));
            }
        } else if is(MF_MEDIA_ENGINE_EVENT_BUFFERINGENDED) {
            if self.wanted_playing {
                self.send(Event::State(VideoState::Playing));
            }
        } else if is(MF_MEDIA_ENGINE_EVENT_SEEKED)
            || is(MF_MEDIA_ENGINE_EVENT_TIMEUPDATE)
            || is(MF_MEDIA_ENGINE_EVENT_PROGRESS)
        {
            self.status();
        } else if is(MF_MEDIA_ENGINE_EVENT_ERROR) {
            self.send(Event::State(VideoState::Error(VideoError::Failed(
                format!("media engine error {param1} (0x{param2:08x})"),
            ))));
        }
    }

    /// Size, length and abilities, once the engine knows the source.
    fn metadata(&mut self) {
        unsafe {
            let (mut w, mut h) = (0u32, 0u32);
            if self
                .engine
                .GetNativeVideoSize(Some(&mut w), Some(&mut h))
                .is_ok()
                && w > 0
                && h > 0
            {
                self.send(Event::Size(w, h));
            }
            let duration = self.engine.GetDuration();
            self.live = duration.is_infinite();
            self.send(Event::Live(self.live));
            self.send(Event::Duration(
                (duration.is_finite() && duration >= 0.0)
                    .then(|| Duration::from_secs_f64(duration)),
            ));
            let seekable = self
                .engine
                .GetSeekable()
                .map(|r| r.GetLength() > 0)
                .unwrap_or(false);
            self.send(Event::Caps(VideoCaps {
                seekable,
                has_audio: true,
                rate_control: seekable && !self.live,
            }));
            if !self.ready {
                self.ready = true;
                self.send(Event::State(VideoState::Paused));
            }
        }
    }

    /// The position and the loaded range.
    fn status(&self) {
        // SAFETY: the engine is used on this thread only.
        unsafe {
            let at = self.engine.GetCurrentTime();
            if at.is_finite() && at >= 0.0 {
                self.send(Event::Position(Duration::from_secs_f64(at)));
                let mut end = at;
                if let Ok(ranges) = self.engine.GetBuffered() {
                    for i in 0..ranges.GetLength() {
                        if let (Ok(s), Ok(e)) = (ranges.GetStart(i), ranges.GetEnd(i))
                            && s <= at + 0.1
                            && e > end
                        {
                            end = e;
                        }
                    }
                }
                self.send(Event::Buffered(Duration::from_secs_f64(end)));
            }
        }
    }

    /// Takes the next picture from the engine, if there is a new one, into the surface.
    fn picture(&mut self) {
        // SAFETY: the engine and the device are used on this thread only; the textures are made
        // here and live as long as the worker.
        unsafe {
            if !self.engine.HasVideo().as_bool() {
                return;
            }
            // `OnVideoStreamTick` says "a new picture" with S_OK and "not yet" with S_FALSE,
            // which the safe wrapper cannot tell apart: call it through the vtable.
            let mut pts = 0i64;
            let hr = (Interface::vtable(&self.engine).OnVideoStreamTick)(
                Interface::as_raw(&self.engine),
                &mut pts,
            );
            if hr.0 != 0 {
                return;
            }
            let (mut w, mut h) = (0u32, 0u32);
            if self
                .engine
                .GetNativeVideoSize(Some(&mut w), Some(&mut h))
                .is_err()
                || w == 0
                || h == 0
            {
                return;
            }
            let long = w.max(h);
            if long > MAX_SIDE {
                let scale = f64::from(MAX_SIDE) / f64::from(long);
                w = ((f64::from(w) * scale).round() as u32).max(1);
                h = ((f64::from(h) * scale).round() as u32).max(1);
            }
            if self.target.as_ref().map(|t| t.2) != Some((w, h)) {
                match self.textures(w, h) {
                    Some(t) => self.target = Some(t),
                    None => return,
                }
            }
            let Some((target, staging, _)) = &self.target else {
                return;
            };
            let rect = RECT {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h as i32,
            };
            if self
                .engine
                .TransferVideoFrame(target, None, &rect, None)
                .is_err()
            {
                return;
            }
            self.context.CopyResource(staging, target);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .is_err()
            {
                return;
            }
            let (row_bytes, rows) = (w as usize * 4, h as usize);
            let mut rgba = vec![0u8; row_bytes * rows];
            for y in 0..rows {
                let src = std::slice::from_raw_parts(
                    (mapped.pData as *const u8).add(y * mapped.RowPitch as usize),
                    row_bytes,
                );
                let dst = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                for (d, s) in dst
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(src.as_chunks::<4>().0)
                {
                    // BGRA to RGBA; pictures of a video are opaque, whatever the alpha holds.
                    *d = [s[2], s[1], s[0], 255];
                }
            }
            self.context.Unmap(staging, 0);
            if self.surface.push_frame(VideoFrame {
                width: w,
                height: h,
                rgba,
            }) && self.last_size != (w, h)
            {
                self.last_size = (w, h);
                self.send(Event::Size(w, h));
            }
        }
    }

    /// The texture the engine draws into and the CPU-readable copy of it.
    fn textures(&self, w: u32, h: u32) -> Option<(ID3D11Texture2D, ID3D11Texture2D, (u32, u32))> {
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            };
            let mut target = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut target))
                .ok()?;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .ok()?;
            Some((target?, staging?, (w, h)))
        }
    }
}
