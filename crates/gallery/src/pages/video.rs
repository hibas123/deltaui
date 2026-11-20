//! Video: the player's controls on a generated picture, a live stream and a small clip.

use super::*;
use deltaui::video::{Features, TestPattern, Video, VideoQuality, VideoSource, video_player};
use std::time::Duration;

/// A two second clip (VP8 in WebM, 64 x 36), played from memory: every platform with a player
/// can show it, and the page has something real to decode without a network.
static CLIP: &[u8] = include_bytes!("../../../deltaui/tests/data/clip.webm");

#[derive(Clone, Copy, PartialEq, Debug)]
enum Choice {
    Pattern,
    Live,
    Clip,
    Qualities,
}

/// What the player offers: the app decides.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Preset {
    Full,
    NoGestures,
    Minimal,
    Bare,
}

impl Preset {
    fn features(self) -> Features {
        match self {
            Preset::Full => Features::ALL,
            Preset::NoGestures => {
                Features::ALL
                    - Features::DOUBLE_TAP_SKIP
                    - Features::HOLD_SPEED
                    - Features::SWIPE_SEEK
                    - Features::KEYBOARD
            }
            Preset::Minimal => Features::MINIMAL,
            Preset::Bare => Features::NONE,
        }
    }
}

pub fn video_page() -> impl View {
    let choice = signal(None::<Choice>);
    let preset = signal(Preset::Full);
    page(
        "Video",
        "A video player with controls and gestures: double tap on the sides to skip, press and \
         hold for double speed, drag sideways to seek, a settings menu for speed, quality and \
         looping, keys while the pointer is over it. The app chooses what is offered. The \
         generated sources run everywhere; the clip needs a player on the platform (a browser, \
         GStreamer on Linux, Media Foundation on Windows, MediaPlayer on Android).",
        column((
            segmented(
                Binding::<Option<Choice>>::from(choice),
                [
                    (Some(Choice::Pattern), "Pattern"),
                    (Some(Choice::Live), "Live"),
                    (Some(Choice::Clip), "Clip"),
                    (Some(Choice::Qualities), "Qualities"),
                ],
            ),
            segmented(
                preset,
                [
                    (Preset::Full, "All"),
                    (Preset::NoGestures, "No gestures"),
                    (Preset::Minimal, "Minimal"),
                    (Preset::Bare, "None"),
                ],
            ),
            dynamic(
                move || (choice.get(), preset.get()),
                |(choice, preset)| match choice {
                    None => text("Pick a source to open it.")
                        .style(|s| s.color(theme().text_muted))
                        .into_any(),
                    Some(choice) => player(choice, preset).into_any(),
                },
            ),
        ))
        .style(|s| s.gap(14.0).fill_width()),
    )
}

fn player(choice: Choice, preset: Preset) -> impl View {
    let pattern = |seconds: u64, width: u32| {
        VideoSource::TestPattern(
            TestPattern::new(Duration::from_secs(seconds)).size(width, width * 9 / 16),
        )
    };
    let (v, title) = match choice {
        Choice::Pattern => (Video::open(pattern(60, 640)), "Test pattern"),
        Choice::Live => (
            Video::open(VideoSource::TestPattern(TestPattern::live().size(640, 360))),
            "Live",
        ),
        Choice::Clip => (Video::open(VideoSource::bytes(CLIP.to_vec())), "Clip"),
        // Three sources of the same video, as a server would have them in several sizes.
        Choice::Qualities => (
            Video::open_qualities(vec![
                VideoQuality::new("720p", pattern(60, 1280)),
                VideoQuality::new("360p", pattern(60, 640)),
                VideoQuality::new("180p", pattern(60, 320)),
            ]),
            "Qualities",
        ),
    };
    video_player(&v)
        .title(title)
        .features(preset.features())
        .style(|s| {
            s.fill_width()
                .max_width(720.0)
                .aspect_ratio(16.0 / 9.0)
                .radius(8.0)
        })
}
