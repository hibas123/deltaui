//! Selecting text with a finger: a long press (or double tap) selects a word, two handles move
//! the ends of the selection, and a toolbar above it cuts, copies, pastes and selects all.
//!
//! The text editor tells this module where the ends of the selection are ([`TouchUi::set`]);
//! the handles and the toolbar live in layers above the app and send what they do back
//! through [`Ops`].

use std::cell::Cell;
use std::rc::Rc;

use accesskit::Role;
use deltaui_reactive::{Effect, Owner, Signal, effect, spawn_local, untrack};
use kurbo::{BezPath, Circle, Point, Rect};

use crate::theme::theme;
use crate::tree::*;
use crate::view::Element;
use crate::widgets::controls::{custom_leaf, fixed};
use crate::widgets::interact::{InteractAction, InteractFlags, InteractState, interact};
use crate::widgets::overlay::{Follow, OverlaySpec, Side, layer_view};
use crate::widgets::{container, text, wrap};

const HANDLE_W: f64 = 30.0;
const HANDLE_H: f64 = 36.0;
const HANDLE_R: f64 = 10.0;

/// Where the ends of a selection are (window coordinates, at the bottom of the line).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Geo {
    pub start: Point,
    pub end: Point,
    pub line_height: f64,
    /// A caret, no selection.
    pub collapsed: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum End {
    Start,
    End,
}

/// What the touch selection UI can do to the field it belongs to. An operation that is `None`
/// isn't offered (a password can't be copied, static text can't be pasted into).
#[derive(Clone)]
pub(crate) struct Ops {
    /// Starts dragging the given end of the selection.
    pub begin_drag: Rc<dyn Fn(End)>,
    /// Moves the dragged end to a window position.
    pub drag: Rc<dyn Fn(Point)>,
    pub select_all: Rc<dyn Fn()>,
    pub copy: Option<Rc<dyn Fn()>>,
    pub cut: Option<Rc<dyn Fn()>>,
    pub paste: Option<Rc<dyn Fn(String)>>,
}

/// The state of the touch selection UI of one field.
#[derive(Clone, Copy)]
pub(crate) struct TouchUi {
    geo: Signal<Option<Geo>>,
    menu: Signal<bool>,
}

impl TouchUi {
    /// Shows the handles at `geo`, or hides everything.
    pub(crate) fn set(&self, geo: Option<Geo>) {
        // These are the last signals a field makes, so the first to go when it is disposed.
        // It can still be told things then, while its older signals are alive.
        let Some(changed) = self.geo.try_with_untracked(|old| *old != geo) else {
            return;
        };
        if changed {
            self.geo.set(geo);
        }
        if geo.is_none() {
            self.show_menu(false);
        }
    }

    pub(crate) fn show_menu(&self, on: bool) {
        if self.menu.try_with_untracked(|old| *old != on) == Some(true) {
            self.menu.set(on);
        }
    }
}

/// Creates the layers of a field; they show while the state says so.
pub(crate) fn attach(ops: Ops) -> TouchUi {
    let ui = TouchUi {
        geo: Signal::new(None),
        menu: Signal::new(false),
    };
    let (geo, menu) = (ui.geo, ui.menu);
    let open_start = Signal::new(false);
    let open_end = Signal::new(false);
    let open_range = Signal::new(false);
    let open_caret = Signal::new(false);
    effect(move || {
        let g = geo.get();
        let menu = menu.get();
        open_start.set_if_changed(g.is_some_and(|g| !g.collapsed));
        open_end.set_if_changed(g.is_some());
        open_range.set_if_changed(g.is_some_and(|g| !g.collapsed) && menu);
        open_caret.set_if_changed(g.is_some_and(|g| g.collapsed) && menu);
    });

    // Where each layer goes: the handles at the ends, the toolbar above the selection.
    let anchors = move |g: Geo| {
        let point = |p: Point| Rect::new(p.x, p.y, p.x, p.y);
        // The toolbar goes above the selection, or below the handles when there's no room.
        let cx = (g.start.x + g.end.x) / 2.0;
        let toolbar = Rect::new(cx, g.start.y - g.line_height, cx, g.end.y + HANDLE_H);
        [point(g.start), point(g.end), toolbar, toolbar]
    };
    let follows: [Rc<Follow>; 4] = Default::default();
    {
        let follows = follows.clone();
        Effect::new(move || {
            let Some(g) = geo.get() else { return };
            for (f, at) in follows.iter().zip(anchors(g)) {
                f.set(at);
            }
        });
    }

    let layer = |open: Signal<bool>,
                 slot: usize,
                 side: Side,
                 gap: f64,
                 content: Rc<dyn Fn() -> Element>| {
        let follow = follows[slot].clone();
        let _ = layer_view(
            open,
            move || {
                if let Some(g) = untrack(|| geo.get()) {
                    follow.set(anchors(g)[slot]);
                }
                OverlaySpec {
                    follow: Some(follow.clone()),
                    placement: Some((side, gap, true)),
                    ..Default::default()
                }
            },
            content,
        );
    };

    let handle = |end: End| -> Rc<dyn Fn() -> Element> {
        let ops = ops.clone();
        Rc::new(move || handle_view(end, geo, menu, ops.clone()))
    };
    layer(open_start, 0, Side::Below, 0.0, handle(End::Start));
    layer(open_end, 1, Side::Below, 0.0, handle(End::End));
    let range_ops = ops.clone();
    layer(
        open_range,
        2,
        Side::Above,
        10.0,
        Rc::new(move || toolbar(&range_ops, true)),
    );
    let caret_ops = ops;
    layer(
        open_caret,
        3,
        Side::Above,
        10.0,
        Rc::new(move || toolbar(&caret_ops, false)),
    );
    ui
}

