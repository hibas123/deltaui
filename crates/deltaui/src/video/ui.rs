//! [`video_player`]: a video with the controls and gestures people expect of a player, each of
//! which the app can switch off.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use deltaui_reactive::{Binding, Instant, Signal, effect, timeout};
use kurbo::{Point, Vec2};
use peniko::Color;
use ui_events::keyboard::{Key, KeyState, NamedKey};

use super::seekbar::seek_bar;
use super::{Features, Video, VideoState, video};
use crate::control::show;
use crate::layout::UnitPoint;
use crate::theme::theme_peek;
use crate::tree::with_tree;
use crate::view::{Element, IntoText, View, ViewExt};
use crate::widgets::{
    DragEvent, DragPhase, Fit, Gestures, Icon, TapEvent, button, column, icon, popover, row,
    slider, spacer, spinner, switch, text, wrap, zstack,
};

macro_rules! lucide {
    ($body:expr) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
            $body,
            "</svg>"
        )
    };
}

/// The few icons of the controls (Lucide, ISC license), so the player does not need the
/// `icons` feature.
mod glyph {
    pub const PLAY: &str = lucide!(
        r#"<path d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z" />"#
    );
    pub const PAUSE: &str = lucide!(
        r#"<rect x="14" y="3" width="5" height="18" rx="1" /><rect x="5" y="3" width="5" height="18" rx="1" />"#
    );
    pub const REPLAY: &str = lucide!(
        r#"<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" /><path d="M3 3v5h5" />"#
    );
    pub const BACK: &str = lucide!(
        r#"<path d="M9 14 4 9l5-5" /><path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11" />"#
    );
    pub const FORWARD: &str = lucide!(
        r#"<path d="m15 14 5-5-5-5" /><path d="M20 9H9.5A5.5 5.5 0 0 0 4 14.5A5.5 5.5 0 0 0 9.5 20H13" />"#
    );
    pub const PREVIOUS: &str = lucide!(
        r#"<path d="M17.971 4.285A2 2 0 0 1 21 6v12a2 2 0 0 1-3.029 1.715l-9.997-5.998a2 2 0 0 1-.003-3.432z" /><path d="M3 20V4" />"#
    );
    pub const NEXT: &str = lucide!(
        r#"<path d="M21 4v16" /><path d="M6.029 4.285A2 2 0 0 0 3 6v12a2 2 0 0 0 3.029 1.715l9.997-5.998a2 2 0 0 0 .003-3.432z" />"#
    );
    pub const VOLUME: &str = lucide!(
        r#"<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z" /><path d="M16 9a5 5 0 0 1 0 6" /><path d="M19.364 18.364a9 9 0 0 0 0-12.728" />"#
    );
    pub const MUTED: &str = lucide!(
        r#"<path d="M11 4.702a.7.7 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.7.7 0 0 0 11 19.298z" /><path d="m16.5 14.5 5-5" /><path d="m16.5 9.5 5 5" />"#
    );
    pub const ENTER_FULLSCREEN: &str = lucide!(
        r#"<path d="M8 3H5a2 2 0 0 0-2 2v3" /><path d="M21 8V5a2 2 0 0 0-2-2h-3" /><path d="M3 16v3a2 2 0 0 0 2 2h3" /><path d="M16 21h3a2 2 0 0 0 2-2v-3" />"#
    );
    pub const EXIT_FULLSCREEN: &str = lucide!(
        r#"<path d="M8 3v3a2 2 0 0 1-2 2H3" /><path d="M21 8h-3a2 2 0 0 1-2-2V3" /><path d="M3 16h3a2 2 0 0 1 2 2v3" /><path d="M16 21v-3a2 2 0 0 1 2-2h3" />"#
    );
    pub const SETTINGS: &str = lucide!(
        r#"<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915" /><circle cx="12" cy="12" r="3" />"#
    );
}

/// Seconds of video a drag across the whole width of the player is worth.
const SWIPE_SPAN: f64 = 90.0;
/// A seek while dragging at most this often.
const SCRUB_EVERY: Duration = Duration::from_millis(200);

fn white() -> Color {
    Color::from_rgba8(255, 255, 255, 255)
}

// A very long duration can round up past the representable range in seconds.
fn seek_position(seconds: f64) -> Duration {
    Duration::try_from_secs_f64(seconds.max(0.0)).unwrap_or(Duration::MAX)
}

/// `1:23` or `1:02:03`.
pub(crate) fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// How a speed reads: `1×`, `0.5×`, `1.25×`.
fn rate_label(rate: f32) -> String {
    let s = format!("{rate:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s}×")
}

