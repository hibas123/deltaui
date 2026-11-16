//! Decides when the app needs the display's highest refresh rate.
//!
//! A phone's panel can run at 120 Hz but costs more power the faster it refreshes. The rate is only
//! worth it while something moves, so the app asks for it during a burst of redraws (a scroll, an
//! animation) and lets go when nothing was drawn for a while. A blinking caret (two redraws per
//! second) is no burst.

use deltaui_reactive::Instant;
use std::time::Duration;

/// Redraws closer together than this belong to the same burst.
const BURST_GAP: Duration = Duration::from_millis(120);
/// This many redraws in a burst ask for the high rate.
const BURST_FRAMES: u32 = 3;
/// No redraw that belongs to a burst for this long: back to the normal rate. Single redraws
/// (a caret blink, a clock) don't hold the high rate.
const IDLE_AFTER: Duration = Duration::from_millis(600);

#[derive(Debug, Default)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) struct RefreshGovernor {
    last: Option<Instant>,
    /// The last redraw that was part of a burst.
    busy: Option<Instant>,
    burst: u32,
    high: bool,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl RefreshGovernor {
    /// A redraw happened at `now`. `Some(true)`: ask for the high rate now.
    pub(crate) fn frame(&mut self, now: Instant) -> Option<bool> {
        self.burst = match self.last {
            Some(last) if now.duration_since(last) <= BURST_GAP => self.burst + 1,
            _ => 1,
        };
        self.last = Some(now);
        if self.burst >= 2 {
            self.busy = Some(now);
        }
        if !self.high && self.burst >= BURST_FRAMES {
            self.high = true;
            return Some(true);
        }
        None
    }

    /// Called when the loop has nothing to do. `Some(false)`: let go of the high rate.
    pub(crate) fn idle(&mut self, now: Instant) -> Option<bool> {
        let busy = self.busy?;
        if self.high && now.duration_since(busy) >= IDLE_AFTER {
            self.high = false;
            self.burst = 0;
            return Some(false);
        }
        None
    }

    /// When [`idle`](Self::idle) has to be called by, if the high rate is on.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.high.then(|| self.busy.map(|busy| busy + IDLE_AFTER))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_burst_of_frames_asks_for_the_high_rate_and_idleness_lets_go() {
        let t0 = Instant::now();
        let mut g = RefreshGovernor::default();
        assert_eq!(g.frame(ms(t0, 0)), None);
        assert_eq!(g.frame(ms(t0, 8)), None);
        assert_eq!(g.frame(ms(t0, 16)), Some(true), "the third frame in a row");
        assert_eq!(g.frame(ms(t0, 24)), None, "already high");
        assert!(g.deadline().is_some());
        assert_eq!(g.idle(ms(t0, 300)), None, "too soon");
        assert_eq!(g.idle(ms(t0, 24 + 600)), Some(false));
        assert_eq!(g.deadline(), None);
        assert_eq!(g.idle(ms(t0, 5000)), None, "nothing to let go of");
    }

    #[test]
    fn a_blinking_caret_is_not_a_burst() {
        let t0 = Instant::now();
        let mut g = RefreshGovernor::default();
        for i in 0..20 {
            assert_eq!(g.frame(ms(t0, i * 500)), None, "redraw {i}");
        }
    }

    #[test]
    fn slow_redraws_after_a_burst_let_go_of_the_high_rate() {
        // The case of INC-01: a page that redraws every 530 ms kept the high rate for good.
        let t0 = Instant::now();
        let mut g = RefreshGovernor::default();
        g.frame(ms(t0, 0));
        g.frame(ms(t0, 10));
        assert_eq!(g.frame(ms(t0, 20)), Some(true));
        let deadline = g.deadline().unwrap();
        assert_eq!(g.frame(ms(t0, 550)), None);
        assert_eq!(
            g.deadline(),
            Some(deadline),
            "a single redraw is no reason to stay"
        );
        assert_eq!(g.idle(ms(t0, 620)), Some(false));
    }

    #[test]
    fn a_pause_between_scrolls_starts_a_new_burst() {
        let t0 = Instant::now();
        let mut g = RefreshGovernor::default();
        g.frame(ms(t0, 0));
        g.frame(ms(t0, 10));
        assert_eq!(g.frame(ms(t0, 20)), Some(true));
        assert_eq!(g.idle(ms(t0, 1000)), Some(false));
        // The next touch: two frames are not enough yet, the third is.
        assert_eq!(g.frame(ms(t0, 2000)), None);
        assert_eq!(g.frame(ms(t0, 2010)), None);
        assert_eq!(g.frame(ms(t0, 2020)), Some(true));
    }
}
