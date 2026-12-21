//! Controls drawn by the library: checkbox, switch, radio buttons, slider, progress, spinner.

use std::cell::Cell;
use std::rc::Rc;

use accesskit::Role;
use deltaui_reactive::{Effect, Signal, untrack};
use kurbo::{Arc as KArc, BezPath, Circle, Point, RoundedRect, Size as KSize, Stroke};
use peniko::Color;
use taffy::Style as TStyle;
use taffy::prelude::*;

use crate::haptics::{Haptic, haptic};
use crate::style::Style;
use crate::theme::{theme, theme_peek};
use crate::tree::*;
use crate::view::{Element, IntoText, TextSource, View, apply_style};
use crate::widgets::basic::{Align, column, row, text};

/// Builds a custom leaf of a fixed size (or measured by `measure`).
pub(crate) fn custom_leaf(
    measure: Option<MeasureFn>,
    inherit: bool,
    draw: impl Fn(&mut imaging::Painter<'_>, KSize, PaintState) + 'static,
) -> NodeId {
    with_tree(|t| {
        let id = t.new_custom(Custom {
            measure,
            draw: Some(Rc::new(draw)),
            inherit,
        });
        t.set_tag(id, "canvas");
        id
    })
}

pub(crate) fn fixed(w: f32, h: f32) -> Option<MeasureFn> {
    Some(Rc::new(move |_| (w, h)))
}

/// Redraws `id` whenever the signals `deps` reads change (and when the theme does).
pub(crate) fn redraw_on(id: NodeId, deps: impl Fn() + 'static) {
    Effect::new(move || {
        theme_peek(|_| ());
        let _ = theme();
        deps();
        with_tree(|t| {
            if t.exists(id) {
                t.invalidate(id);
            }
        });
    });
}

thread_local! {
    /// The nodes that redraw every frame (when they are visible).
    static ANIMATED: std::cell::RefCell<std::collections::HashSet<NodeId>> = Default::default();
}

/// Whether anything visible redraws every frame (an idle app must not).
#[cfg(feature = "testing")]
pub(crate) fn animating() -> bool {
    ANIMATED.with(|a| {
        a.borrow()
            .iter()
            .any(|id| with_tree(|t| t.exists(*id) && t.visible(*id)))
    })
}

/// Redraws `id` every frame while it is visible (spinners, indeterminate bars); a hidden one
/// only looks now and then whether it is shown again.
pub(crate) fn animate(id: NodeId) {
    use std::time::Duration;
    ANIMATED.with(|a| a.borrow_mut().insert(id));
    fn step(id: NodeId) {
        let visible = with_tree(|t| {
            if !t.exists(id) {
                return None;
            }
            let v = t.visible(id);
            if v {
                t.invalidate(id);
            }
            Some(v)
        });
        match visible {
            Some(v) => deltaui_reactive::timeout(
                Duration::from_millis(if v { 16 } else { 250 }),
                move || step(id),
            ),
            None => ANIMATED.with(|a| {
                a.borrow_mut().remove(&id);
            }),
        }
    }
    deltaui_reactive::timeout(Duration::from_millis(16), move || step(id));
}

pub(crate) fn secs() -> f64 {
    thread_local! {
        static START: deltaui_reactive::Instant = deltaui_reactive::Instant::now();
    }
    START.with(|s| s.elapsed().as_secs_f64())
}

pub(crate) fn dim(c: Color, disabled: bool) -> Color {
    if disabled {
        c.with_alpha(c.components[3] * 0.45)
    } else {
        c
    }
}

pub(crate) fn focus_ring(p: &mut imaging::Painter<'_>, shape: RoundedRect, state: PaintState) {
    if state.focused {
        p.stroke(shape, &Stroke::new(2.0), theme_peek(|t| t.focus))
            .draw();
    }
}

// --- MARK: Checkbox

/// A checkbox; see [`checkbox`].
pub struct CheckboxView {
    checked: deltaui_reactive::Binding<bool>,
    label: TextSource,
    indeterminate: Option<Box<dyn Fn() -> bool>>,
    on_change: Option<Rc<dyn Fn(bool)>>,
    mods: crate::view::Mods,
}

/// A checkbox bound two-way to `checked`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let subscribed = signal(false);
/// ui! {
///     checkbox(subscribed, "Send me the newsletter")
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let subscribed = signal(false);
/// checkbox(subscribed, "Send me the newsletter")
/// # }; }
/// ```
pub fn checkbox(
    checked: impl Into<deltaui_reactive::Binding<bool>>,
    label: impl IntoText,
) -> CheckboxView {
    let checked: deltaui_reactive::Binding<bool> = checked.into();
    CheckboxView {
        mods: Default::default(),
        checked,
        label: label.into_text(),
        indeterminate: None,
        on_change: None,
    }
}

/// A checkbox for a group of checkboxes (select all): checked when all of `items` are checked,
/// unchecked when none is, and showing the box state when some are. Clicking it checks them
/// all, or unchecks them all if they were all checked.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let toppings = [signal(true), signal(false), signal(false)];
/// ui! {
///     column {
///         checkbox_group(toppings, "All toppings"),
///         checkbox(toppings[0], "Cheese"),
///         checkbox(toppings[1], "Ham"),
///     }
/// }
/// # }; }
/// ```
///
/// For groups that change (a list of to-dos) use [`CheckboxView::indeterminate`] and
/// [`CheckboxView::on_toggle`] with a signal of your own.
pub fn checkbox_group(
    items: impl IntoIterator<Item = impl Into<deltaui_reactive::Binding<bool>>>,
    label: impl IntoText,
) -> CheckboxView {
    let items: Vec<deltaui_reactive::Binding<bool>> = items.into_iter().map(Into::into).collect();
    let all = {
        let items = items.clone();
        move || !items.is_empty() && items.iter().all(|i| i.get())
    };
    let some = {
        let items = items.clone();
        move || items.iter().any(|i| i.get())
    };
    let checked = Signal::new(untrack(&all));
    // The group's box follows its items...
    deltaui_reactive::effect(move || checked.set_if_changed(all()));
    // ...and its clicks set them all.
    checkbox(checked, label)
        .indeterminate(move || some() && !checked.get())
        .on_change(move |value| {
            deltaui_reactive::batch(|| items.iter().for_each(|i| i.set(value)));
        })
}

crate::view::element_view!(
    /// What [`multi_select`] returns.
    MultiSelectView
);

/// A list of checkboxes over a dynamic list of options, with the chosen ones in a set: "these
/// models are granted". `options` is re-read when the signals it reads change; options that
/// disappear stay in `selected` until you remove them.
pub fn multi_select<T: Ord + Clone + 'static>(
    selected: impl Into<deltaui_reactive::Binding<std::collections::BTreeSet<T>>> + 'static,
    options: impl Fn() -> Vec<(T, String)> + 'static,
) -> MultiSelectView {
    MultiSelectView::new(move || {
        let selected: deltaui_reactive::Binding<std::collections::BTreeSet<T>> = selected.into();
        crate::control::dynamic(options, move |options: Vec<(T, String)>| {
            let boxes: Vec<_> = options
                .into_iter()
                .map(|(value, label)| {
                    let checked = Signal::new(selected.with_untracked(|s| s.contains(&value)));
                    // The box follows the set (changed from outside)...
                    let v = value.clone();
                    deltaui_reactive::effect(move || {
                        checked.set_if_changed(selected.with(|s| s.contains(&v)))
                    });
                    // ...and clicks edit it.
                    checkbox(checked, label).on_change(move |on| {
                        selected.update(|s| {
                            if on {
                                s.insert(value.clone());
                            } else {
                                s.remove(&value);
                            }
                        })
                    })
                })
                .collect();
            column(boxes).style(|s| s.gap(6.0))
        })
        .build()
    })
}