/// A video with controls and gestures: play/pause, a seek bar, skip buttons, volume, a settings
/// menu for the speed, quality and looping, fullscreen; double tap to skip, press and hold for
/// double speed, drag to seek, keys. The app chooses what is offered with
/// [`features`](VideoPlayer::features):
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// use deltaui::video::{Features, Video, VideoSource, video_player};
/// let movie = Video::open(VideoSource::url("https://example.com/clip.mp4"));
/// video_player(&movie)
///     .title("Clip")
///     .features(Features::ALL - Features::QUALITY - Features::SWIPE_SEEK)
///     .style(|s| s.fill_width().aspect_ratio(16.0 / 9.0))
/// # }; }
/// ```
///
/// The player shows only what can work for the source (no seek bar for a live stream, no volume
/// for a clip without sound). It keeps no state of its own that the app needs: everything is in
/// the [`Video`] it shows.
pub fn video_player(video: &Video) -> VideoPlayer {
    VideoPlayer {
        video: video.clone(),
        features: Features::ALL,
        title: None,
        skip: Duration::from_secs(10),
        hold_rate: 2.0,
        speeds: vec![0.5, 0.75, 1.0, 1.25, 1.5, 2.0],
        hide_after: Duration::from_secs(3),
        fit: Fit::Contain,
        on_next: None,
        on_previous: None,
        fullscreen: None,
        mods: Default::default(),
    }
}

/// A video player; see [`video_player`].
pub struct VideoPlayer {
    video: Video,
    features: Features,
    title: Option<Rc<dyn Fn() -> String>>,
    skip: Duration,
    hold_rate: f32,
    speeds: Vec<f32>,
    hide_after: Duration,
    fit: Fit,
    on_next: Option<Rc<dyn Fn()>>,
    on_previous: Option<Rc<dyn Fn()>>,
    fullscreen: Option<Signal<bool>>,
    mods: crate::view::Mods,
}

impl VideoPlayer {
    /// Sets what the player offers (default [`Features::ALL`]).
    pub fn features(mut self, features: Features) -> Self {
        self.features = features;
        self
    }

    /// Adds features.
    pub fn with(mut self, features: Features) -> Self {
        self.features |= features;
        self
    }

    /// Removes features.
    pub fn without(mut self, features: Features) -> Self {
        self.features -= features;
        self
    }

    /// The title in the bar at the top ([`Features::TITLE`]).
    pub fn title(self, title: impl Into<String>) -> Self {
        let title = title.into();
        self.title_with(move || title.clone())
    }

    /// A title that follows what `title` reads.
    pub fn title_with(mut self, title: impl Fn() -> String + 'static) -> Self {
        self.title = Some(Rc::new(title));
        self
    }

    /// How far the skip buttons, double taps and the J and L keys jump (default 10 s).
    pub fn skip_by(mut self, by: Duration) -> Self {
        self.skip = by;
        self
    }

    /// The speed while pressing and holding (default 2).
    pub fn hold_speed(mut self, rate: f32) -> Self {
        self.hold_rate = rate;
        self
    }

    /// The speeds the settings menu offers (default 0.5 to 2).
    pub fn speeds(mut self, speeds: impl IntoIterator<Item = f32>) -> Self {
        self.speeds = speeds.into_iter().collect();
        self
    }

    /// How long the controls stay after the last interaction while playing (default 3 s).
    pub fn auto_hide(mut self, after: Duration) -> Self {
        self.hide_after = after;
        self
    }

    /// How the picture fits the player (default [`Fit::Contain`]).
    pub fn fit(mut self, fit: Fit) -> Self {
        self.fit = fit;
        self
    }

    /// Called by the "next" button ([`Features::NEXT_PREVIOUS`]); the button shows only when
    /// this is set.
    pub fn on_next(mut self, f: impl Fn() + 'static) -> Self {
        self.on_next = Some(Rc::new(f));
        self
    }

    /// Called by the "previous" button; see [`on_next`](Self::on_next).
    pub fn on_previous(mut self, f: impl Fn() + 'static) -> Self {
        self.on_previous = Some(Rc::new(f));
        self
    }

    /// Makes `fullscreen` the fullscreen state: the button and gestures flip it and the app
    /// decides what it means (an expanded player in the page, say). Without this the player
    /// puts the window into fullscreen.
    pub fn fullscreen(mut self, fullscreen: Signal<bool>) -> Self {
        self.fullscreen = Some(fullscreen);
        self
    }
}

