//! A custom view built straight on the node tree.
//!
//! The swatch is a custom leaf: it reports its own size, draws itself and handles clicks. Its
//! color is bound to a closure (reactive): the effect only asks for a redraw of the one node.
//!
//! `cargo run -p deltaui --example custom_widget`

use std::rc::Rc;

use deltaui::Element;
use deltaui::kurbo::{RoundedRect, Size};
use deltaui::low_level::{Custom, with_tree};
use deltaui::prelude::*;

/// A square color swatch that calls `on_click` when pressed.
fn swatch(color: impl Fn() -> Color + 'static, on_click: impl Fn() + 'static) -> Element {
    // What is drawn is read from this signal, so a change of color repaints just this node.
    let current = signal(Color::from_rgb8(0x3b, 0x82, 0xf6));
    effect(move || current.set(color()));
    let node = with_tree(|t| {
        t.new_custom(Custom {
            measure: Some(Rc::new(|_| (64.0, 64.0))),
            draw: Some(Rc::new(move |painter, size: Size, _state| {
                let shape = RoundedRect::from_rect(size.to_rect(), 12.0);
                painter.fill(shape, current.get_untracked()).draw();
            })),
            inherit: false,
        })
    });
    // Redraw when the color changes.
    effect(move || {
        let _ = current.get();
        with_tree(|t| {
            if t.exists(node) {
                t.invalidate(node);
            }
        });
    });
    with_tree(|t| {
        t.set_on_click(node, Rc::new(on_click));
        t.set_cursor(node, Cursor::Pointer);
    });
    Element::new(node)
}

fn main() {
    App::new("Custom widget")
        .size(320.0, 200.0)
        .run(|| {
            let hue = signal(210.0_f64);
            let clicks = signal(0);
            ui! {
                column {
                    style { padding: 20.0, gap: 12.0 },
                    swatch(
                        move || hsl(hue.get(), 0.8, 0.55),
                        move || {
                            hue.update(|h| *h = (*h + 40.0) % 360.0);
                            clicks.update(|c| *c += 1);
                        },
                    ),
                    text("{clicks} clicks")
                }
            }
        })
        .unwrap();
}

/// A color from hue (degrees), saturation and lightness.
fn hsl(h: f64, s: f64, l: f64) -> Color {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color::new([(r + m) as f32, (g + m) as f32, (b + m) as f32, 1.0])
}