impl CheckboxView {
    /// Shows the box state while `f` is true: some, but not all, of a group are checked.
    pub fn indeterminate(mut self, f: impl deltaui_reactive::IntoReactive<bool> + 'static) -> Self {
        let f = deltaui_reactive::IntoReactive::into_reactive(f).into_fn();
        self.indeterminate = Some(Box::new(f));
        self
    }

    /// Called when the person toggles the box, with the new state. `checked` is set first.
    pub fn on_change(mut self, f: impl FnMut(bool) + 'static) -> Self {
        self.on_change = Some(crate::util::shared1(f));
        self
    }

    /// The old name of [`on_change`](Self::on_change).
    #[deprecated(since = "0.1.0", note = "renamed to `on_change`")]
    pub fn on_toggle(self, f: impl FnMut(bool) + 'static) -> Self {
        self.on_change(f)
    }
}

const BOX: f32 = 18.0;

impl crate::view::Widget for CheckboxView {
    fn build_node(self) -> Element {
        let checked = self.checked;
        let mixed: Rc<dyn Fn() -> bool> = match self.indeterminate {
            Some(f) => Rc::from(f),
            None => Rc::new(|| false),
        };
        // How far the box is checked (0–1): it fills and the mark fades in over the theme's
        // state motion.
        let level = {
            let mixed = mixed.clone();
            crate::motion::motion_tween(
                || theme().motion.state,
                move || if checked.get() || mixed() { 1.0 } else { 0.0 },
            )
        };
        let bx = {
            let mixed = mixed.clone();
            custom_leaf(fixed(BOX, BOX), true, move |p, size, state| {
                let t = theme_peek(|t| t.clone());
                let k = level.get_untracked() as f32;
                let mix = untrack(|| mixed());
                let r = RoundedRect::from_origin_size(Point::ZERO, size, (t.radius * 0.4).max(2.0));
                if k < 1.0 {
                    let bg = if state.hovered {
                        t.control_hover
                    } else {
                        t.control
                    };
                    p.fill(r, dim(bg, state.disabled)).draw();
                    p.stroke(
                        r,
                        &Stroke::new(1.0),
                        if state.hovered {
                            t.border_hover
                        } else {
                            t.border
                        },
                    )
                    .draw();
                }
                if k > 0.0 {
                    p.fill(r, dim(t.accent, state.disabled).multiply_alpha(k))
                        .draw();
                    let mark = dim(t.on_accent, state.disabled).multiply_alpha(k);
                    let mut path = BezPath::new();
                    if mix {
                        path.move_to((4.5, 9.0));
                        path.line_to((13.5, 9.0));
                    } else {
                        path.move_to((4.5, 9.5));
                        path.line_to((7.8, 12.8));
                        path.line_to((13.5, 5.8));
                    }
                    p.stroke(
                        &path,
                        &Stroke::new(2.0)
                            .with_caps(kurbo::Cap::Round)
                            .with_join(kurbo::Join::Round),
                        mark,
                    )
                    .draw();
                }
                focus_ring(
                    p,
                    r.rect()
                        .inflate(2.0, 2.0)
                        .to_rounded_rect(t.radius * 0.4 + 2.0),
                    state,
                );
            })
        };
        {
            let mixed = mixed.clone();
            redraw_on(bx, move || {
                checked.get();
                mixed();
                level.get();
            });
        }
        let label = text(self.label).build();
        let id = with_tree(|t| {
            let id = t.new_box(TStyle {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
                },
                ..Default::default()
            });
            t.add_child(id, bx);
            t.add_child(id, label.id);
            t.set_focusable(id, true);
            t.set_role(id, Role::CheckBox);
            let (value_checked, value_mixed) = (checked, mixed.clone());
            t.set_value_fn(
                id,
                Rc::new(move || {
                    if value_mixed() {
                        "[-]"
                    } else if value_checked.get_untracked() {
                        "[X]"
                    } else {
                        "[ ]"
                    }
                    .to_string()
                }),
            );
            t.set_cursor(id, Cursor::Pointer);
            id
        });
        let on_toggle = self.on_change;
        let mixed_click = mixed.clone();
        with_tree(|t| {
            t.set_on_click(
                id,
                Rc::new(move || {
                    haptic(Haptic::Toggle);
                    let new = if untrack(|| mixed_click()) {
                        true
                    } else {
                        !checked.get_untracked()
                    };
                    checked.set(new);
                    if let Some(f) = &on_toggle {
                        f(new);
                    }
                }),
            )
        });
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget CheckboxView);