/// An icon button for the control bars.
fn control(
    glyph: impl Fn() -> &'static str + 'static,
    label: impl IntoText,
    size: f64,
    on_click: impl FnMut() + 'static,
) -> crate::widgets::ButtonView {
    button(icon(move || Icon::svg(glyph())).size(size))
        .label(label)
        .ghost()
        .on_click(on_click)
        .style(|s| s.color(white()).padding_xy(8.0, 6.0).min_width(0.0))
}

#[derive(Clone, Copy, PartialEq)]
struct Flash {
    forward: bool,
    secs: u32,
}

impl crate::view::Widget for VideoPlayer {
    fn build_node(self) -> Element {
        let VideoPlayer {
            video: v,
            features: f,
            title,
            skip,
            hold_rate,
            speeds,
            hide_after,
            fit,
            on_next,
            on_previous,
            fullscreen,
            mods: _,
        } = self;
        let has = move |x: Features| f.contains(x);
        let (state, position, duration, buffered, caps, live) = (
            v.state(),
            v.position(),
            v.duration(),
            v.buffered(),
            v.caps(),
            v.is_live(),
        );
        let skip_secs = skip.as_secs_f64().max(1.0);

        // What the controls show and do.
        let visible = Signal::new(true);
        let activity = Signal::new(0u32);
        let scrubbing = Signal::new(false);
        let scrub_to = Signal::new(0.0f64);
        let settings_open = Signal::new(false);
        let holding = Signal::new(false);
        let hovered = Signal::new(false);
        let flash = Signal::new(None::<Flash>);
        let swipe = Signal::new(None::<f64>);
        // Whether the controls were up when the pointer arrived: a finger's press makes the
        // pointer "hover" (which wakes the controls) before the tap that toggles them.
        let was_visible = Rc::new(Cell::new(true));
        let wake = move || {
            activity.update(|a| *a = a.wrapping_add(1));
            visible.set_if_changed(true);
        };
        // Shown while the video isn't playing, whatever `visible` says.
        let shown = move || {
            visible.get() || !matches!(state.get(), VideoState::Playing | VideoState::Buffering)
        };

        if has(Features::AUTO_HIDE) {
            effect(move || {
                activity.get();
                let idle = matches!(state.get(), VideoState::Playing | VideoState::Buffering)
                    && !scrubbing.get()
                    && !settings_open.get()
                    && !hovered.get();
                if visible.get() && idle {
                    // Restarted, and the old wait dropped, whenever one of the above changes.
                    timeout(hide_after, move || visible.set_if_changed(false));
                }
            });
        }

        // Fullscreen: the app's signal, or the window.
        let window = crate::window::current_window_handle();
        let is_fullscreen = {
            move || match fullscreen {
                Some(s) => s.get(),
                None => window.as_ref().is_some_and(|w| w.is_fullscreen()),
            }
        };
        let set_fullscreen = {
            move |on: bool| match fullscreen {
                Some(s) => s.set(on),
                None => {
                    if let Some(w) = &window {
                        w.set_fullscreen(on);
                    }
                }
            }
        };
        let toggle_fullscreen =
            { move || set_fullscreen(!deltaui_reactive::untrack(is_fullscreen)) };

        // Volume: a slider's value, mirrored into the video; mute remembers the volume before.
        let volume = v.volume();
        let before_mute = Rc::new(Cell::new(1.0f32));
        let toggle_mute = {
            let v = v.clone();
            let before_mute = before_mute.clone();
            move || {
                if volume.get_untracked() > 0.0 {
                    before_mute.set(volume.get_untracked());
                    v.set_volume(0.0);
                } else {
                    v.set_volume(before_mute.get().max(0.1));
                }
            }
        };

        // Jumps relative to where the video is.
        let seek_by = {
            let v = v.clone();
            move |secs: f64| {
                let now = position.get_untracked().as_secs_f64();
                let to = (now + secs).max(0.0);
                v.seek(seek_position(to));
            }
        };

        // The seek bar: a drag shows the position under the pointer at once, and seeks
        // (at most a few times a second) while it goes on.
        let scrub_gen = Rc::new(Cell::new(0u32));
        let last_seek = Rc::new(Cell::new(None::<Instant>));
        let scrub = {
            let (v, scrub_gen, last_seek) = (v.clone(), scrub_gen.clone(), last_seek.clone());
            move |to: f64, done: bool| {
                wake();
                scrub_gen.set(scrub_gen.get().wrapping_add(1));
                scrubbing.set_if_changed(true);
                scrub_to.set_if_changed(to);
                let target = seek_position(to);
                let due = last_seek.get().is_none_or(|t| t.elapsed() >= SCRUB_EVERY);
                if done || due {
                    last_seek.set(Some(Instant::now()));
                    v.seek(target);
                }
                if done {
                    // The position signal lags a little behind the seek: keep showing the target.
                    let (gen_now, scrub_gen) = (scrub_gen.get(), scrub_gen.clone());
                    timeout(Duration::from_millis(500), move || {
                        if scrub_gen.get() == gen_now {
                            scrubbing.set_if_changed(false);
                        }
                    });
                }
            }
        };

        // --- The picture
        let picture = video(&v).fit(fit).style(|s| s.fill_width().fill_height());

        // --- Spinner while loading or buffering
        let loading = show(
            move || {
                has(Features::BUFFERING)
                    && matches!(state.get(), VideoState::Opening | VideoState::Buffering)
            },
            || spinner().style(|s| s.size(40.0, 40.0)),
        );

        // --- Big play / replay button
        let big = show(
            move || {
                has(Features::BIG_PLAY)
                    && shown()
                    && matches!(state.get(), VideoState::Paused | VideoState::Ended)
            },
            {
                let v = v.clone();
                move || {
                    let v = v.clone();
                    control(
                        move || {
                            if state.get() == VideoState::Ended {
                                glyph::REPLAY
                            } else {
                                glyph::PLAY
                            }
                        },
                        "Play",
                        44.0,
                        move || v.play(),
                    )
                    .style(|s| {
                        s.color(white())
                            .background(Color::from_rgba8(0, 0, 0, 120))
                            .radius(40.0)
                            .padding(14.0)
                    })
                }
            },
        );

        // --- Messages over the picture: error, skip feedback, speed, swipe target
        let error = show(
            move || has(Features::ERROR_MESSAGE) && matches!(state.get(), VideoState::Error(_)),
            move || {
                text(move || match state.get() {
                    VideoState::Error(e) => format!("Can't play this video: {e}"),
                    _ => String::new(),
                })
                .style(|s| {
                    s.color(white())
                        .background(Color::from_rgba8(0, 0, 0, 160))
                        .padding_xy(14.0, 8.0)
                        .radius(8.0)
                })
            },
        );
        let pill = |s: crate::Style| {
            s.color(white())
                .background(Color::from_rgba8(0, 0, 0, 150))
                .padding_xy(14.0, 8.0)
                .radius(20.0)
        };
        let flash_view = |forward: bool| {
            show(
                move || flash.get().is_some_and(|fl| fl.forward == forward),
                move || {
                    text(move || {
                        flash.get().map_or(String::new(), |fl| {
                            format!("{}{} s", if fl.forward { "+" } else { "−" }, fl.secs)
                        })
                    })
                    .style(move |s| pill(s).margin_xy(36.0, 0.0))
                    .align_self(if forward {
                        UnitPoint::RIGHT
                    } else {
                        UnitPoint::LEFT
                    })
                },
            )
        };
        let speed_pill = show(
            move || holding.get(),
            move || {
                text(move || format!("{}  ▶▶", rate_label(hold_rate)))
                    .style(move |s| pill(s).margin_xy(0.0, 16.0))
                    .align_self(UnitPoint::TOP)
            },
        );
        let swipe_pill = show(
            move || swipe.get().is_some(),
            move || {
                text(move || {
                    swipe.get().map_or(String::new(), |to| {
                        format!(
                            "{} / {}",
                            clock(seek_position(to)),
                            clock(duration.get().unwrap_or_default())
                        )
                    })
                })
                .style(pill)
            },
        );
        // --- The title bar
        let has_title = title.is_some();
        let title_bar = show(move || has(Features::TITLE) && has_title && shown(), {
            let title = title.clone();
            move || {
                let title = title.clone().unwrap();
                row((text(move || title()).bold(), spacer())).style(|s| {
                    s.fill_width()
                        .padding_xy(14.0, 10.0)
                        .color(white())
                        .background(Color::from_rgba8(0, 0, 0, 110))
                })
            }
        });

        // --- The bottom bar: the seek bar over the buttons
        let bottom = {
            let (v, seek_by, toggle_mute, toggle_fullscreen, is_fullscreen, scrub) = (
                v.clone(),
                seek_by.clone(),
                toggle_mute.clone(),
                toggle_fullscreen,
                is_fullscreen,
                scrub.clone(),
            );
            let (prev, next) = (on_previous.clone(), on_next.clone());
            let speeds = speeds.clone();
            let any = move || {
                f.intersects(
                    Features::PLAY_PAUSE
                        | Features::SEEK_BAR
                        | Features::TIME
                        | Features::SKIP_BUTTONS
                        | Features::VOLUME
                        | Features::SPEED
                        | Features::QUALITY
                        | Features::LOOP
                        | Features::FULLSCREEN
                        | Features::NEXT_PREVIOUS
                        | Features::LIVE_BADGE,
                )
            };
            show(
                move || shown() && any(),
                move || {
                    let speeds = speeds.clone();
                    let v = v.clone();
                    let (a, b) = (seek_by.clone(), seek_by.clone());
                    let scrub = scrub.clone();
                    let seek_row = show(
                        move || {
                            has(Features::SEEK_BAR)
                                && caps.get().seekable
                                && !live.get()
                                && duration.get().is_some()
                        },
                        move || {
                            let scrub = scrub.clone();
                            seek_bar(
                                move || {
                                    if scrubbing.get() {
                                        scrub_to.get()
                                    } else {
                                        position.get().as_secs_f64()
                                    }
                                },
                                move || duration.get().map_or(0.0, |d| d.as_secs_f64()),
                                move || buffered.get().as_secs_f64(),
                                scrub,
                            )
                        },
                    );
                    let previous = {
                        let cb = prev.clone();
                        show(move || has(Features::NEXT_PREVIOUS) && cb.is_some(), {
                            let cb = prev.clone();
                            move || {
                                let cb = cb.clone();
                                control(
                                    || glyph::PREVIOUS,
                                    "Previous",
                                    22.0,
                                    move || {
                                        if let Some(cb) = &cb {
                                            cb()
                                        }
                                    },
                                )
                            }
                        })
                    };
                    let play = {
                        let v = v.clone();
                        show(
                            move || has(Features::PLAY_PAUSE),
                            move || {
                                let v = v.clone();
                                control(
                                    move || match state.get() {
                                        VideoState::Playing | VideoState::Buffering => glyph::PAUSE,
                                        VideoState::Ended => glyph::REPLAY,
                                        _ => glyph::PLAY,
                                    },
                                    "Play or pause",
                                    26.0,
                                    move || {
                                        wake();
                                        v.toggle()
                                    },
                                )
                            },
                        )
                    };
                    let skips = show(
                        move || has(Features::SKIP_BUTTONS) && caps.get().seekable && !live.get(),
                        move || {
                            let (a, b) = (a.clone(), b.clone());
                            row((
                                control(
                                    || glyph::BACK,
                                    format!("Back {skip_secs:.0} seconds"),
                                    22.0,
                                    move || {
                                        wake();
                                        a(-skip_secs)
                                    },
                                ),
                                control(
                                    || glyph::FORWARD,
                                    format!("Forward {skip_secs:.0} seconds"),
                                    22.0,
                                    move || {
                                        wake();
                                        b(skip_secs)
                                    },
                                ),
                            ))
                        },
                    );
                    let sound = {
                        let (v, toggle_mute) = (v.clone(), toggle_mute.clone());
                        show(
                            move || has(Features::VOLUME) && caps.get().has_audio,
                            move || {
                                let (v, toggle_mute) = (v.clone(), toggle_mute.clone());
                                row((
                                    control(
                                        move || {
                                            if volume.get() > 0.0 {
                                                glyph::VOLUME
                                            } else {
                                                glyph::MUTED
                                            }
                                        },
                                        "Mute",
                                        22.0,
                                        move || {
                                            wake();
                                            toggle_mute()
                                        },
                                    ),
                                    slider(
                                        Binding::new(
                                            move || f64::from(volume.get()),
                                            move |x| {
                                                wake();
                                                v.set_volume(x as f32)
                                            },
                                        ),
                                        0.0..=1.0,
                                    )
                                    .style(|s| s.width(80.0)),
                                ))
                            },
                        )
                    };
                    let time = show(
                        move || has(Features::TIME),
                        move || {
                            text(move || {
                                let now = if scrubbing.get() {
                                    seek_position(scrub_to.get())
                                } else {
                                    position.get()
                                };
                                match duration.get() {
                                    Some(d) => format!("{} / {}", clock(now), clock(d)),
                                    None => clock(now),
                                }
                            })
                            .style(|s| s.color(white()).padding_xy(8.0, 0.0))
                        },
                    );
                    let following = {
                        let cb = next.clone();
                        show(move || has(Features::NEXT_PREVIOUS) && cb.is_some(), {
                            let cb = next.clone();
                            move || {
                                let cb = cb.clone();
                                control(
                                    || glyph::NEXT,
                                    "Next",
                                    22.0,
                                    move || {
                                        if let Some(cb) = &cb {
                                            cb()
                                        }
                                    },
                                )
                            }
                        })
                    };
                    let fullscreen_button = {
                        let (toggle, is) = (toggle_fullscreen, is_fullscreen);
                        show(
                            move || has(Features::FULLSCREEN),
                            move || {
                                let (toggle, is) = (toggle, is);
                                control(
                                    move || {
                                        if is() {
                                            glyph::EXIT_FULLSCREEN
                                        } else {
                                            glyph::ENTER_FULLSCREEN
                                        }
                                    },
                                    "Fullscreen",
                                    22.0,
                                    move || {
                                        wake();
                                        toggle()
                                    },
                                )
                            },
                        )
                    };
                    column((
                        seek_row,
                        row((
                            previous,
                            play,
                            following,
                            skips,
                            sound,
                            time,
                            spacer(),
                            live_badge_view(&v, f, live),
                            settings_view(&v, &speeds, f, caps, settings_open, wake),
                            fullscreen_button,
                        ))
                        .style(|s| s.fill_width().gap(2.0)),
                    ))
                    .style(|s| {
                        s.fill_width()
                            .padding_xy(8.0, 6.0)
                            .color(white())
                            .background(Color::from_rgba8(0, 0, 0, 120))
                    })
                },
            )
        };

        // --- Everything on top of the picture
        let stack = zstack((
            picture,
            loading,
            big,
            error,
            flash_view(false),
            flash_view(true),
            speed_pill,
            swipe_pill,
            // The bars at the top and the bottom, a full-size layer so that they span the width.
            column((title_bar, spacer(), bottom)).style(|s| s.fill_width().fill_height()),
        ))
        .style(|s| s.background(Color::from_rgba8(0, 0, 0, 255)))
        .build();
        let root = stack.id;
        let width_of = move || with_tree(|t| t.size_of(root).0 as f64).max(1.0);

        // --- Gestures
        let mut gestures = Gestures::new(stack);
        if has(Features::TAP) || has(Features::DOUBLE_TAP_SKIP) {
            let v = v.clone();
            let seek_by = seek_by.clone();
            let before = Rc::new(Cell::new(true));
            let was_visible = was_visible.clone();
            let side_before = Rc::new(Cell::new(0i8));
            let total = Rc::new(Cell::new(0.0f64));
            let flash_gen = Rc::new(Cell::new(0u32));
            gestures = gestures.on_tap(move |e: TapEvent| {
                let w = width_of();
                let side: i8 = if e.position.x < w / 3.0 {
                    -1
                } else if e.position.x > w * 2.0 / 3.0 {
                    1
                } else {
                    0
                };
                if e.count <= 1 {
                    before.set(if e.touch {
                        was_visible.get()
                    } else {
                        visible.get_untracked()
                    });
                    side_before.set(2);
                    if has(Features::TAP) {
                        if e.touch {
                            if was_visible.get() {
                                visible.set(false);
                            } else {
                                wake();
                            }
                        } else {
                            wake();
                            v.toggle();
                        }
                    } else {
                        wake();
                    }
                    return;
                }
                if !has(Features::DOUBLE_TAP_SKIP) {
                    return;
                }
                if e.count == 2 && has(Features::TAP) {
                    // Take back what the first tap of the pair did.
                    if e.touch {
                        visible.set(before.get());
                    } else {
                        v.toggle();
                    }
                }
                let can_skip = caps.get_untracked().seekable && !live.get_untracked();
                if side != 0 && can_skip {
                    if side_before.get() != side {
                        total.set(0.0);
                        side_before.set(side);
                    }
                    total.set(total.get() + skip_secs);
                    seek_by(f64::from(side) * skip_secs);
                    flash.set(Some(Flash {
                        forward: side > 0,
                        secs: total.get() as u32,
                    }));
                    let id = flash_gen.get().wrapping_add(1);
                    flash_gen.set(id);
                    let flash_gen = flash_gen.clone();
                    timeout(Duration::from_millis(700), move || {
                        if flash_gen.get() == id {
                            flash.set(None);
                        }
                    });
                } else if e.count == 2 {
                    if !e.touch && has(Features::FULLSCREEN) {
                        toggle_fullscreen();
                    } else if e.touch {
                        v.toggle();
                    }
                }
            });
        }
        if has(Features::HOLD_SPEED) {
            let (v1, v2) = (v.clone(), v.clone());
            let saved = Rc::new(Cell::new(None::<f32>));
            let saved2 = saved.clone();
            gestures = gestures
                .on_long_press(move |_: Point| {
                    if caps.get_untracked().rate_control && saved.get().is_none() {
                        saved.set(Some(v1.rate().get_untracked()));
                        v1.set_rate(hold_rate);
                        holding.set(true);
                    }
                })
                .on_long_press_end(move |_: Point| {
                    if let Some(rate) = saved2.take() {
                        v2.set_rate(rate);
                        holding.set(false);
                    }
                });
        }
        if has(Features::SWIPE_SEEK) {
            let v = v.clone();
            let start = Rc::new(Cell::new(0.0f64));
            let horizontal = Rc::new(Cell::new(None::<bool>));
            gestures = gestures.on_drag(move |e: DragEvent| match e.phase {
                DragPhase::Start => {
                    horizontal.set(None);
                    start.set(position.get_untracked().as_secs_f64());
                }
                DragPhase::Move => {
                    if horizontal.get().is_none() && e.total.hypot() > 8.0 {
                        horizontal.set(Some(e.total.x.abs() >= e.total.y.abs()));
                    }
                    let can = caps.get_untracked().seekable && !live.get_untracked();
                    if horizontal.get() == Some(true)
                        && can
                        && let Some(len) = duration.get_untracked()
                    {
                        let len = len.as_secs_f64();
                        let span = SWIPE_SPAN.min(len);
                        let to = (start.get() + e.total.x / width_of() * span).clamp(0.0, len);
                        swipe.set(Some(to));
                        wake();
                    }
                }
                DragPhase::End => {
                    if let Some(to) = swipe.get_untracked() {
                        v.seek(seek_position(to));
                    }
                    swipe.set(None);
                }
                DragPhase::Cancel => swipe.set(None),
            });
        }
        let _ = Vec2::ZERO;
        let element = gestures.build();

        // --- Keys while the pointer is over the player (or it is fullscreen)
        if has(Features::KEYBOARD) {
            let v = v.clone();
            let speeds = speeds.clone();
            crate::shortcuts::on_key(move |k| {
                if k.state != KeyState::Down
                    || k.modifiers.ctrl()
                    || k.modifiers.alt()
                    || k.modifiers.meta()
                    || !(hovered.get_untracked() || is_fullscreen())
                {
                    return false;
                }
                let len = duration.get_untracked().map(|d| d.as_secs_f64());
                let to_tenth = |tenth: u32| {
                    if let Some(len) = len {
                        v.seek(seek_position(len * f64::from(tenth) / 10.0));
                    }
                };
                let step_speed = |dir: i32| {
                    let now = v.rate().get_untracked();
                    let i = speeds
                        .iter()
                        .position(|r| (r - now).abs() < 0.001)
                        .unwrap_or_else(|| speeds.iter().position(|r| *r >= 1.0).unwrap_or(0));
                    if let Some(r) =
                        speeds.get((i as i32 + dir).clamp(0, speeds.len() as i32 - 1) as usize)
                    {
                        v.set_rate(*r);
                    }
                };
                let volume_by = |d: f32| v.set_volume(volume.get_untracked() + d);
                match &k.key {
                    Key::Character(c) => match c.as_str() {
                        " " | "k" | "K" => v.toggle(),
                        "j" | "J" => seek_by(-skip_secs),
                        "l" | "L" => seek_by(skip_secs),
                        "m" | "M" => toggle_mute(),
                        "f" | "F" => toggle_fullscreen(),
                        "<" => step_speed(-1),
                        ">" => step_speed(1),
                        d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => {
                            to_tenth(u32::from(d.as_bytes()[0] - b'0'))
                        }
                        _ => return false,
                    },
                    Key::Named(NamedKey::ArrowLeft) => seek_by(-5.0),
                    Key::Named(NamedKey::ArrowRight) => seek_by(5.0),
                    Key::Named(NamedKey::ArrowUp) => volume_by(0.05),
                    Key::Named(NamedKey::ArrowDown) => volume_by(-0.05),
                    Key::Named(NamedKey::Home) => to_tenth(0),
                    Key::Named(NamedKey::End) => to_tenth(10),
                    _ => return false,
                }
                wake();
                true
            });
        }

        // --- Pointer over the player: the controls stay
        with_tree(|t| {
            let mut h = t.handlers_mut(element.id);
            let prev = h.hover.take();
            h.hover = Some(Rc::new(move |over| {
                if let Some(p) = &prev {
                    p(over);
                }
                hovered.set_if_changed(over);
                if over {
                    was_visible.set(visible.get_untracked());
                    wake();
                }
            }));
        });
        element
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}

crate::view::modifiers!(widget VideoPlayer);

/// The settings button and its panel.
fn settings_view<W: Fn() + Copy + 'static>(
    v: &Video,
    speeds: &[f32],
    f: Features,
    caps: Signal<super::VideoCaps>,
    open: Signal<bool>,
    wake: W,
) -> impl View + use<W> {
    let any = {
        let v = v.clone();
        move || {
            (f.contains(Features::SPEED) && caps.get().rate_control)
                || (f.contains(Features::QUALITY) && v.qualities().len() > 1)
                || f.contains(Features::LOOP)
        }
    };
    let (v, speeds) = (v.clone(), speeds.to_vec());
    show(any, move || {
        let button = control(
            || glyph::SETTINGS,
            "Settings",
            22.0,
            move || {
                wake();
                open.update(|o| *o = !*o);
            },
        )
        .build();
        let anchor = button.id;
        let (v, speeds) = (v.clone(), speeds.clone());
        row((
            button,
            popover(open, anchor, move || {
                settings_panel(&v, &speeds, f, caps, open)
            }),
        ))
    })
}

