//! Video: the surface, the player's controls and signals (on the generated test pattern, which
//! runs on the test clock), and the picture in the view.
#![cfg(feature = "video")]

use std::time::Duration;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::video::{
    TestPattern, Video, VideoCaps, VideoError, VideoFrame, VideoSource, VideoState, VideoSurface,
    video,
};

fn solid(w: u32, h: u32, rgba: [u8; 4]) -> VideoFrame {
    VideoFrame {
        width: w,
        height: h,
        rgba: rgba.repeat((w * h) as usize),
    }
}

const SECS: fn(u64) -> Duration = Duration::from_secs;
const LONG: Duration = Duration::from_secs(5);

fn pattern(seconds: u64) -> VideoSource {
    VideoSource::TestPattern(TestPattern::new(SECS(seconds)).size(64, 36))
}

/// A harness that holds a video the test can reach.
fn with_video(source: VideoSource) -> (Harness, std::rc::Rc<std::cell::RefCell<Option<Video>>>) {
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let out = slot.clone();
    let h = Harness::with_size(200, 120, move || {
        let v = Video::open(source);
        *out.borrow_mut() = Some(v.clone());
        video(&v).style(|s| s.size(200.0, 120.0))
    });
    (h, slot)
}

fn solid_sized(w: u32, h: u32, px: [u8; 4]) -> VideoFrame {
    VideoFrame {
        width: w,
        height: h,
        rgba: px.repeat(w as usize * h as usize),
    }
}

#[test]
fn a_surface_takes_only_whole_frames() {
    let surface = VideoSurface::new();
    assert_eq!(surface.size(), None);
    assert!(!surface.push_frame(VideoFrame {
        width: 2,
        height: 2,
        rgba: vec![0; 15],
    }));
    assert!(!surface.push_frame(solid(0, 4, [0; 4])));
    assert!(!surface.push_frame(VideoFrame {
        width: u32::MAX,
        height: u32::MAX,
        rgba: vec![],
    }));
    assert_eq!(surface.frame_count(), 0);
    assert!(surface.push_frame(solid(4, 2, [1, 2, 3, 255])));
    assert_eq!(surface.size(), Some((4, 2)));
    assert_eq!(surface.frame_count(), 1);
    surface.clear();
    assert_eq!(surface.size(), None);
}

#[test]
fn pictures_above_4k_are_scaled_down() {
    use deltaui::video::MAX_VIDEO_SIDE;
    let surface = VideoSurface::new();
    // DCI 4K, a bit wider than UHD.
    assert!(surface.push_frame(solid_sized(4096, 2160, [9, 8, 7, 255])));
    assert_eq!(surface.size(), Some((MAX_VIDEO_SIDE, 2025)));
    // Portrait: the long side is the height.
    assert!(surface.push_frame(solid_sized(2160, 4096, [9, 8, 7, 255])));
    assert_eq!(surface.size(), Some((2025, MAX_VIDEO_SIDE)));
    // UHD itself is kept as it is.
    assert!(surface.push_frame(solid_sized(3840, 2160, [1, 2, 3, 255])));
    assert_eq!(surface.size(), Some((3840, 2160)));
}

#[test]
fn the_view_shows_the_latest_frame() {
    let surface = VideoSurface::new();
    let s = surface.clone();
    let mut h = Harness::with_size(40, 40, move || {
        video(&s).fit(Fit::Stretch).style(|st| st.size(40.0, 40.0))
    });
    // Nothing yet: transparent over the window's background.
    let empty = h.render();
    surface.push_frame(solid(8, 8, [255, 0, 0, 255]));
    h.pump();
    let red = h.render();
    assert_eq!(red.get_pixel(20, 20).0, [255, 0, 0, 255]);
    assert_ne!(red.get_pixel(20, 20), empty.get_pixel(20, 20));
    // Another frame, from another thread, replaces it.
    let s = surface.clone();
    std::thread::spawn(move || {
        s.push_frame(solid(8, 8, [0, 0, 255, 255]));
    })
    .join()
    .unwrap();
    h.pump_until(LONG, |h| h.render().get_pixel(20, 20).0 == [0, 0, 255, 255]);
}

