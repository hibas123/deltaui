//! A generated video: a gradient with a bar that shows the position. It needs no decoder and
//! runs on the UI executor's clock, so it works on every platform and in tests (which move the
//! clock). It is the one source whose controls (seek, rate, loop, live) all do something.

use std::time::Duration;

use deltaui_reactive::{Instant, TaskHandle, UiReceiver, UiSender, sleep, spawn_local, ui_channel};

use super::player::{Backend, Event, VideoCaps, VideoState};
use super::{VideoFrame, VideoSurface};

/// A generated picture; see [`VideoSource::TestPattern`](super::VideoSource::TestPattern).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TestPattern {
    /// Width of the pictures in pixels.
    pub width: u32,
    /// Height of the pictures in pixels.
    pub height: u32,
    /// Pictures per second (1 to 120).
    pub fps: u32,
    /// How long it lasts; `None` is a live stream (no end, nothing to seek).
    pub duration: Option<Duration>,
}

impl TestPattern {
    /// 320 x 180 at 30 pictures a second, lasting `duration`.
    pub fn new(duration: Duration) -> Self {
        Self {
            width: 320,
            height: 180,
            fps: 30,
            duration: Some(duration),
        }
    }

    /// Like [`new`](Self::new), but never ending and not seekable: a live stream.
    pub fn live() -> Self {
        Self {
            duration: None,
            ..Self::new(Duration::ZERO)
        }
    }

    /// The size of the pictures.
    pub fn size(mut self, width: u32, height: u32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    /// The pictures per second.
    pub fn fps(mut self, fps: u32) -> Self {
        self.fps = fps;
        self
    }

    /// The picture at `position`, limited to the same size as a video surface.
    pub fn frame_at(&self, position: Duration) -> VideoFrame {
        let (w, h) = super::surface::frame_size(self.width, self.height);
        let ms = position.as_millis();
        // The bar shows the progress of a finite video, and runs across for a live one.
        let bar = match self.duration {
            Some(d) if !d.is_zero() => {
                (position.as_secs_f64() / d.as_secs_f64() * f64::from(w)) as u32
            }
            _ => ((ms * 60 / 1000) % u128::from(w)) as u32,
        };
        let bar_width = (w / 80).max(2);
        // A blue that moves between 0 and 255 and back, so a still picture is told from a moving one.
        let phase = (ms / 8 % 512) as u32;
        let blue = if phase < 256 { phase } else { 511 - phase } as u8;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let on_bar = x >= bar.min(w - 1) && x < bar.min(w - 1) + bar_width;
                if on_bar {
                    rgba.extend_from_slice(&[255, 255, 255, 255]);
                } else {
                    rgba.extend_from_slice(&[(x * 255 / w) as u8, (y * 255 / h) as u8, blue, 255]);
                }
            }
        }
        VideoFrame {
            width: w,
            height: h,
            rgba,
        }
    }
}

enum Command {
    Play,
    Pause,
    Seek(Duration),
    SeekToLive,
    Rate(f32),
    Looping(bool),
}

struct Handle {
    commands: UiSender<Command>,
    task: TaskHandle,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.task.abort();
    }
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
    fn seek_to_live(&mut self) {
        let _ = self.commands.send(Command::SeekToLive);
    }
    fn set_volume(&mut self, _: f32) {}
    fn set_rate(&mut self, rate: f32) {
        let _ = self.commands.send(Command::Rate(rate));
    }
    fn set_looping(&mut self, looping: bool) {
        let _ = self.commands.send(Command::Looping(looping));
    }
}

pub(super) fn open(
    pattern: TestPattern,
    surface: &VideoSurface,
    events: UiSender<Event>,
) -> Box<dyn Backend> {
    let (commands, rx) = ui_channel::<Command>();
    let task = spawn_local(run(pattern, surface.clone(), events, rx));
    Box::new(Handle { commands, task })
}

async fn run(
    pattern: TestPattern,
    surface: VideoSurface,
    events: UiSender<Event>,
    mut commands: UiReceiver<Command>,
) {
    let fps = pattern.fps.clamp(1, 120);
    let period = Duration::from_secs_f64(1.0 / f64::from(fps));
    let live = pattern.duration.is_none();
    let send = |event: Event| {
        let _ = events.send(event);
    };
    let (width, height) = super::surface::frame_size(pattern.width, pattern.height);
    send(Event::Size(width, height));
    send(Event::Duration(pattern.duration));
    send(Event::Live(live));
    send(Event::Caps(VideoCaps {
        seekable: !live,
        has_audio: false,
        rate_control: true,
    }));
    let mut position = Duration::ZERO;
    let mut rate = 1.0f32;
    let mut looping = false;
    let mut playing = false;
    let mut ended = false;
    surface.push_frame(pattern.frame_at(position));
    send(Event::Buffered(pattern.duration.unwrap_or_default()));
    send(Event::State(VideoState::Paused));
    let mut last = Instant::now();
    loop {
        // Paused: nothing to do until a command. Playing: a picture every period, and the
        // commands that came meanwhile are taken in between.
        let mut batch = Vec::new();
        if playing {
            sleep(period).await;
            while let Some(c) = commands.try_recv() {
                batch.push(c);
            }
        } else {
            match commands.recv().await {
                Some(c) => batch.push(c),
                None => return,
            }
            while let Some(c) = commands.try_recv() {
                batch.push(c);
            }
            last = Instant::now();
        }
        let now = Instant::now();
        let mut moved = playing;
        if playing {
            let step = now.duration_since(last).mul_f32(rate);
            position = position.saturating_add(step);
        }
        last = now;
        for command in batch {
            match command {
                Command::Play => {
                    if ended {
                        position = Duration::ZERO;
                        ended = false;
                        moved = true;
                    }
                    playing = true;
                    send(Event::State(VideoState::Playing));
                }
                Command::Pause => {
                    playing = false;
                    if !ended {
                        send(Event::State(VideoState::Paused));
                    }
                }
                Command::Seek(to) if !live => {
                    position = to;
                    moved = true;
                    if ended {
                        ended = false;
                        send(Event::State(VideoState::Paused));
                    }
                }
                Command::Seek(_) => {}
                Command::SeekToLive => {}
                Command::Rate(r) => rate = r,
                Command::Looping(l) => looping = l,
            }
        }
        if let Some(total) = pattern.duration
            && position >= total
        {
            if looping && !total.is_zero() {
                position = Duration::from_nanos((position.as_nanos() % total.as_nanos()) as u64);
            } else {
                position = total;
                playing = false;
                ended = true;
                moved = true;
                send(Event::State(VideoState::Ended));
            }
        }
        if moved {
            surface.push_frame(pattern.frame_at(position));
            send(Event::Position(position));
        }
    }
}