fn settings_panel(
    v: &Video,
    speeds: &[f32],
    f: Features,
    caps: Signal<super::VideoCaps>,
    open: Signal<bool>,
) -> impl View + use<> {
    let choice = |label: String, selected: Box<dyn Fn() -> bool>, pick: Rc<dyn Fn()>| {
        let accent = theme_peek(|t| t.accent);
        button(text(label))
            .on_click(move || pick())
            .style(move |s| if selected() { s.background(accent) } else { s })
            .into_any()
    };
    let rate = v.rate();
    let speed_row = {
        let (v, speeds) = (v.clone(), speeds.to_vec());
        show(
            move || f.contains(Features::SPEED) && caps.get().rate_control,
            move || {
                let buttons: Vec<_> = speeds
                    .iter()
                    .map(|&r| {
                        let v = v.clone();
                        choice(
                            rate_label(r),
                            Box::new(move || (rate.get() - r).abs() < 0.001),
                            Rc::new(move || v.set_rate(r)),
                        )
                    })
                    .collect();
                column((text("Speed").bold(), wrap(buttons))).style(|s| s.gap(6.0))
            },
        )
    };
    let quality_row = {
        let v = v.clone();
        show(
            {
                let v = v.clone();
                move || f.contains(Features::QUALITY) && v.qualities().len() > 1
            },
            move || {
                let quality = v.quality();
                let buttons: Vec<_> = v
                    .qualities()
                    .iter()
                    .enumerate()
                    .map(|(i, q)| {
                        let v = v.clone();
                        choice(
                            q.label.clone(),
                            Box::new(move || quality.get() == i),
                            Rc::new(move || {
                                v.set_quality(i);
                                open.set(false);
                            }),
                        )
                    })
                    .collect();
                column((text("Quality").bold(), wrap(buttons))).style(|s| s.gap(6.0))
            },
        )
    };
    let loop_row = {
        let v = v.clone();
        show(
            move || f.contains(Features::LOOP),
            move || {
                let v = v.clone();
                let looping = v.looping();
                row((
                    text("Loop"),
                    spacer(),
                    switch(Binding::new(
                        move || looping.get(),
                        move |on| v.set_looping(on),
                    )),
                ))
                .style(|s| s.gap(12.0))
            },
        )
    };
    column((speed_row, quality_row, loop_row)).style(|s| {
        s.gap(12.0)
            .padding(12.0)
            .min_width(240.0)
            .max_width(320.0)
            .background(theme_peek(|t| t.surface))
            .radius(10.0)
    })
}

/// The "LIVE" badge: pressing it jumps to the live edge.
fn live_badge_view(v: &Video, f: Features, live: Signal<bool>) -> impl View + use<> {
    let v = v.clone();
    show(
        move || f.contains(Features::LIVE_BADGE) && live.get(),
        move || {
            let v = v.clone();
            button(text("LIVE"))
                .label("Jump to live")
                .on_click(move || v.seek_to_live())
        },
    )
}
