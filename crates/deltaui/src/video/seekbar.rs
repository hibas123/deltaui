//! The seek bar of the player: the track, the loaded part, the played part and a thumb, with
//! drag, tap and arrow keys.

use std::cell::Cell;
use std::rc::Rc;

use accesskit::Role;
use kurbo::{Circle, RoundedRect};
use peniko::Color;

use crate::theme::theme_peek;
use crate::tree::*;
use crate::view::Element;
use crate::widgets::controls::{custom_leaf, expose_number, focus_ring, redraw_on};

const PAD: f64 = 10.0;

/// A seek bar over `0 ..= length()` seconds. `value` and `loaded` are read in the drawing, so
/// the signals they use redraw it. `scrub(to, done)` is called with the position under the
/// pointer while it is pressed (`done` false) and when it is released or a key moved it (`true`).
pub(crate) fn seek_bar(
    value: impl Fn() -> f64 + 'static,
    length: impl Fn() -> f64 + 'static,
    loaded: impl Fn() -> f64 + 'static,
    scrub: impl Fn(f64, bool) + 'static,
) -> Element {
    let value = Rc::new(value);
    let length = Rc::new(length);
    let loaded = Rc::new(loaded);
    let scrub = Rc::new(scrub);
    let id = {
        let (value, length, loaded) = (value.clone(), length.clone(), loaded.clone());
        custom_leaf(
            Some(Rc::new(|w| (w.unwrap_or(200.0).max(80.0), 28.0))),
            false,
            move |p, size, state| {
                let accent = theme_peek(|t| t.accent);
                let total = length().max(f64::EPSILON);
                let frac = |s: f64| (s / total).clamp(0.0, 1.0);
                let (x0, x1) = (PAD, (size.width - PAD).max(PAD + 1.0));
                let at = |s: f64| x0 + (x1 - x0) * frac(s);
                let cy = size.height / 2.0;
                let half = if state.hovered || state.pressed {
                    3.0
                } else {
                    2.0
                };
                p.fill(
                    RoundedRect::new(x0, cy - half, x1, cy + half, half),
                    Color::from_rgba8(255, 255, 255, 70),
                )
                .draw();
                p.fill(
                    RoundedRect::new(x0, cy - half, at(loaded()), cy + half, half),
                    Color::from_rgba8(255, 255, 255, 120),
                )
                .draw();
                let x = at(value());
                p.fill(RoundedRect::new(x0, cy - half, x, cy + half, half), accent)
                    .draw();
                let radius = if state.hovered || state.pressed || state.focused {
                    7.0
                } else {
                    5.0
                };
                p.fill(Circle::new((x, cy), radius), accent).draw();
                focus_ring(
                    p,
                    RoundedRect::new(0.0, 2.0, size.width, size.height - 2.0, 6.0),
                    state,
                );
            },
        )
    };
    {
        let (value, length, loaded) = (value.clone(), length.clone(), loaded.clone());
        redraw_on(id, move || {
            value();
            length();
            loaded();
        });
    }
    {
        let (value, length) = (value.clone(), length.clone());
        expose_number(id, move || Some(value()), Some(0.0), Some(length()), None);
    }
    with_tree(|t| {
        t.set_focusable(id, true);
        t.set_role(id, Role::Slider);
        t.set_cursor(id, Cursor::Pointer);
        t.set_base(id, |s| s.flex_grow = 1.0);
        let mut h = t.handlers_mut(id);
        {
            let (scrub, length) = (scrub.clone(), length.clone());
            let dragging = Cell::new(false);
            let last = Cell::new(0.0f64);
            h.pointer = Some(Rc::new(move |e: &Ptr| {
                match e.phase {
                    Phase::Down if e.button == 0 => dragging.set(true),
                    Phase::Down => return false,
                    Phase::Up | Phase::Cancel => {
                        if dragging.replace(false) && e.phase == Phase::Up {
                            scrub(last.get(), true);
                        }
                        return true;
                    }
                    _ => {}
                }
                if dragging.get() {
                    let w = with_tree(|t| t.size_of(id).0 as f64);
                    let frac = ((e.x - PAD) / (w - 2.0 * PAD).max(1.0)).clamp(0.0, 1.0);
                    last.set(length() * frac);
                    scrub(last.get(), false);
                }
                true
            }));
        }
        let (value, length, scrub) = (value.clone(), length.clone(), scrub.clone());
        h.key = Some(Rc::new(move |k: &ui_events::keyboard::KeyboardEvent| {
            use ui_events::keyboard::{Key, KeyState, NamedKey};
            if k.state != KeyState::Down {
                return false;
            }
            let (now, end) = (value(), length());
            let step = (end / 20.0).clamp(1.0, 10.0);
            let to = match &k.key {
                Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => now + step,
                Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => now - step,
                Key::Named(NamedKey::Home) => 0.0,
                Key::Named(NamedKey::End) => end,
                _ => return false,
            };
            scrub(to.clamp(0.0, end), true);
            true
        }));
    });
    Element::new(id)
}