/// A drop shape under one end of the selection that can be dragged.
fn handle_view(end: End, geo: Signal<Option<Geo>>, menu: Signal<bool>, ops: Ops) -> Element {
    let node = custom_leaf(
        fixed(HANDLE_W as f32, HANDLE_H as f32),
        false,
        |p, size, _| {
            let color = theme().accent;
            let cx = size.width / 2.0;
            let circle = Circle::new(Point::new(cx, 6.0 + HANDLE_R), HANDLE_R);
            // The tip points at the selection's end.
            let mut tip = BezPath::new();
            tip.move_to(Point::new(cx, 0.0));
            tip.line_to(Point::new(cx - HANDLE_R * 0.8, 6.0 + HANDLE_R * 0.4));
            tip.line_to(Point::new(cx + HANDLE_R * 0.8, 6.0 + HANDLE_R * 0.4));
            tip.close_path();
            p.fill(tip, color).draw();
            p.fill(circle, color).draw();
        },
    );
    let grab = Rc::new(Cell::new((0.0, 0.0)));
    let pressed_at: Rc<Cell<(f64, f64)>> = Rc::default();
    let moved = Rc::new(Cell::new(false));
    let down = Rc::new(Cell::new(false));
    with_tree(|t| {
        t.set_keep_focus(node, true);
        t.set_role(node, Role::Slider);
        t.handlers_mut(node).pointer = Some(Rc::new(move |e: &Ptr| {
            let at = (e.wx, e.wy);
            match e.phase {
                Phase::Down => {
                    down.set(true);
                    pressed_at.set(at);
                    moved.set(false);
                    if let Some(g) = untrack(|| geo.get()) {
                        let tip = if end == End::Start { g.start } else { g.end };
                        grab.set((at.0 - tip.x, at.1 - tip.y));
                    }
                    (ops.begin_drag)(end);
                }
                // Hovering over the handle is not dragging it.
                Phase::Move if down.get() => {
                    let p = pressed_at.get();
                    if (at.0 - p.0).hypot(at.1 - p.1) > 8.0 {
                        moved.set(true);
                    }
                    let line = untrack(|| geo.get()).map_or(20.0, |g| g.line_height);
                    // The finger is below the handle: the selection follows the line above it.
                    let g = grab.get();
                    (ops.drag)(Point::new(at.0 - g.0, at.1 - g.1 - line * 0.5));
                }
                Phase::Cancel => down.set(false),
                Phase::Up => {
                    down.set(false);
                    // Tapping the caret's handle shows or hides the toolbar.
                    let caret = untrack(|| geo.get()).is_some_and(|g| g.collapsed);
                    if caret && !moved.get() {
                        menu.set(!untrack(|| menu.get()));
                    }
                }
                _ => {}
            }
            true
        }));
    });
    Element::new(node)
}

/// A toolbar button. It doesn't take focus, so the text field keeps it.
fn item(label: String, on_activate: impl Fn() + 'static) -> Element {
    let content = crate::view::View::build(container(text(label)));
    with_tree(|t| {
        t.set_style(
            content.id(),
            crate::Style::default().padding_xy(crate::space(14.0), crate::space(10.0)),
        )
    });
    interact(
        content,
        Role::Button,
        InteractFlags {
            activate: true,
            keep_focus: true,
            ..InteractFlags::default()
        },
        InteractState::default(),
        move |a| {
            if matches!(a, InteractAction::Activate(_)) {
                on_activate();
            }
        },
    )
}

/// The buttons over the selection (`range`) or the caret, as far as `ops` allows.
fn toolbar(ops: &Ops, range: bool) -> Element {
    use crate::i18n::ui;
    let mut items: Vec<Element> = Vec::new();
    if range {
        if let Some(cut) = ops.cut.clone() {
            items.push(item(ui("cut").get(), move || cut()));
        }
        if let Some(copy) = ops.copy.clone() {
            items.push(item(ui("copy").get(), move || copy()));
        }
    }
    if let Some(paste) = ops.paste.clone() {
        items.push(item(ui("paste").get(), move || {
            // Reading the clipboard is asynchronous (the web); the owner outlives this toolbar.
            let paste = paste.clone();
            Owner::new_root().with(|| {
                spawn_local(async move {
                    if let Some(text) = crate::clipboard::read_text().await {
                        paste(text);
                    }
                });
            });
        }));
    }
    let select_all = ops.select_all.clone();
    items.push(item(ui("select_all").get(), move || select_all()));
    // Wraps onto a second line when the buttons don't fit next to each other.
    let bar = container(wrap(items).gap(0.0));
    let t = theme();
    let style = crate::Style::default()
        .background(t.surface)
        .border(crate::theme::border_width(), t.border)
        .rounded()
        .shadow_of(crate::theme::shadow_small())
        .color(t.text);
    let bar = crate::view::View::build(bar);
    with_tree(|tree| tree.set_style(bar.id(), style));
    bar
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltaui_reactive::Owner;

    /// A field that is being disposed can still be told something, such as that it lost the
    /// focus: the signals here are the last ones it made, so they go first.
    #[test]
    fn a_field_that_is_gone_can_still_report_its_selection() {
        let owner = Owner::new_root();
        let ui = owner.with(|| TouchUi {
            geo: Signal::new(None),
            menu: Signal::new(false),
        });
        owner.dispose();
        let somewhere = Geo {
            start: Point::ZERO,
            end: Point::ZERO,
            line_height: 1.0,
            collapsed: true,
        };
        ui.set(Some(somewhere));
        ui.set(None);
        ui.show_menu(true);
    }
}
