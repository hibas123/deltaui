//! The native players (Linux: GStreamer, loaded at run time; Windows: Media Foundation) on a
//! small clip: 64 x 36, two seconds (WebM on Linux, H.264 in MP4 on Windows). Every test returns
//! early where the player or its decoder is missing.
#![cfg(all(feature = "video", any(target_os = "linux", target_os = "windows")))]

use std::cell::RefCell;
#[cfg(target_os = "linux")]
use std::io::{Read, Write};
#[cfg(target_os = "linux")]
use std::net::TcpListener;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::video::{Video, VideoError, VideoSource, VideoState, video};

const WAIT: Duration = Duration::from_secs(15);

fn clip() -> PathBuf {
    let name = if cfg!(target_os = "windows") {
        "clip.mp4"
    } else {
        "clip.webm"
    };
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

fn open(source: VideoSource) -> (Harness, Video) {
    let slot = Rc::new(RefCell::new(None));
    let out = slot.clone();
    let h = Harness::with_size(128, 72, move || {
        let v = Video::open(source);
        *out.borrow_mut() = Some(v.clone());
        video(&v).fit(Fit::Stretch).style(|s| s.size(128.0, 72.0))
    });
    let v = slot.borrow().clone().unwrap();
    (h, v)
}

/// Waits until the video is open. `None` where GStreamer is not usable here.
fn opened(source: VideoSource) -> Option<(Harness, Video)> {
    let (mut h, v) = open(source);
    h.pump_until(WAIT, |_| v.state().get() != VideoState::Opening);
    match v.state().get() {
        VideoState::Error(VideoError::Unsupported) => {
            eprintln!("no GStreamer: skipped");
            None
        }
        VideoState::Error(e) => panic!("the clip does not open: {e}"),
        _ => {
            // A network source can be "open" a moment before its first picture, and so before
            // its size is known.
            h.pump_until(WAIT, |_| v.size().get().is_some());
            Some((h, v))
        }
    }
}

#[test]
fn a_file_opens_paused_with_its_first_picture() {
    let Some((mut h, v)) = opened(VideoSource::file(clip())) else {
        return;
    };
    assert_eq!(v.state().get(), VideoState::Paused);
    assert_eq!(v.size().get(), Some((64, 36)));
    let secs = v
        .duration()
        .get()
        .expect("a file has a length")
        .as_secs_f64();
    assert!((1.9..2.1).contains(&secs), "duration {secs}");
    let caps = v.caps().get();
    assert!(caps.seekable && caps.rate_control);
    // Windows' engine does not say cheaply whether there is sound: it reports true.
    #[cfg(target_os = "linux")]
    assert!(!caps.has_audio);
    assert!(!v.is_live().get());
    // The preroll picture is on the surface, and in the view.
    h.pump_until(WAIT, |_| v.surface().frame_count() > 0);
    let image = h.render();
    let [_, _, _, a] = image.get_pixel(64, 36).0;
    assert_eq!(a, 255);
}

#[cfg(target_os = "linux")]
#[test]
fn a_clip_with_sound_says_so() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/clip_av.webm");
    let Some((_h, v)) = opened(VideoSource::file(path)) else {
        return;
    };
    assert!(v.caps().get().has_audio);
    v.set_volume(0.0);
}

#[test]
fn it_plays_to_the_end_and_starts_over() {
    let Some((mut h, v)) = opened(VideoSource::file(clip())) else {
        return;
    };
    v.play();
    h.pump_until(WAIT, |_| v.position().get() > Duration::from_millis(400));
    assert_eq!(v.state().get(), VideoState::Playing);
    let before = v.surface().frame_count();
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Ended);
    assert!(
        v.surface().frame_count() > before + 10,
        "pictures kept coming"
    );
    let end = v.position().get();
    assert!(end >= Duration::from_millis(1900), "ended at {end:?}");
    v.play();
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Playing);
    h.pump_until(WAIT, |_| v.position().get() < Duration::from_secs(1));
}

#[test]
fn seek_pause_and_loop() {
    let Some((mut h, v)) = opened(VideoSource::file(clip())) else {
        return;
    };
    v.seek(Duration::from_millis(1500));
    h.pump_until(WAIT, |_| v.position().get() >= Duration::from_millis(1400));
    assert_eq!(v.state().get(), VideoState::Paused);
    let held = v.position().get();
    v.pause();
    for _ in 0..30 {
        h.pump_until(WAIT, |_| true);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        v.position().get().abs_diff(held) < Duration::from_millis(150),
        "paused, but the position moved"
    );
    v.set_looping(true);
    v.play();
    // 0.5 s remain: it passes the end and comes back to the start without ending.
    h.pump_until(WAIT, |_| v.position().get() > Duration::from_millis(1800));
    h.pump_until(WAIT, |_| v.position().get() < Duration::from_millis(900));
    assert_eq!(v.state().get(), VideoState::Playing);
}

#[test]
fn bytes_play_too() {
    let data = std::fs::read(clip()).unwrap();
    let Some((_h, v)) = opened(VideoSource::bytes(data)) else {
        return;
    };
    assert_eq!(v.size().get(), Some((64, 36)));
}