// --- MARK: Switch

/// An on/off switch bound two-way to `on`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let wifi = signal(true);
/// ui! {
///     row { text("Wi-Fi"), spacer(), switch(wifi) }
/// }
/// # }; }
/// ```
pub fn switch(on: impl Into<deltaui_reactive::Binding<bool>>) -> SwitchView {
    let on: deltaui_reactive::Binding<bool> = on.into();
    SwitchView {
        mods: Default::default(),
        on,
    }
}

/// An on/off switch; see [`switch`].
pub struct SwitchView {
    on: deltaui_reactive::Binding<bool>,
    mods: crate::view::Mods,
}

impl SwitchView {
    /// Called when the user changes the value, with the new state. The bound value is set first;
    /// changes made to it from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut(bool) + 'static) -> Self {
        self.on = self.on.on_set(f);
        self
    }
}

impl crate::view::Widget for SwitchView {
    fn build_node(self) -> Element {
        let on = self.on;
        // How far the switch is on (0–1): the knob slides and the track takes the accent color
        // over the theme's movement motion.
        let level = crate::motion::motion_tween(
            || theme().motion.movement,
            move || if on.get() { 1.0 } else { 0.0 },
        );
        // A closing overlay can still paint this switch after its reactive owner is disposed.
        // Keep the knob at its last painted position for the exit animation.
        let painted_level = Cell::new(level.get_untracked());
        let id = custom_leaf(fixed(38.0, 22.0), false, move |p, size, state| {
            let t = theme_peek(|t| t.clone());
            let k = level
                .try_with_untracked(|k| *k)
                .unwrap_or(painted_level.get());
            painted_level.set(k);
            let kf = k as f32;
            let track = RoundedRect::from_origin_size(Point::ZERO, size, size.height / 2.0);
            let (off, on_color) = if state.hovered {
                (t.control_hover, t.accent_hover)
            } else {
                (t.control_active, t.accent)
            };
            let color = off.lerp_rect(on_color, kf);
            p.fill(track, dim(color, state.disabled)).draw();
            if k < 1.0 {
                p.stroke(track, &Stroke::new(1.0), t.border.multiply_alpha(1.0 - kf))
                    .draw();
            }
            let x = 11.0 + (size.width - 22.0) * k;
            let knob = t.text.lerp_rect(t.on_accent, kf);
            p.fill(
                Circle::new((x, size.height / 2.0), 7.0),
                dim(knob, state.disabled),
            )
            .draw();
            focus_ring(
                p,
                track
                    .rect()
                    .inflate(2.0, 2.0)
                    .to_rounded_rect(size.height / 2.0 + 2.0),
                state,
            );
        });
        redraw_on(id, move || {
            on.get();
            level.get();
        });
        with_tree(|t| {
            t.set_focusable(id, true);
            t.set_role(id, Role::Switch);
            t.set_cursor(id, Cursor::Pointer);
            t.set_on_click(
                id,
                Rc::new(move || {
                    haptic(Haptic::Toggle);
                    on.update(|v| *v = !*v);
                }),
            );
        });
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget SwitchView);

// --- MARK: Radio group

/// A group of radio buttons; `selected` holds the value of the chosen option.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Clone, PartialEq)] enum Size { Small, Large }
/// # fn main() { let _ = {
/// # let size = signal(Size::Small);
/// ui! {
///     radio_group(size, [(Size::Small, "Small"), (Size::Large, "Large")]).horizontal()
/// }
/// # }; }
/// ```
pub fn radio_group<T: PartialEq + Clone + 'static>(
    selected: impl Into<deltaui_reactive::Binding<T>>,
    options: impl IntoIterator<Item = (T, &'static str)>,
) -> RadioGroupView<T> {
    let selected: deltaui_reactive::Binding<T> = selected.into();
    RadioGroupView {
        mods: Default::default(),
        selected,
        options: options.into_iter().collect(),
        horizontal: false,
    }
}

/// A group of radio buttons; see [`radio_group`].
pub struct RadioGroupView<T> {
    selected: deltaui_reactive::Binding<T>,
    options: Vec<(T, &'static str)>,
    horizontal: bool,
    mods: crate::view::Mods,
}

impl<T: PartialEq + Clone + 'static> RadioGroupView<T> {
    /// Called when the user changes the value, with the chosen option. The bound value is set first;
    /// changes made to it from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut(T) + 'static) -> Self {
        self.selected = self.selected.on_set(f);
        self
    }
}

