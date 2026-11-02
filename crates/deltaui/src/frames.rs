//! Frame bookkeeping: how many frames were painted, and whether a widget asked for another
//! frame right away (animations).

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

static PAINTED: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static REQUESTED: Cell<bool> = const { Cell::new(false) };
}

/// Called by the host whenever it draws a frame.
pub(crate) fn painted() {
    PAINTED.fetch_add(1, Ordering::Relaxed);
}

/// The number of frames drawn so far. Windows only redraw when something changed, so sampling
/// this at a fixed rate gives the frame rate while the UI is busy (scrolling, dragging,
/// animating) and no change while it is idle.
pub fn frames_painted() -> u64 {
    PAINTED.load(Ordering::Relaxed)
}

/// Asks for another frame after this one (a spinner, a kinetic scroll).
pub fn request_frame() {
    REQUESTED.with(|r| r.set(true));
}

pub(crate) fn take_requested() -> bool {
    REQUESTED.with(|r| r.replace(false))
}