#[cfg(target_os = "linux")]
#[test]
fn bytes_and_urls_play_too() {
    let data = std::fs::read(clip()).unwrap();
    let Some((_h, v)) = opened(VideoSource::bytes(data.clone())) else {
        return;
    };
    assert_eq!(v.size().get(), Some((64, 36)));

    // A tiny HTTP server for the clip, with the header it is asked to send.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (seen_tx, seen_rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (mut stream, data, seen) = (stream, data.clone(), seen_tx.clone());
            std::thread::spawn(move || {
                let mut request = vec![0u8; 4096];
                let n = stream.read(&mut request).unwrap_or(0);
                let text = String::from_utf8_lossy(&request[..n]).into_owned();
                let _ = seen.send(text.clone());
                // Like a real file server: byte ranges are answered, so the clip can be seeked.
                let range = text
                    .lines()
                    .find_map(|l| {
                        l.to_lowercase()
                            .strip_prefix("range: bytes=")
                            .map(String::from)
                    })
                    .and_then(|r| {
                        let (a, b) = r.trim().split_once('-')?;
                        let start: usize = a.parse().ok()?;
                        let end = b.parse().ok().unwrap_or(data.len() - 1);
                        Some((start, end.min(data.len() - 1)))
                    });
                let (head, body) = match range {
                    Some((a, b)) if a <= b => (
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Type: video/webm\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len(),
                            b - a + 1
                        ),
                        &data[a..=b],
                    ),
                    _ => (
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: video/webm\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len()
                        ),
                        &data[..],
                    ),
                };
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
            });
        }
    });
    let url = format!("http://127.0.0.1:{port}/clip.webm");
    let source = VideoSource::url(url).header("X-Deltaui-Test", "yes");
    let Some((_h, v)) = opened(source) else {
        return;
    };
    assert_eq!(v.size().get(), Some((64, 36)));
    let requests: Vec<String> = seen_rx.try_iter().collect();
    assert!(
        requests
            .iter()
            .any(|r| r.to_lowercase().contains("x-deltaui-test: yes")),
        "the header went with the request: {requests:?}"
    );
}

#[test]
fn a_missing_file_is_an_error_that_says_so() {
    let (mut h, v) = open(VideoSource::file("/nonexistent/clip.webm"));
    h.pump_until(WAIT, |_| v.state().get() != VideoState::Opening);
    if v.state().get() == VideoState::Error(VideoError::Unsupported) {
        eprintln!("no GStreamer: skipped");
        return;
    }
    let VideoState::Error(VideoError::Failed(why)) = v.state().get() else {
        panic!("{:?}", v.state().get());
    };
    assert!(why.contains("nonexistent"), "{why}");
    // Garbage that is not a video fails too, and does not hang.
    let (mut h, v) = open(VideoSource::bytes(vec![7u8; 2048]));
    h.pump_until(WAIT, |_| v.state().get() != VideoState::Opening);
    assert!(matches!(v.state().get(), VideoState::Error(_)));
}

/// CPU time of this process (user + system) in seconds, from /proc.
#[cfg(target_os = "linux")]
fn cpu_seconds() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    let rest = &stat[stat.rfind(')').unwrap() + 2..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    (f[11].parse::<f64>().unwrap() + f[12].parse::<f64>().unwrap()) / 100.0
}

/// A benchmark, not a test: `DELTAUI_BENCH_CLIP=clip.mp4 cargo test --release --test
/// video_native -- --ignored --nocapture bench`. Plays the clip for a few seconds and reports
/// the pictures delivered per second and the CPU use.
#[cfg(target_os = "linux")]
#[test]
#[ignore]
fn bench_playback() {
    let Ok(path) = std::env::var("DELTAUI_BENCH_CLIP") else {
        return;
    };
    let Some((mut h, v)) = opened(VideoSource::file(path)) else {
        return;
    };
    let before = v.surface().frame_count();
    let cpu = cpu_seconds();
    v.set_volume(0.0);
    let start = std::time::Instant::now();
    v.play();
    let limit = Duration::from_secs(
        std::env::var("DELTAUI_BENCH_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(15),
    );
    h.pump_until(limit + Duration::from_secs(10), |_| {
        start.elapsed() >= limit
            || matches!(v.state().get(), VideoState::Ended | VideoState::Error(_))
    });
    let wall = start.elapsed().as_secs_f64();
    let (w, hh) = v.surface().size().unwrap_or((0, 0));
    let frames = v.surface().frame_count() - before;
    let cpu = cpu_seconds() - cpu;
    println!(
        "bench: {w}x{hh}, {frames} pictures in {wall:.2}s = {:.1} pictures/s, {:.2} cpu-s ({:.0}% of one core), state {:?}",
        frames as f64 / wall,
        cpu,
        cpu / wall * 100.0,
        v.state().get()
    );
    // What one push costs: the copy into a surface (no decoding).
    use deltaui::video::{VideoFrame, VideoSurface};
    let (w, hh) = (3840u32, 2160u32);
    let frame = VideoFrame {
        width: w,
        height: hh,
        rgba: vec![7; w as usize * hh as usize * 4],
    };
    let surface = VideoSurface::new();
    let t = std::time::Instant::now();
    for _ in 0..30 {
        surface.push_frame(frame.clone());
    }
    println!(
        "bench: clone + push_frame {:.2} ms",
        t.elapsed().as_secs_f64() * 1000.0 / 30.0
    );
}
