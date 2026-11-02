//! How many frames the window has painted, for an FPS display.

use std::sync::atomic::{AtomicU64, Ordering};

static PAINTED: AtomicU64 = AtomicU64::new(0);

/// Called by the platform shells whenever they draw a frame.
pub(crate) fn painted() {
    PAINTED.fetch_add(1, Ordering::Relaxed);
}

/// The number of frames drawn so far. Windows only redraw when something changed, so sampling
/// this at a fixed rate gives the frame rate while the UI is busy (scrolling, dragging,
/// animating) and no change while it is idle.
pub fn frames_painted() -> u64 {
    PAINTED.load(Ordering::Relaxed)
}
