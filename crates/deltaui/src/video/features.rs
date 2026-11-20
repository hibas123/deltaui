//! [`Features`]: which controls and gestures a [`video_player`](super::video_player) offers.

use std::ops::{BitOr, BitOrAssign, Sub, SubAssign};

/// A set of player features. Build one from the constants with `|` and `-`:
///
/// ```
/// # #[cfg(feature = "video")] {
/// use deltaui::video::Features;
/// // Everything but the quality menu and the fullscreen button:
/// let some = Features::ALL - Features::QUALITY - Features::FULLSCREEN;
/// // Only play/pause and the seek bar:
/// let little = Features::PLAY_PAUSE | Features::SEEK_BAR;
/// assert!(some.contains(Features::SPEED) && !some.contains(Features::QUALITY));
/// assert!(little.contains(Features::SEEK_BAR));
/// # }
/// ```
///
/// A feature in the set is only shown where it can work: no seek bar for a live stream, no
/// speed menu for a source without speed control, no volume for a clip without sound.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Features(u32);

macro_rules! features {
    ($($(#[$doc:meta])* $name:ident = $bit:expr, $text:expr;)*) => {
        impl Features {
            $($(#[$doc])* pub const $name: Features = Features(1 << $bit);)*
            /// Every feature.
            pub const ALL: Features = Features(0 $(| (1 << $bit))*);
        }
        impl std::fmt::Debug for Features {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let names: Vec<&str> = [$((Features::$name, $text)),*]
                    .into_iter()
                    .filter(|(feature, _)| self.contains(*feature))
                    .map(|(_, name)| name)
                    .collect();
                write!(f, "Features({})", names.join(" | "))
            }
        }
    };
}

features! {
    /// The play/pause button (it turns into "replay" at the end).
    PLAY_PAUSE = 0, "PLAY_PAUSE";
    /// The seek bar: drag or tap to jump, with the loaded part shown.
    SEEK_BAR = 1, "SEEK_BAR";
    /// The time ("1:23 / 45:06").
    TIME = 2, "TIME";
    /// Buttons that jump back and forward by [`skip_by`](super::VideoPlayer::skip_by).
    SKIP_BUTTONS = 3, "SKIP_BUTTONS";
    /// The mute button and volume slider.
    VOLUME = 4, "VOLUME";
    /// The playback speed, in the settings menu.
    SPEED = 5, "SPEED";
    /// The quality choice (for a video opened with
    /// [`Video::open_qualities`](super::Video::open_qualities)), in the settings menu.
    QUALITY = 6, "QUALITY";
    /// The loop switch, in the settings menu.
    LOOP = 7, "LOOP";
    /// The fullscreen button.
    FULLSCREEN = 8, "FULLSCREEN";
    /// The title bar (set with [`title`](super::VideoPlayer::title)).
    TITLE = 9, "TITLE";
    /// A spinner while the video loads or buffers.
    BUFFERING = 10, "BUFFERING";
    /// A tap shows or hides the controls; a mouse click plays or pauses.
    TAP = 11, "TAP";
    /// Double tap on the left or right third jumps back or forward (more taps jump further);
    /// in the middle a double tap plays/pauses (touch) or toggles fullscreen (mouse).
    DOUBLE_TAP_SKIP = 12, "DOUBLE_TAP_SKIP";
    /// Pressing and holding plays at [`hold_speed`](super::VideoPlayer::hold_speed) until
    /// release.
    HOLD_SPEED = 13, "HOLD_SPEED";
    /// Dragging sideways over the picture seeks.
    SWIPE_SEEK = 14, "SWIPE_SEEK";
    /// Keys while the pointer is over the player (or it is fullscreen): space and K play/pause,
    /// the arrow keys and J/L jump or change the volume, M mutes, F is fullscreen, `<` and `>`
    /// change the speed, 0 to 9 jump to a tenth.
    KEYBOARD = 15, "KEYBOARD";
    /// The controls hide while playing after a few seconds without interaction.
    AUTO_HIDE = 16, "AUTO_HIDE";
    /// A large play (or replay) button over the picture while paused.
    BIG_PLAY = 17, "BIG_PLAY";
    /// Previous and next buttons, for the callbacks given with
    /// [`on_previous`](super::VideoPlayer::on_previous) and
    /// [`on_next`](super::VideoPlayer::on_next).
    NEXT_PREVIOUS = 18, "NEXT_PREVIOUS";
    /// A message over the picture when the video can't be played.
    ERROR_MESSAGE = 19, "ERROR_MESSAGE";
    /// A "live" badge for a live stream; pressing it jumps to the live edge.
    LIVE_BADGE = 20, "LIVE_BADGE";
}

impl Features {
    /// No feature: the picture alone.
    pub const NONE: Features = Features(0);

    /// Play/pause, the seek bar and the time: a small player.
    pub const MINIMAL: Features = Features(
        Features::PLAY_PAUSE.0
            | Features::SEEK_BAR.0
            | Features::TIME.0
            | Features::BUFFERING.0
            | Features::ERROR_MESSAGE.0,
    );

    /// Whether every feature of `other` is in this set.
    pub const fn contains(self, other: Features) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether the sets have a feature in common.
    pub const fn intersects(self, other: Features) -> bool {
        self.0 & other.0 != 0
    }

    /// Whether the set has no feature.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl BitOr for Features {
    type Output = Features;
    fn bitor(self, rhs: Features) -> Features {
        Features(self.0 | rhs.0)
    }
}

impl BitOrAssign for Features {
    fn bitor_assign(&mut self, rhs: Features) {
        self.0 |= rhs.0;
    }
}

/// Removes the features of the right side.
impl Sub for Features {
    type Output = Features;
    fn sub(self, rhs: Features) -> Features {
        Features(self.0 & !rhs.0)
    }
}

impl SubAssign for Features {
    fn sub_assign(&mut self, rhs: Features) {
        self.0 &= !rhs.0;
    }
}