impl<T> RadioGroupView<T> {
    /// Lays the options out in a row instead of a column.
    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }
}

impl<T: PartialEq + Clone + 'static> crate::view::Widget for RadioGroupView<T> {
    fn build_node(self) -> Element {
        let selected = self.selected;
        let items: Vec<Element> = self
            .options
            .into_iter()
            .map(|(value, label)| {
                let option = value.clone();
                let is = move || selected.with(|s| *s == option);
                // How far the option is chosen (0–1): the accent fills it and the dot grows.
                let level = {
                    let is = is.clone();
                    crate::motion::motion_tween(
                        || theme().motion.state,
                        move || if is() { 1.0 } else { 0.0 },
                    )
                };
                let dot = {
                    custom_leaf(fixed(BOX, BOX), true, move |p, size, state| {
                        let t = theme_peek(|t| t.clone());
                        let c = Point::new(size.width / 2.0, size.height / 2.0);
                        let k = level.get_untracked();
                        let bg = if state.hovered {
                            t.control_hover
                        } else {
                            t.control
                        };
                        if k > 0.0 {
                            let a = dim(t.accent, state.disabled).multiply_alpha(k as f32);
                            p.fill(Circle::new(c, 9.0), a).draw();
                            let dot = dim(t.on_accent, state.disabled).multiply_alpha(k as f32);
                            p.fill(Circle::new(c, 9.0 - 5.5 * k), dot).draw();
                        }
                        if k < 1.0 {
                            let off = 1.0 - k as f32;
                            p.fill(
                                Circle::new(c, 9.0),
                                dim(bg, state.disabled).multiply_alpha(off),
                            )
                            .draw();
                            p.stroke(
                                Circle::new(c, 8.5),
                                &Stroke::new(1.0),
                                if state.hovered {
                                    t.border_hover
                                } else {
                                    t.border
                                }
                                .multiply_alpha(off),
                            )
                            .draw();
                        }
                        focus_ring(
                            p,
                            RoundedRect::new(c.x - 11.0, c.y - 11.0, c.x + 11.0, c.y + 11.0, 11.0),
                            state,
                        );
                    })
                };
                redraw_on(dot, move || {
                    level.get();
                });
                let label = text(label).build();
                let id = with_tree(|t| {
                    let id = t.new_box(TStyle {
                        display: Display::Flex,
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::CENTER,
                        gap: Size {
                            width: length(8.0),
                            height: length(0.0),
                        },
                        ..Default::default()
                    });
                    t.add_child(id, dot);
                    t.add_child(id, label.id);
                    t.set_focusable(id, true);
                    t.set_role(id, Role::RadioButton);
                    t.set_cursor(id, Cursor::Pointer);
                    t.set_on_click(
                        id,
                        Rc::new(move || {
                            haptic(Haptic::Toggle);
                            selected.set(value.clone());
                        }),
                    );
                    id
                });
                Element::new(id)
            })
            .collect();
        let group = if self.horizontal {
            row(items).style(|s| s.gap(16.0)).build()
        } else {
            column(items).style(|s| s.gap(6.0)).build()
        };
        let _ = Align::Start;
        group
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[T: PartialEq + Clone + 'static] RadioGroupView<T>);

// --- MARK: Slider

/// A slider; see [`slider`].
pub struct SliderView {
    value: deltaui_reactive::Binding<f64>,
    min: f64,
    max: f64,
    step: Option<f64>,
    mods: crate::view::Mods,
}

impl SliderView {
    /// Called when the user changes the value, with the new value. The bound value is set first;
    /// changes made to it from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut(f64) + 'static) -> Self {
        self.value = self.value.on_set(f);
        self
    }
}

pub(crate) fn slider_bounds(range: std::ops::RangeInclusive<f64>) -> (f64, f64) {
    let (a, b) = range.into_inner();
    if !a.is_finite() || !b.is_finite() || !(b - a).is_finite() {
        return (0.0, 1.0);
    }
    (a.min(b), a.max(b))
}

/// Reversed bounds are sorted. Non-finite bounds or spans fall back to 0 through 1.
///
/// A slider bound two-way to `value`, e.g. `slider(volume, 0.0..=1.0)`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let volume = signal(0.5);
/// ui! {
///     slider(volume, 0.0..=1.0, step: 0.1)
/// }
/// # }; }
/// ```
pub fn slider(
    value: impl Into<deltaui_reactive::Binding<f64>>,
    range: std::ops::RangeInclusive<f64>,
) -> SliderView {
    let value: deltaui_reactive::Binding<f64> = value.into();
    let (min, max) = slider_bounds(range);
    SliderView {
        mods: Default::default(),
        value,
        min,
        max,
        step: None,
    }
}

impl SliderView {
    /// Snaps the value to multiples of `step`.
    pub fn step(mut self, step: f64) -> Self {
        self.step = Some(step);
        self
    }
}

const THUMB: f64 = 8.0;

impl crate::view::Widget for SliderView {
    fn build_node(self) -> Element {
        let SliderView {
            mods: _,
            value,
            min,
            max,
            step,
        } = self;
        let span = (max - min).max(f64::EPSILON);
        let id = custom_leaf(
            Some(Rc::new(|w| (w.unwrap_or(160.0).max(60.0), 22.0))),
            false,
            move |p, size, state| {
                let t = theme_peek(|t| t.clone());
                let frac = ((value.get_untracked() - min) / span).clamp(0.0, 1.0);
                let (x0, x1) = (THUMB, size.width - THUMB);
                let x = x0 + (x1 - x0) * frac;
                let cy = size.height / 2.0;
                let track = RoundedRect::new(x0, cy - 2.0, x1, cy + 2.0, 2.0);
                p.fill(track, dim(t.control_active, state.disabled)).draw();
                p.fill(
                    RoundedRect::new(x0, cy - 2.0, x, cy + 2.0, 2.0),
                    dim(t.accent, state.disabled),
                )
                .draw();
                let thumb = Circle::new((x, cy), THUMB);
                p.fill(
                    thumb,
                    dim(
                        if state.pressed {
                            t.accent_active
                        } else {
                            t.accent
                        },
                        state.disabled,
                    ),
                )
                .draw();
                p.stroke(thumb, &Stroke::new(2.0), dim(t.on_accent, state.disabled))
                    .draw();
                focus_ring(
                    p,
                    RoundedRect::new(
                        x - THUMB - 3.0,
                        cy - THUMB - 3.0,
                        x + THUMB + 3.0,
                        cy + THUMB + 3.0,
                        THUMB + 3.0,
                    ),
                    state,
                );
            },
        );
        redraw_on(id, move || {
            value.get();
        });
        let set = Rc::new(move |v: f64| {
            let v = match step {
                Some(s) if s > 0.0 => (min + ((v - min) / s).round() * s).clamp(min, max),
                _ => v.clamp(min, max),
            };
            value.set_if_changed(v);
        });
        let width = Rc::new(Cell::new(160.0f64));
        expose_number(id, move || Some(value.get()), Some(min), Some(max), step);
        with_tree(|t| {
            t.set_focusable(id, true);
            t.set_role(id, Role::Slider);
            t.set_cursor(id, Cursor::Pointer);
            // The base style stretches the slider in a column.
            t.set_base(id, |s| s.flex_grow = 0.0);
            let mut h = t.handlers_mut(id);
            {
                let set = set.clone();
                h.set_number = Some(Rc::new(move |v| set(v)));
            }
            {
                let set = set.clone();
                let width = width.clone();
                // Follows the pointer from the press to the release; hovering changes nothing.
                let dragging = Cell::new(false);
                h.pointer = Some(Rc::new(move |e: &Ptr| {
                    match e.phase {
                        // The primary button (or a finger); the others have menus and pastes.
                        Phase::Down if e.button == 0 => dragging.set(true),
                        Phase::Down => return false,
                        Phase::Up | Phase::Cancel => dragging.set(false),
                        _ => {}
                    }
                    if dragging.get() && matches!(e.phase, Phase::Down | Phase::Move) {
                        let w = with_tree(|t| t.size_of(id).0 as f64);
                        width.set(w);
                        let frac = ((e.x - THUMB) / (w - 2.0 * THUMB).max(1.0)).clamp(0.0, 1.0);
                        set(min + span * frac);
                    }
                    true
                }));
            }
            let step_by = step.unwrap_or(span / 20.0);
            let set2 = set.clone();
            h.key = Some(Rc::new(move |k: &ui_events::keyboard::KeyboardEvent| {
                use ui_events::keyboard::{Key, KeyState, NamedKey};
                if k.state != KeyState::Down {
                    return false;
                }
                let cur = value.get_untracked();
                match &k.key {
                    Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => set2(cur + step_by),
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => set2(cur - step_by),
                    Key::Named(NamedKey::Home) => set2(min),
                    Key::Named(NamedKey::End) => set2(max),
                    _ => return false,
                }
                true
            }));
        });
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget SliderView);

/// Tells screen readers the number on `id` (read from `read`, kept current) and its range.
pub(crate) fn expose_number(
    id: NodeId,
    read: impl Fn() -> Option<f64> + 'static,
    min: Option<f64>,
    max: Option<f64>,
    step: Option<f64>,
) {
    Effect::new(move || {
        let value = read().map(|value| NumericValue {
            value,
            min,
            max,
            step,
        });
        with_tree(|t| {
            if t.exists(id) {
                t.set_numeric(id, value);
            }
        });
    });
}

// --- MARK: Progress, spinner

crate::view::element_view!(
    /// What [`progress`] returns.
    ProgressView
);

/// A progress bar. `value` returns the fraction done (0 to 1), or `None` while it is unknown (a
/// bar that sweeps back and forth).
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let (done, total) = (signal(3_u32), signal(10_u32));
/// progress(move || Some(done.get() as f64 / total.get() as f64))
/// # }; }
/// ```
pub fn progress(value: impl deltaui_reactive::IntoReactive<Option<f64>> + 'static) -> ProgressView {
    ProgressView::new(move || {
        let value = deltaui_reactive::IntoReactive::into_reactive(value).into_fn();
        const HEIGHT: f32 = 20.0;
        let value = Rc::new(value);
        let v = value.clone();
        let canvas = custom_leaf(
            Some(Rc::new(|w| (w.unwrap_or(160.0).max(40.0), HEIGHT))),
            false,
            move |p, size, state| {
                let t = theme_peek(|t| t.clone());
                let r = size.height / 2.0;
                p.fill(
                    RoundedRect::from_origin_size(Point::ZERO, size, r),
                    dim(t.control_active, state.disabled),
                )
                .draw();
                match untrack(|| v()) {
                    Some(f) => {
                        let w = size.width * f.clamp(0.0, 1.0);
                        if w > 0.0 {
                            p.fill(
                                RoundedRect::new(0.0, 0.0, w, size.height, r.min(w / 2.0)),
                                t.accent,
                            )
                            .draw();
                        }
                    }
                    None => {
                        let phase = (secs() * 0.9).fract();
                        let seg = size.width * 0.35;
                        let x = -seg + (size.width + seg) * phase;
                        let (a, b) = (x.max(0.0), (x + seg).min(size.width));
                        if b > a {
                            p.fill(RoundedRect::new(a, 0.0, b, size.height, r), t.accent)
                                .draw();
                        }
                    }
                }
            },
        );
        redraw_on(canvas, {
            let value = value.clone();
            move || {
                value();
            }
        });
        // The percentage sits in the middle of the bar, and the fill passes through it: it is laid
        // twice, in the color that reads on the track and in the one that reads on the fill, the
        // second inside a box as wide as the fill.
        let percent_text = {
            let value = value.clone();
            move || {
                value()
                    .map(|f| format!("{}%", (f.clamp(0.0, 1.0) * 100.0).round() as i32))
                    .unwrap_or_default()
            }
        };
        // All layers share the one cell of a grid, so they lie on top of each other.
        let cell = |mut style: TStyle| {
            style.grid_row = taffy::Line {
                start: taffy::style_helpers::line(1),
                end: taffy::style_helpers::span(1),
            };
            style.grid_column = taffy::Line {
                start: taffy::style_helpers::line(1),
                end: taffy::style_helpers::span(1),
            };
            style
        };
        let centered = |t: &mut Tree, label: NodeId| {
            let b = t.new_box(cell(TStyle {
                display: Display::Flex,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            }));
            t.add_child(b, label);
            b
        };
        let on_track = text(percent_text.clone()).build();
        let on_fill = text(percent_text).build();
        let root = with_tree(|t| {
            let root = t.new_box(TStyle {
                display: Display::Grid,
                grid_template_columns: vec![taffy::style_helpers::fr(1.0)],
                grid_template_rows: vec![length(HEIGHT)],
                flex_shrink: 0.0,
                ..Default::default()
            });
            t.set_base(canvas, move |b| {
                b.grid_row = taffy::Line {
                    start: taffy::style_helpers::line(1),
                    end: taffy::style_helpers::span(1),
                };
                b.grid_column = taffy::Line {
                    start: taffy::style_helpers::line(1),
                    end: taffy::style_helpers::span(1),
                };
            });
            t.add_child(root, canvas);
            let track_label = centered(t, on_track.id);
            t.add_child(root, track_label);
            // The fill's box clips the second label to the fill.
            let clip = t.new_box(cell(TStyle {
                justify_self: Some(AlignItems::START),
                size: Size {
                    width: percent(0.0),
                    height: auto(),
                },
                ..Default::default()
            }));
            t.set_clip(clip, true);
            let fill_label = centered(t, on_fill.id);
            t.set_base(fill_label, |b| {
                b.size.width = length(0.0);
                b.flex_shrink = 0.0;
            });
            t.add_child(clip, fill_label);
            t.add_child(root, clip);
            // The label inside the clip is as wide as the whole bar.
            let hook = add_layout_hook(Rc::new(move || {
                with_tree(|t| {
                    if !t.exists(root) || t.window_of(root).is_none() {
                        return false;
                    }
                    let w = t.size_of(root).0;
                    if t.base_of(fill_label).size.width != length(w) {
                        t.set_base(fill_label, move |b| b.size.width = length(w));
                        return true;
                    }
                    false
                })
            }));
            deltaui_reactive::on_cleanup(move || remove_layout_hook(hook));
            (root, clip, track_label, fill_label)
        });
        let (root, clip, _track_label, _fill_label) = root;
        // Colors for the two labels, and the fill's width.
        let (on_track_id, on_fill_id) = (on_track.id, on_fill.id);
        Effect::new({
            let value = value.clone();
            move || {
                let th = theme();
                let (off_bar, on_bar) = (th.text_on(th.control), th.text_on(th.accent));
                let f = value();
                with_tree(|t| {
                    t.set_style(on_track_id, Style::default().color(off_bar));
                    t.set_style(on_fill_id, Style::default().color(on_bar));
                    if t.exists(clip) {
                        let share = f.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
                        t.set_base(clip, move |b| b.size.width = percent(share));
                        t.set_displayed(clip, f.is_some());
                    }
                });
            }
        });
        if untrack(|| value()).is_none() {
            animate(canvas);
        } else {
            // A bar that becomes indeterminate later starts sweeping then.
            let value = value.clone();
            let running = Rc::new(Cell::new(false));
            Effect::new(move || {
                if value().is_none() && !running.replace(true) {
                    animate(canvas);
                }
            });
        }
        with_tree(|t| t.set_role(root, Role::ProgressIndicator));
        {
            let value = value.clone();
            expose_number(root, move || value(), Some(0.0), Some(1.0), None);
        }
        let el = Element::new(root);
        apply_style(
            el,
            Some(Rc::new(|s| {
                theme_peek(|t| t.components.progress.clone()).merged(&s)
            })),
        )
    })
}

crate::view::element_view!(
    /// What [`spinner`] returns.
    SpinnerView
);

/// A spinning arc for work of unknown length.
pub fn spinner() -> SpinnerView {
    SpinnerView::new(move || {
        let id = custom_leaf(fixed(24.0, 24.0), false, |p, size, _| {
            let t = theme_peek(|t| t.clone());
            let c = Point::new(size.width / 2.0, size.height / 2.0);
            let r = size.width / 2.0 - 2.0;
            p.stroke(Circle::new(c, r), &Stroke::new(3.0), t.control_active)
                .draw();
            let start = secs() * 5.0;
            let arc = KArc::new(c, (r, r), start, std::f64::consts::PI * 1.1, 0.0);
            p.stroke(
                arc,
                &Stroke::new(3.0).with_caps(kurbo::Cap::Round),
                t.accent,
            )
            .draw();
        });
        animate(id);
        with_tree(|t| t.set_role(id, Role::ProgressIndicator));
        Element::new(id)
    })
}

// --- MARK: Dividers, badge

crate::view::element_view!(
    /// What [`divider`] returns.
    DividerView
);

/// A thin horizontal line.
pub fn divider() -> DividerView {
    DividerView::new(move || line(true))
}

/// A thin vertical line.
pub fn vertical_divider() -> DividerView {
    DividerView::new(move || line(false))
}

fn line(horizontal: bool) -> Element {
    let id = with_tree(|t| {
        t.new_box(TStyle {
            size: if horizontal {
                Size {
                    width: auto(),
                    height: length(1.0),
                }
            } else {
                Size {
                    width: length(1.0),
                    height: auto(),
                }
            },
            align_self: Some(AlignSelf::STRETCH),
            flex_shrink: 0.0,
            ..Default::default()
        })
    });
    apply_style(
        Element::new(id),
        Some(Rc::new(|s: Style| {
            Style::default().background(theme().border).merged(&s)
        })),
    )
}

crate::view::element_view!(
    /// What [`badge`] returns.
    BadgeView
);

/// A small pill with a short text: counts, statuses.
pub fn badge(label: impl IntoText + 'static) -> BadgeView {
    BadgeView::new(move || {
        let t = text(label).font_xsmall().bold().build();
        let id = with_tree(|tr| {
            let id = tr.new_box(TStyle {
                display: Display::Flex,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            });
            tr.add_child(id, t.id);
            id
        });
        apply_style(
            Element::new(id),
            Some(Rc::new(|s| {
                let th = theme();
                let st = Style::default()
                    .padding_xy(th.space(8.0), th.space(2.0))
                    .rounded_pill()
                    .background(th.accent)
                    .color(th.on_accent);
                st.merged(&th.components.badge).merged(&s)
            })),
        )
    })
}