#[test]
fn a_test_pattern_plays_to_its_end() {
    let (mut h, video) = with_video(pattern(2));
    let v = video.borrow().clone().unwrap();
    h.pump_until(LONG, |_| v.state().get() == VideoState::Paused);
    assert_eq!(v.duration().get(), Some(SECS(2)));
    assert_eq!(v.size().get(), Some((64, 36)));
    assert_eq!(
        v.caps().get(),
        VideoCaps {
            seekable: true,
            has_audio: false,
            rate_control: true
        }
    );
    assert!(!v.is_live().get());
    assert_eq!(v.position().get(), Duration::ZERO);

    v.play();
    h.pump_until(LONG, |_| v.state().get() == VideoState::Playing);
    h.pump_until(LONG, |_| v.position().get() > Duration::from_millis(500));
    v.pause();
    h.pump_until(LONG, |_| v.state().get() == VideoState::Paused);
    let held = v.position().get();
    for _ in 0..10 {
        h.pump_until(LONG, |_| true);
        deltaui::reactive::advance_clock(Duration::from_millis(100));
    }
    assert_eq!(
        v.position().get(),
        held,
        "paused: the position stands still"
    );

    v.play();
    h.pump_until(LONG, |_| v.state().get() == VideoState::Ended);
    assert_eq!(v.position().get(), SECS(2));
    // Play after the end starts over.
    v.play();
    h.pump_until(LONG, |_| v.state().get() == VideoState::Playing);
    assert!(v.position().get() < SECS(1));
}

#[test]
fn seek_clamps_and_rate_changes_the_speed() {
    let (mut h, video) = with_video(pattern(10));
    let v = video.borrow().clone().unwrap();
    h.pump_until(LONG, |_| v.caps().get().seekable);
    v.seek(SECS(4));
    h.pump_until(LONG, |_| v.position().get() == SECS(4));
    v.seek(SECS(99));
    h.pump_until(LONG, |_| v.position().get() == SECS(10));
    // Seeking to the end ends it; seeking back pauses it at the new place, ready to play.
    h.pump_until(LONG, |_| v.state().get() == VideoState::Ended);
    v.seek(SECS(1));
    h.pump_until(LONG, |_| v.position().get() == SECS(1));
    assert_eq!(v.state().get(), VideoState::Paused);

    v.set_rate(100.0);
    assert_eq!(v.rate().get(), 4.0);
    v.set_volume(7.0);
    assert_eq!(v.volume().get(), 1.0);
    v.set_volume(f32::NAN);
    assert_eq!(v.volume().get(), 1.0);
}

#[test]
fn a_looping_video_starts_over() {
    let (mut h, video) = with_video(pattern(1));
    let v = video.borrow().clone().unwrap();
    h.pump_until(LONG, |_| v.caps().get().seekable);
    v.set_looping(true);
    v.play();
    h.pump_until(LONG, |_| v.position().get() > Duration::from_millis(600));
    h.pump_until(LONG, |_| v.position().get() < Duration::from_millis(400));
    assert_eq!(v.state().get(), VideoState::Playing);
}

#[test]
fn a_live_stream_has_no_end_and_no_seeking() {
    let (mut h, video) = with_video(VideoSource::TestPattern(TestPattern::live().size(32, 18)));
    let v = video.borrow().clone().unwrap();
    h.pump_until(LONG, |_| v.state().get() == VideoState::Paused);
    assert!(v.is_live().get());
    assert_eq!(v.duration().get(), None);
    assert!(!v.caps().get().seekable);
    v.play();
    h.pump_until(LONG, |_| v.position().get() > SECS(1));
    let before = v.position().get();
    v.seek(Duration::ZERO);
    h.pump_until(LONG, |_| v.position().get() > before);
    assert_eq!(v.state().get(), VideoState::Playing);
}

