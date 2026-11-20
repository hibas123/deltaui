//! The video player widget: its controls, gestures and keys, and the features an app can turn
//! off, on the generated test pattern (which runs on the test clock).
#![cfg(feature = "video")]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use deltaui::prelude::*;
use deltaui::testing::Harness;
use deltaui::video::{
    Features, TestPattern, Video, VideoQuality, VideoSource, VideoState, video_player,
};
use kurbo::Point;

const SECS: fn(u64) -> Duration = Duration::from_secs;
const WAIT: Duration = Duration::from_secs(5);

fn pattern(seconds: u64, width: u32) -> VideoSource {
    VideoSource::TestPattern(TestPattern::new(SECS(seconds)).size(width, width * 9 / 16))
}

type Slot = Rc<RefCell<Option<Video>>>;

/// A 400 x 225 player on `video` with `features`.
fn player(video: impl FnOnce() -> Video + 'static, features: Features) -> (Harness, Video) {
    let slot: Slot = Rc::default();
    let out = slot.clone();
    let mut h = Harness::with_size(400, 225, move || {
        let v = video();
        *out.borrow_mut() = Some(v.clone());
        video_player(&v)
            .features(features)
            .style(|s| s.size(400.0, 225.0))
    });
    let v = slot.borrow().clone().unwrap();
    h.pump_until(WAIT, |_| v.state().get() != VideoState::Opening);
    (h, v)
}

fn clip() -> Video {
    Video::open(pattern(60, 64))
}

#[test]
fn the_default_player_has_the_usual_controls() {
    let (h, _v) = player(clip, Features::ALL);
    for label in [
        "Play or pause",
        "Fullscreen",
        "Settings",
        "Forward 10 seconds",
    ] {
        assert!(h.find_label(label).is_some(), "{label} is missing");
    }
    // No sound in a test pattern: no volume control.
    assert!(h.find_label("Mute").is_none());
    assert!(h.find_text("0:00 / 1:00").is_some());
}

#[test]
fn the_play_button_plays_and_pauses() {
    let (mut h, v) = player(clip, Features::ALL);
    h.click(h.find_label("Play or pause").unwrap());
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Playing);
    h.click(h.find_label("Play or pause").unwrap());
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Paused);
}

#[test]
fn the_app_picks_what_is_offered() {
    let (h, _v) = player(clip, Features::MINIMAL);
    assert!(h.find_label("Play or pause").is_some());
    for label in ["Fullscreen", "Settings", "Forward 10 seconds", "Mute"] {
        assert!(h.find_label(label).is_none(), "{label} should be off");
    }
    let (h, _v) = player(
        clip,
        Features::ALL - Features::FULLSCREEN - Features::SKIP_BUTTONS,
    );
    assert!(h.find_label("Settings").is_some());
    assert!(h.find_label("Fullscreen").is_none());
    assert!(h.find_label("Forward 10 seconds").is_none());
    let (h, _v) = player(clip, Features::NONE);
    assert!(h.find_label("Play or pause").is_none());
    assert!(h.find_label("Settings").is_none());
}

#[test]
fn a_live_stream_has_no_seek_controls() {
    let (h, _v) = player(
        || Video::open(VideoSource::TestPattern(TestPattern::live().size(64, 36))),
        Features::ALL,
    );
    assert!(h.find_label("Play or pause").is_some());
    assert!(h.find_label("Forward 10 seconds").is_none());
    assert!(h.find_label("Jump to live").is_some());
    assert!(h.find_text("0:00 / 0:00").is_none());
}

#[test]
fn the_skip_buttons_jump() {
    let (mut h, v) = player(clip, Features::ALL);
    h.click(h.find_label("Forward 10 seconds").unwrap());
    h.pump_until(WAIT, |_| v.position().get() >= SECS(10));
    h.click(h.find_label("Back 10 seconds").unwrap());
    h.pump_until(WAIT, |_| v.position().get() < SECS(1));
}

#[test]
fn a_double_click_on_a_side_skips() {
    let (mut h, v) = player(clip, Features::ALL);
    // The right third, away from the controls at the bottom.
    h.double_click_at(Point::new(360.0, 60.0));
    h.pump_until(WAIT, |_| v.position().get() >= SECS(10));
    // Another double click goes on from where it is, and the first click did not leave the
    // video playing.
    assert_ne!(v.state().get(), VideoState::Playing);
    h.double_click_at(Point::new(40.0, 60.0));
    h.pump_until(WAIT, |_| v.position().get() < SECS(1));
    assert_ne!(v.state().get(), VideoState::Playing);
}

#[test]
fn double_tap_skipping_can_be_turned_off() {
    let (mut h, v) = player(clip, Features::ALL - Features::DOUBLE_TAP_SKIP);
    h.double_click_at(Point::new(360.0, 60.0));
    h.animate(300);
    assert!(v.position().get() < SECS(1));
}

#[test]
fn a_click_on_the_picture_plays_and_pauses() {
    let (mut h, v) = player(clip, Features::ALL);
    h.click_at(Point::new(200.0, 60.0));
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Playing);
    h.click_at(Point::new(200.0, 60.0));
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Paused);
}

