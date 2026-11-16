//! Swipes from a screen edge (opening a drawer). The host reports touches; a finger that starts
//! at the edge and moves into the window fires the handlers registered for that edge.
//!
//! The web host doesn't report touches here yet (a drawer on a phone's browser opens only with
//! its button), so there only the registration is used.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use deltaui_reactive::{batch, on_cleanup};

use crate::widgets::Edge;

/// How close to the edge a finger must start (logical px).
const ZONE: f64 = 24.0;
/// How far it must move into the window (logical px).
const DISTANCE: f64 = 16.0;

type Handler = Rc<dyn Fn() -> bool>;

thread_local! {
    static HANDLERS: RefCell<Vec<(Edge, Handler)>> = const { RefCell::new(Vec::new()) };
    static FINGERS: RefCell<HashMap<u64, Track>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Copy)]
struct Track {
    start: (f64, f64),
    edge: Edge,
    /// Fired: the rest of the touch belongs to the swipe, not the app.
    fired: bool,
}

/// What the host does with a touch event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Pass it on.
    Pass,
    /// The swipe just fired: cancel the touch for the app (and swallow it).
    Fired,
    /// A swipe in progress: swallow.
    Swallow,
}

/// While the current component exists, `f` is called for swipes from `edge`; it returns whether
/// it did something (a drawer that was already open does nothing).
pub(crate) fn on_edge_swipe(edge: Edge, f: impl Fn() -> bool + 'static) {
    let handler: Handler = Rc::new(f);
    let registered = handler.clone();
    HANDLERS.with(|h| h.borrow_mut().push((edge, handler)));
    on_cleanup(move || {
        HANDLERS.with(|h| h.borrow_mut().retain(|(_, x)| !Rc::ptr_eq(x, &registered)));
    });
}

/// A touch phase as the backends report it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Start,
    Move,
    End,
}

/// Called by the backends for every touch (positions in logical px, `width` the window's).
pub(crate) fn touch(finger: u64, phase: Phase, at: (f64, f64), width: f64) -> Verdict {
    if HANDLERS.with(|h| h.borrow().is_empty()) {
        return Verdict::Pass;
    }
    match phase {
        Phase::Start => {
            let edge = if at.0 <= ZONE {
                Some(Edge::Left)
            } else if at.0 >= width - ZONE {
                Some(Edge::Right)
            } else {
                None
            };
            FINGERS.with(|f| {
                let mut f = f.borrow_mut();
                f.remove(&finger);
                if let Some(edge) = edge {
                    f.insert(
                        finger,
                        Track {
                            start: at,
                            edge,
                            fired: false,
                        },
                    );
                }
            });
            Verdict::Pass
        }
        Phase::Move => {
            let Some(mut track) = FINGERS.with(|f| f.borrow().get(&finger).copied()) else {
                return Verdict::Pass;
            };
            if track.fired {
                return Verdict::Swallow;
            }
            let (dx, dy) = (at.0 - track.start.0, at.1 - track.start.1);
            let inward = match track.edge {
                Edge::Left => dx,
                _ => -dx,
            };
            if inward <= DISTANCE || inward < dy.abs() {
                return Verdict::Pass;
            }
            let handlers: Vec<Handler> = HANDLERS.with(|h| {
                h.borrow()
                    .iter()
                    .filter(|(edge, _)| *edge == track.edge)
                    .map(|(_, f)| f.clone())
                    .collect()
            });
            let used = batch(|| handlers.iter().rev().any(|f| f()));
            if used {
                track.fired = true;
                FINGERS.with(|f| f.borrow_mut().insert(finger, track));
                Verdict::Fired
            } else {
                // Nobody wanted it: don't ask again for this touch.
                FINGERS.with(|f| f.borrow_mut().remove(&finger));
                Verdict::Pass
            }
        }
        Phase::End => {
            let fired = FINGERS
                .with(|f| f.borrow_mut().remove(&finger))
                .is_some_and(|t| t.fired);
            if fired {
                Verdict::Swallow
            } else {
                Verdict::Pass
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltaui_reactive::Owner;
    use std::cell::Cell;

    #[test]
    fn a_swipe_from_the_edge_fires_once_and_takes_the_touch() {
        let fired = Rc::new(Cell::new(0));
        let owner = Owner::new_root();
        let counter = fired.clone();
        owner.with(|| {
            on_edge_swipe(Edge::Left, move || {
                counter.set(counter.get() + 1);
                true
            })
        });

        // Starting in the middle: never a swipe.
        assert_eq!(touch(1, Phase::Start, (200.0, 100.0), 360.0), Verdict::Pass);
        assert_eq!(touch(1, Phase::Move, (260.0, 100.0), 360.0), Verdict::Pass);
        assert_eq!(touch(1, Phase::End, (260.0, 100.0), 360.0), Verdict::Pass);
        assert_eq!(fired.get(), 0);

        // From the edge, but mostly downward (a scroll): no.
        assert_eq!(touch(2, Phase::Start, (5.0, 100.0), 360.0), Verdict::Pass);
        assert_eq!(touch(2, Phase::Move, (25.0, 200.0), 360.0), Verdict::Pass);
        assert_eq!(touch(2, Phase::End, (25.0, 200.0), 360.0), Verdict::Pass);
        assert_eq!(fired.get(), 0);

        // From the edge, into the window: fires once, then the touch is swallowed.
        assert_eq!(touch(3, Phase::Start, (5.0, 100.0), 360.0), Verdict::Pass);
        assert_eq!(touch(3, Phase::Move, (12.0, 102.0), 360.0), Verdict::Pass);
        assert_eq!(touch(3, Phase::Move, (40.0, 104.0), 360.0), Verdict::Fired);
        assert_eq!(
            touch(3, Phase::Move, (80.0, 104.0), 360.0),
            Verdict::Swallow
        );
        assert_eq!(touch(3, Phase::End, (80.0, 104.0), 360.0), Verdict::Swallow);
        assert_eq!(fired.get(), 1);

        // The other edge belongs to nobody here.
        assert_eq!(touch(4, Phase::Start, (355.0, 100.0), 360.0), Verdict::Pass);
        assert_eq!(touch(4, Phase::Move, (300.0, 100.0), 360.0), Verdict::Pass);
        assert_eq!(fired.get(), 1);

        owner.dispose();
        assert_eq!(touch(5, Phase::Start, (5.0, 100.0), 360.0), Verdict::Pass);
    }
}