#[test]
fn sources_that_cannot_play_report_an_error() {
    for source in [
        VideoSource::file("/nonexistent.mp4"),
        VideoSource::url("https://example.com/live.m3u8").header("Authorization", "x"),
        VideoSource::bytes(vec![0u8; 4]),
    ] {
        let (mut h, video) = with_video(source);
        let v = video.borrow().clone().unwrap();
        h.pump_until(LONG, |_| v.state().get() != VideoState::Opening);
        // Linux (with GStreamer) and Windows have players: these sources fail there instead.
        if cfg!(any(target_os = "linux", target_os = "windows")) {
            assert!(matches!(v.state().get(), VideoState::Error(_)));
        } else {
            assert_eq!(v.state().get(), VideoState::Error(VideoError::Unsupported));
        }
        // The controls are harmless.
        v.play();
        v.seek(SECS(1));
        v.toggle();
    }
}

#[test]
fn app_pushed_frames_play_through_the_same_view() {
    let surface = VideoSurface::new();
    let source = VideoSource::Frames(surface.clone());
    let (mut h, video) = with_video(source);
    let v = video.borrow().clone().unwrap();
    h.pump_until(LONG, |_| v.state().get() == VideoState::Playing);
    assert!(!v.caps().get().seekable);
    surface.push_frame(solid(16, 9, [0, 255, 0, 255]));
    h.pump_until(LONG, |_| {
        v.size().get() == Some((16, 9)) || v.surface().size() == Some((16, 9))
    });
    assert_eq!(v.surface().frame_count(), 1);
    h.pump();
    let img = h.render();
    assert_eq!(img.get_pixel(100, 60).0[1], 255);
}

#[test]
fn the_picture_is_the_same_on_the_gpu() {
    let surface = VideoSurface::new();
    let s = surface.clone();
    let mut h = Harness::with_size(64, 64, move || {
        video(&s).fit(Fit::Stretch).style(|st| st.size(64.0, 64.0))
    });
    let mut pixels = Vec::new();
    for y in 0..16u32 {
        for x in 0..16u32 {
            pixels.extend_from_slice(&[(x * 16) as u8, (y * 16) as u8, 90, 255]);
        }
    }
    surface.push_frame(VideoFrame {
        width: 16,
        height: 16,
        rgba: pixels,
    });
    h.pump();
    let cpu = h.render();
    let Some(gpu) = h.render_gpu() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let mut worst = 0u8;
    for (p, q) in cpu.pixels().zip(gpu.pixels()) {
        for c in 0..4 {
            worst = worst.max(p.0[c].abs_diff(q.0[c]));
        }
    }
    assert!(
        worst <= 8,
        "the GPU picture differs from the CPU's by {worst}"
    );
}

#[test]
fn the_gpu_texture_follows_new_pictures_and_sizes() {
    let surface = VideoSurface::new();
    let s = surface.clone();
    let mut h = Harness::with_size(32, 32, move || {
        video(&s).fit(Fit::Stretch).style(|st| st.size(32.0, 32.0))
    });
    let centre = |image: Option<image::RgbaImage>| image.map(|i| i.get_pixel(16, 16).0);
    let shown = |h: &mut Harness, frame: VideoFrame| {
        surface.push_frame(frame);
        h.pump();
        centre(h.render_gpu())
    };
    let Some(red) = shown(&mut h, solid(8, 8, [255, 0, 0, 255])) else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    assert_eq!(red, [255, 0, 0, 255]);
    // The same size: the texture is written again.
    assert_eq!(
        shown(&mut h, solid(8, 8, [0, 255, 0, 255])),
        Some([0, 255, 0, 255])
    );
    assert_eq!(
        shown(&mut h, solid(8, 8, [0, 0, 255, 255])),
        Some([0, 0, 255, 255])
    );
    // Another size: the texture is made again.
    assert_eq!(
        shown(&mut h, solid(16, 4, [255, 255, 0, 255])),
        Some([255, 255, 0, 255])
    );
}

#[test]
fn generated_frames_bound_dimensions_before_allocating() {
    let frame = TestPattern::live()
        .size(u32::MAX, 1)
        .frame_at(Duration::MAX);
    assert_eq!((frame.width, frame.height), (3840, 1));
    assert_eq!(frame.rgba.len(), 3840 * 4);
}