#[test]
fn holding_speeds_up_until_release() {
    let (mut h, v) = player(clip, Features::ALL);
    v.play();
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Playing);
    h.touch_down(1, Point::new(200.0, 60.0));
    h.animate(700);
    assert_eq!(v.rate().get(), 2.0);
    assert!(h.find_text("2×  ▶▶").is_some());
    // Moving a little while holding does not end it.
    h.touch_move(1, Point::new(215.0, 66.0));
    assert_eq!(v.rate().get(), 2.0);
    h.touch_up(1, Point::new(215.0, 66.0));
    h.animate(50);
    assert_eq!(v.rate().get(), 1.0);
    assert!(h.find_text("2×  ▶▶").is_none());
}

#[test]
fn holding_can_be_turned_off_or_set_to_another_speed() {
    let (mut h, v) = player(clip, Features::ALL - Features::HOLD_SPEED);
    h.touch_down(1, Point::new(200.0, 60.0));
    h.animate(700);
    assert_eq!(v.rate().get(), 1.0);
    h.touch_up(1, Point::new(200.0, 60.0));

    let slot: Slot = Rc::default();
    let out = slot.clone();
    let mut h = Harness::with_size(400, 225, move || {
        let v = clip();
        *out.borrow_mut() = Some(v.clone());
        video_player(&v)
            .hold_speed(3.0)
            .style(|s| s.size(400.0, 225.0))
    });
    let v = slot.borrow().clone().unwrap();
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Paused);
    h.touch_down(1, Point::new(200.0, 60.0));
    h.animate(700);
    assert_eq!(v.rate().get(), 3.0);
    h.touch_up(1, Point::new(200.0, 60.0));
}

#[test]
fn dragging_sideways_seeks() {
    let (mut h, v) = player(clip, Features::ALL);
    h.touch_down(1, Point::new(100.0, 60.0));
    for x in [120.0, 160.0, 220.0, 300.0] {
        h.touch_move(1, Point::new(x, 62.0));
    }
    // A target shows while dragging: a full width is worth 90 s, or the whole video when it is
    // shorter (here 60 s), so 200 px of 400 is 30 s.
    h.animate(16);
    // (The control bar still shows where the video is.)
    assert_eq!(h.find_texts("0:30 / 1:00").len(), 1, "{:?}", h.all_texts());
    assert!(h.find_text("0:00 / 1:00").is_some());
    h.touch_up(1, Point::new(300.0, 62.0));
    h.pump_until(WAIT, |_| v.position().get() >= SECS(29));
    // The target is gone; what is left is the time of the control bar.
    h.animate(16);
    assert_eq!(h.find_texts("0:30 / 1:00").len(), 1);
}

#[test]
fn keys_work_while_the_pointer_is_over_the_player() {
    let (mut h, v) = player(clip, Features::ALL);
    // Not over the player: nothing happens.
    h.press_char(" ", Default::default());
    h.animate(100);
    assert_eq!(v.state().get(), VideoState::Paused);
    h.mouse_move(Point::new(200.0, 60.0));
    h.press_char(" ", Default::default());
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Playing);
    h.press_char("l", Default::default());
    h.pump_until(WAIT, |_| v.position().get() >= SECS(10));
    h.press_char("5", Default::default());
    h.pump_until(WAIT, |_| v.position().get() >= SECS(29));
    h.press_char(">", Default::default());
    assert_eq!(v.rate().get(), 1.25);
    h.press_char("<", Default::default());
    h.press_char("<", Default::default());
    assert_eq!(v.rate().get(), 0.75);
}

#[test]
fn keys_can_be_turned_off() {
    let (mut h, v) = player(clip, Features::ALL - Features::KEYBOARD);
    h.mouse_move(Point::new(200.0, 60.0));
    h.press_char(" ", Default::default());
    h.animate(100);
    assert_eq!(v.state().get(), VideoState::Paused);
}

#[test]
fn the_controls_hide_while_playing_and_come_back_on_a_tap() {
    let (mut h, v) = player(clip, Features::ALL);
    v.play();
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Playing);
    assert!(h.find_label("Play or pause").is_some());
    h.animate(3500);
    assert!(h.find_label("Play or pause").is_none(), "hidden when idle");
    // A tap of a finger shows them again, and the video keeps playing.
    h.touch_down(1, Point::new(200.0, 60.0));
    h.touch_up(1, Point::new(200.0, 60.0));
    h.animate(50);
    assert!(h.find_label("Play or pause").is_some());
    assert_eq!(v.state().get(), VideoState::Playing);
    // Paused: they stay.
    v.pause();
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Paused);
    h.animate(5000);
    assert!(h.find_label("Play or pause").is_some());
}

#[test]
fn auto_hide_can_be_turned_off() {
    let (mut h, v) = player(clip, Features::ALL - Features::AUTO_HIDE);
    v.play();
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Playing);
    h.animate(6000);
    assert!(h.find_label("Play or pause").is_some());
}

#[test]
fn the_settings_menu_sets_speed_and_looping() {
    let (mut h, v) = player(clip, Features::ALL);
    h.click(h.find_label("Settings").unwrap());
    h.animate(50);
    h.click_text("1.5×");
    assert_eq!(v.rate().get(), 1.5);
    h.click(h.find_role(accesskit::Role::Switch)[0]);
    assert!(v.looping().get());
    // No quality choice for a video with one source.
    assert!(h.find_text("Quality").is_none());
}

#[test]
fn another_quality_takes_over_where_the_first_was() {
    let (mut h, v) = player(
        || {
            Video::open_qualities(vec![
                VideoQuality::new("720p", pattern(60, 128)),
                VideoQuality::new("360p", pattern(60, 64)),
            ])
        },
        Features::ALL,
    );
    assert_eq!(v.size().get(), Some((128, 72)));
    v.set_volume(0.5);
    v.set_rate(1.5);
    v.play();
    h.pump_until(WAIT, |_| v.position().get() >= SECS(2));
    h.click(h.find_label("Settings").unwrap());
    h.animate(50);
    h.click_text("360p");
    assert_eq!(v.quality().get(), 1);
    h.pump_until(WAIT, |_| {
        v.size().get() == Some((64, 36)) && v.state().get() == VideoState::Playing
    });
    assert!(v.position().get() >= SECS(2), "{:?}", v.position().get());
    assert_eq!(v.volume().get(), 0.5);
    assert_eq!(v.rate().get(), 1.5);
}

#[test]
fn switching_a_paused_video_keeps_it_paused() {
    let v = Rc::new(RefCell::new(None::<Video>));
    let out = v.clone();
    let mut h = Harness::with_size(100, 60, move || {
        let video = Video::open_qualities(vec![
            VideoQuality::new("a", pattern(60, 128)),
            VideoQuality::new("b", pattern(60, 64)),
        ]);
        *out.borrow_mut() = Some(video.clone());
        deltaui::video::video(&video)
    });
    let v = v.borrow().clone().unwrap();
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Paused);
    v.seek(SECS(7));
    h.pump_until(WAIT, |_| v.position().get() >= SECS(7));
    v.set_quality(1);
    h.pump_until(WAIT, |_| v.size().get() == Some((64, 36)));
    h.pump_until(WAIT, |_| v.position().get() >= SECS(7));
    assert_eq!(v.state().get(), VideoState::Paused);
    // Unknown index and the same quality again: nothing.
    v.set_quality(9);
    v.set_quality(1);
    h.animate(100);
    assert_eq!(v.state().get(), VideoState::Paused);
    assert_eq!(v.quality().get(), 1);
}

#[test]
fn a_video_without_qualities_has_none_to_choose() {
    let v = Rc::new(RefCell::new(None::<Video>));
    let out = v.clone();
    let _h = Harness::new(move || {
        let video = Video::open_qualities(Vec::new());
        *out.borrow_mut() = Some(video.clone());
        deltaui::video::video(&video)
    });
    let v = v.borrow().clone().unwrap();
    assert!(matches!(v.state().get(), VideoState::Error(_)));
    assert!(v.qualities().is_empty());
}

#[test]
fn the_title_and_next_previous_buttons_show_when_given() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let (l1, l2) = (log.clone(), log.clone());
    let slot: Slot = Rc::default();
    let out = slot.clone();
    let mut h = Harness::with_size(400, 225, move || {
        let v = clip();
        *out.borrow_mut() = Some(v.clone());
        video_player(&v)
            .title("Episode 10")
            .on_next(move || l1.borrow_mut().push("next"))
            .on_previous(move || l2.borrow_mut().push("previous"))
            .style(|s| s.size(400.0, 225.0))
    });
    let v = slot.borrow().clone().unwrap();
    h.pump_until(WAIT, |_| v.state().get() == VideoState::Paused);
    assert!(h.find_text("Episode 10").is_some());
    h.click(h.find_label("Next").unwrap());
    h.click(h.find_label("Previous").unwrap());
    assert_eq!(*log.borrow(), ["next", "previous"]);
    // Off when not given or when the feature is off.
    let (h, _v) = player(clip, Features::ALL);
    assert!(h.find_label("Next").is_none());
}

#[test]
fn fullscreen_follows_the_apps_signal() {
    let fs = signal(false);
    let mut h = Harness::with_size(400, 225, move || {
        let v = clip();
        video_player(&v)
            .fullscreen(fs)
            .style(|s| s.size(400.0, 225.0))
    });
    h.pump_settled();
    h.click(h.find_label("Fullscreen").unwrap());
    assert!(fs.get());
    h.click(h.find_label("Fullscreen").unwrap());
    assert!(!fs.get());
}

#[test]
fn features_combine_and_print() {
    let f = Features::PLAY_PAUSE | Features::TIME;
    assert!(f.contains(Features::TIME) && !f.contains(Features::SEEK_BAR));
    assert!(!(f - Features::TIME).contains(Features::TIME));
    assert!(Features::NONE.is_empty() && !Features::ALL.is_empty());
    assert_eq!(format!("{f:?}"), "Features(PLAY_PAUSE | TIME)");
    assert!(Features::ALL.contains(Features::MINIMAL));
}
