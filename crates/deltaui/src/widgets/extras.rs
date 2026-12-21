//! Range sliders, wrapping layouts, chips and tag inputs, breadcrumbs, pagination,
//! banners, accordions and step indicators.

use std::cell::Cell;
use std::rc::Rc;

use accesskit::Role;
use deltaui_reactive::{Signal, StoredValue};
use kurbo::{RoundedRect, Stroke};
use ui_events::keyboard::{Key, KeyState, NamedKey};

use crate::theme::{theme, theme_peek};
use crate::tree::*;
use crate::view::{AnyView, Element, IntoText, View, ViewExt, ViewSeq};
use crate::widgets::controls::{custom_leaf, dim, redraw_on};
use crate::widgets::menu::{MenuAnchor, menu, menu_layer};
use crate::widgets::{
    Icon, InteractAction, InteractFlags, InteractState, button, column, container, icon, interact,
    link, row, text, text_input,
};

// --- MARK: Range slider

const THUMB: f64 = 8.0;

/// A slider with two thumbs choosing a range (`low` ≤ `high`) within `range`. Drag the
/// nearer thumb; arrow keys move the active thumb, Space switches thumbs.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let (low, high) = (signal(20.0), signal(80.0));
/// ui! {
///     range_slider(low, high, 0.0..=100.0, step: 5.0)
/// }
/// # }; }
/// ```
/// Reversed bounds are sorted. Non-finite bounds or spans fall back to 0 through 1.
pub fn range_slider(
    low: impl Into<deltaui_reactive::Binding<f64>>,
    high: impl Into<deltaui_reactive::Binding<f64>>,
    range: std::ops::RangeInclusive<f64>,
) -> RangeSliderView {
    RangeSliderView {
        mods: Default::default(),
        low: low.into(),
        high: high.into(),
        range,
        step: 0.0,
    }
}

/// A range slider; see [`range_slider`].
pub struct RangeSliderView {
    low: deltaui_reactive::Binding<f64>,
    high: deltaui_reactive::Binding<f64>,
    range: std::ops::RangeInclusive<f64>,
    step: f64,
    mods: crate::view::Mods,
}

impl RangeSliderView {
    /// Called when the user moves a thumb, with the new `(low, high)`. The bound values are set
    /// first; changes made to them from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut((f64, f64)) + 'static) -> Self {
        let f = crate::util::shared1(f);
        let (low, high) = (self.low, self.high);
        let g = f.clone();
        self.low = low.on_set(move |l| f((l, high.get_untracked())));
        self.high = high.on_set(move |h| g((low.get_untracked(), h)));
        self
    }
}

impl RangeSliderView {
    /// Values snap to multiples of `step` (from the range's start).
    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }
}

impl crate::view::Widget for RangeSliderView {
    fn build_node(self) -> Element {
        let (low, high) = (self.low, self.high);
        let (min, max) = super::controls::slider_bounds(self.range);
        let step = self.step;
        let span = (max - min).max(f64::EPSILON);
        // The thumb arrow keys move (0: low, 1: high).
        let active = Rc::new(Cell::new(0usize));
        let draw_active = active.clone();
        let id = custom_leaf(
            Some(Rc::new(|w| {
                (
                    w.unwrap_or(240.0).clamp(80.0, 240.0),
                    (THUMB * 2.0 + 8.0) as f32,
                )
            })),
            false,
            move |p, size, state| {
                let t = theme_peek(|t| t.clone());
                let x_of = |v: f64| {
                    THUMB + ((v - min) / span).clamp(0.0, 1.0) * (size.width - 2.0 * THUMB)
                };
                let (xl, xh) = (x_of(low.get_untracked()), x_of(high.get_untracked()));
                let y = size.height / 2.0;
                let track = |x0: f64, x1: f64| RoundedRect::new(x0, y - 2.0, x1, y + 2.0, 2.0);
                p.fill(
                    track(THUMB, size.width - THUMB),
                    dim(t.control_active, state.disabled),
                )
                .draw();
                p.fill(track(xl, xh), dim(t.accent, state.disabled)).draw();
                let corner = t.radius_pill().min(THUMB);
                let knob = |x: f64, grow: f64| {
                    let r = THUMB + grow;
                    RoundedRect::new(x - r, y - r, x + r, y + r, (corner + grow).max(0.0))
                };
                for (i, x) in [xl, xh].into_iter().enumerate() {
                    p.fill(knob(x, 0.0), dim(t.accent, state.disabled)).draw();
                    p.fill(knob(x, -3.0), dim(t.on_accent, state.disabled))
                        .draw();
                    if state.focused && i == draw_active.get() {
                        p.stroke(knob(x, 2.5), &Stroke::new(2.0), t.focus).draw();
                    }
                }
            },
        );
        redraw_on(id, move || {
            low.get();
            high.get();
        });
        let snap = move |v: f64| {
            let v = v.clamp(min, max);
            if step > 0.0 {
                (((v - min) / step).round() * step + min).clamp(min, max)
            } else {
                v
            }
        };
        let set_active = {
            let active = active.clone();
            Rc::new(move |v: f64| {
                let v = snap(v);
                deltaui_reactive::batch(|| {
                    if active.get() == 0 {
                        low.set_if_changed(v.min(high.get_untracked()));
                    } else {
                        high.set_if_changed(v.max(low.get_untracked()));
                    }
                });
            })
        };
        {
            // The thumb that has the keyboard is the value a screen reader reads and sets.
            let active = active.clone();
            crate::widgets::controls::expose_number(
                id,
                move || {
                    Some(if active.get() == 0 {
                        low.get()
                    } else {
                        high.get()
                    })
                },
                Some(min),
                Some(max),
                (step > 0.0).then_some(step),
            );
        }
        with_tree(|t| {
            t.set_focusable(id, true);
            t.set_role(id, Role::Slider);
            t.set_cursor(id, Cursor::Pointer);
            t.set_base(id, |s| s.flex_grow = 0.0);
            let mut h = t.handlers_mut(id);
            {
                let set_active = set_active.clone();
                h.set_number = Some(Rc::new(move |v| set_active(v)));
            }
            {
                let (set_active, active) = (set_active.clone(), active.clone());
                let dragging = Cell::new(false);
                h.pointer = Some(Rc::new(move |e: &Ptr| {
                    match e.phase {
                        // The primary button (or a finger); the others have menus and pastes.
                        Phase::Down if e.button == 0 => dragging.set(true),
                        Phase::Down => return false,
                        Phase::Up | Phase::Cancel => dragging.set(false),
                        _ => {}
                    }
                    if e.phase == Phase::Down || (e.phase == Phase::Move && dragging.get()) {
                        let w = with_tree(|t| t.size_of(id).0 as f64);
                        let x_of =
                            |v: f64| THUMB + ((v - min) / span).clamp(0.0, 1.0) * (w - 2.0 * THUMB);
                        if e.phase == Phase::Down {
                            // The nearer thumb (the high one if they overlap and we're right of it).
                            let (dl, dh) = (
                                (e.x - x_of(low.get_untracked())).abs(),
                                (e.x - x_of(high.get_untracked())).abs(),
                            );
                            active.set(
                                if dh < dl || (dh == dl && e.x > x_of(high.get_untracked())) {
                                    1
                                } else {
                                    0
                                },
                            );
                        }
                        let frac = ((e.x - THUMB) / (w - 2.0 * THUMB).max(1.0)).clamp(0.0, 1.0);
                        set_active(min + span * frac);
                    }
                    true
                }));
            }
            let step_by = if step > 0.0 { step } else { span / 100.0 };
            let active_key = active.clone();
            h.key = Some(Rc::new(move |k: &ui_events::keyboard::KeyboardEvent| {
                if k.state != KeyState::Down {
                    return false;
                }
                let current = if active_key.get() == 0 {
                    low.get_untracked()
                } else {
                    high.get_untracked()
                };
                let v = match &k.key {
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => current - step_by,
                    Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => current + step_by,
                    Key::Named(NamedKey::PageDown) => current - step_by * 10.0,
                    Key::Named(NamedKey::PageUp) => current + step_by * 10.0,
                    Key::Named(NamedKey::Home) => min,
                    Key::Named(NamedKey::End) => max,
                    // Space switches between the thumbs.
                    Key::Character(c) if c == " " => {
                        active_key.set(1 - active_key.get());
                        with_tree(|t| t.invalidate(id));
                        return true;
                    }
                    _ => return false,
                };
                set_active(v);
                true
            }));
        });
        Element::new(id)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget RangeSliderView);

// --- MARK: Wrap

/// Children laid out in rows that wrap onto new lines when space runs out.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// ui! {
///     wrap(gap: 6.0) { chip("Rust"), chip("Wasm"), chip("GPU") }
/// }
/// # }; }
/// ```
///
/// For items from a list, wrap a keyed [`for_each`](crate::for_each): items that stay keep
/// their nodes (and state) when others come and go, nothing is rebuilt.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// let tags = signal(vec!["rust".to_string(), "gui".to_string()]);
/// wrap(for_each(move || tags.get(), |t| t.clone(), |t| chip(t))).gap(6.0)
/// # }; }
/// ```
pub fn wrap<C: ViewSeq>(children: C) -> WrapView<C> {
    WrapView {
        mods: Default::default(),
        children,
        gap: 6.0,
        center: false,
    }
}

/// A wrapping layout; see [`wrap`].
pub struct WrapView<C> {
    children: C,
    gap: f64,
    center: bool,
    mods: crate::view::Mods,
}

impl<C> WrapView<C> {
    /// Space between items and lines (default 6).
    pub fn gap(mut self, gap: f64) -> Self {
        self.gap = gap;
        self
    }

    /// Centers the items of a line vertically. By default they start at the top of the line,
    /// so cards of different heights line up.
    pub fn center_items(mut self) -> Self {
        self.center = true;
        self
    }
}

impl<C: ViewSeq> crate::view::Widget for WrapView<C> {
    fn build_node(self) -> Element {
        let (gap, center) = (self.gap, self.center);
        let element = row(self.children).build();
        with_tree(|t| {
            t.set_base(element.id, move |b| {
                b.flex_wrap = taffy::FlexWrap::Wrap;
                b.align_items = if center {
                    taffy::AlignItems::CENTER
                } else {
                    taffy::AlignItems::START
                };
                b.align_content = taffy::AlignContent::START;
                b.gap = taffy::Size {
                    width: taffy::prelude::length(gap as f32),
                    height: taffy::prelude::length(gap as f32),
                };
                b.min_size.width = taffy::prelude::length(0.0);
                b.max_size.width = taffy::prelude::percent(1.0);
            });
            // An item wider than the line shrinks to it.
            for c in t.node(element.id).children.clone() {
                t.set_base(c, |b| b.max_size.width = taffy::prelude::percent(1.0));
            }
        });
        element
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[C: ViewSeq] WrapView<C>);

// --- MARK: Chips and tags

/// A small pill: a label with an optional remove button, optionally clickable or selected.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let tags = signal(vec![String::from("Rust")]);
/// ui! {
///     chip("Rust", on_remove: move || tags.update(|t| t.retain(|x| x != "Rust")))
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
/// # let tags = signal(vec![String::from("Rust")]);
/// chip("Rust").on_remove(move || tags.update(|t| t.retain(|x| x != "Rust")))
/// # }; }
/// ```
pub fn chip(label: impl IntoText) -> ChipView {
    ChipView {
        mods: Default::default(),
        label: label.into_text(),
        on_click: None,
        on_remove: None,
        selected: None,
    }
}

/// A chip; see [`chip`].
pub struct ChipView {
    label: crate::view::TextSource,
    on_click: Option<Rc<dyn Fn()>>,
    on_remove: Option<Rc<dyn Fn()>>,
    selected: Option<Rc<dyn Fn() -> bool>>,
    mods: crate::view::Mods,
}

impl ChipView {
    /// Clickable (e.g. filter chips).
    pub fn on_click(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_click = Some(crate::util::shared0(f));
        self
    }

    /// Shows a remove button.
    pub fn on_remove(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_remove = Some(crate::util::shared0(f));
        self
    }

    /// Highlighted while `f` returns true (filter chips).
    pub fn selected(mut self, f: impl deltaui_reactive::IntoReactive<bool> + 'static) -> Self {
        let f = deltaui_reactive::IntoReactive::into_reactive(f).into_fn();
        self.selected = Some(Rc::new(f));
        self
    }
}

impl crate::view::Widget for ChipView {
    fn build_node(self) -> Element {
        let remove = self.on_remove.map(|f| {
            button(icon(Icon::Close).size(12.0))
                .on_click(move || f())
                .style(|s| {
                    s.padding(1.0)
                        .min_height(0.0)
                        .radius(999.0)
                        .background(peniko::Color::TRANSPARENT)
                        .border_color(peniko::Color::TRANSPARENT)
                        .when_hovered(|s| s.background(theme().control_active))
                })
                .label(crate::i18n::ui("remove"))
                .tooltip(crate::i18n::ui("remove"))
        });
        let selected = self.selected.clone();
        let content = row((
            selected.clone().map(|s| {
                crate::widgets::icon(move || if s() { Icon::Check } else { Icon::None })
                    .style(|st| st.width(14.0))
            }),
            text(self.label),
            remove,
        ))
        .style(|s| s.gap(4.0))
        .build();
        let clickable = self.on_click.is_some();
        let on_click = self.on_click;
        let element = interact(
            content,
            if clickable {
                Role::Button
            } else {
                Role::GenericContainer
            },
            InteractFlags {
                focusable: clickable,
                activate: clickable,
                ..Default::default()
            },
            InteractState::default(),
            move |action| {
                if let (InteractAction::Activate(_), Some(f)) = (action, &on_click) {
                    f();
                }
            },
        );
        element
            .style(move |s| {
                let t = theme();
                let on = selected.as_ref().is_some_and(|f| f());
                let s = s
                    .padding_xy(10.0, 3.0)
                    .radius(crate::theme::radius_pill())
                    .border(crate::theme::border_width(), t.border);
                let s = if on {
                    s.background(t.accent.with_alpha(0.25))
                } else {
                    s.background(t.control)
                };
                s.when(clickable, |s| {
                    s.when_hovered(|s| s.background(t.control_hover))
                })
                .when_focused(|s| s.border_color(t.focus))
            })
            .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget ChipView);

/// A field for a list of tags: chips with remove buttons and an input; Enter or a comma
/// adds a tag, Backspace in the empty input removes the last one.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let tags = signal(Vec::<String>::new());
/// ui! {
///     tag_input(tags)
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
/// # let tags = signal(Vec::<String>::new());
/// tag_input(tags)
/// # }; }
/// ```
pub fn tag_input(tags: impl Into<deltaui_reactive::Binding<Vec<String>>>) -> TagInputView {
    TagInputView {
        tags: tags.into(),
        suggestions: None,
        mods: Default::default(),
    }
}

/// A tag input; see [`tag_input`].
pub struct TagInputView {
    tags: deltaui_reactive::Binding<Vec<String>>,
    suggestions: Option<TagSuggestions>,
    mods: crate::view::Mods,
}

impl TagInputView {
    /// Suggestions under the field while typing: `f` gets the text typed so far and returns
    /// what to offer (tags that are added already are left out). Arrow keys and Enter or a
    /// click take one; Enter on typed text adds it as a new tag, so the user isn't limited to
    /// the suggestions.
    ///
    /// ```no_run
    /// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
    /// # use deltaui::prelude::*;
    /// # use deltaui::*;
    /// # fn main() { let _ = {
    /// # let tags = signal(Vec::<String>::new());
    /// # let known = vec![String::from("rust"), String::from("wasm")];
    /// tag_input(tags).suggestions(move |q| {
    ///     known.iter().filter(|k| k.contains(q)).cloned().collect()
    /// })
    /// # }; }
    /// ```
    pub fn suggestions(mut self, f: impl Fn(&str) -> Vec<String> + 'static) -> Self {
        self.suggestions = Some(Rc::new(f));
        self
    }

    /// Called when the user adds or removes a tag, with the new list. The bound value is set
    /// first; changes made to it from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut(Vec<String>) + 'static) -> Self {
        self.tags = self.tags.on_set(f);
        self
    }
}

impl crate::view::Widget for TagInputView {
    fn build_node(self) -> Element {
        build_tag_input(self.tags, self.suggestions)
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget TagInputView);

/// Like [`tag_input`], with suggestions under the field while typing.
#[deprecated(since = "0.1.0", note = "use `tag_input(tags).suggestions(f)`")]
pub fn tag_input_with(
    tags: impl Into<deltaui_reactive::Binding<Vec<String>>>,
    suggestions: impl Fn(&str) -> Vec<String> + 'static,
) -> TagInputView {
    tag_input(tags).suggestions(suggestions)
}

type TagSuggestions = Rc<dyn Fn(&str) -> Vec<String>>;

fn build_tag_input(
    tags: deltaui_reactive::Binding<Vec<String>>,
    suggestions: Option<TagSuggestions>,
) -> Element {
    let draft = Signal::new(String::new());
    let add = move |text: &str| {
        let tag = text.trim().trim_end_matches(',').trim().to_string();
        if !tag.is_empty() && !tags.with_untracked(|t| t.contains(&tag)) {
            tags.update(|t| t.push(tag));
        }
        draft.set(String::new());
    };
    // A typed comma adds the tag right away.
    deltaui_reactive::Effect::new(move || {
        let text = draft.get();
        if text.contains(',') {
            deltaui_reactive::untrack(|| {
                for part in text.split(',') {
                    add(part);
                }
            });
        }
    });
    let chips = crate::control::dynamic(
        move || tags.get(),
        move |list: Vec<String>| {
            wrap(
                list.into_iter()
                    .map(|tag| {
                        let remove = tag.clone();
                        chip(tag)
                            .on_remove(move || tags.update(|t| t.retain(|x| *x != remove)))
                            .into_any()
                    })
                    .collect::<Vec<_>>(),
            )
            .into_any()
        },
    );
    let input: crate::view::AnyView = match suggestions {
        Some(suggest) => crate::widgets::combobox(draft, move |query| {
            let taken = tags.get_untracked();
            suggest(query)
                .into_iter()
                .filter(|s| !taken.contains(s))
                .collect()
        })
        .placeholder(crate::i18n::ui("add_tag"))
        .on_select(move |text| add(&text))
        .on_submit(move |text| add(&text))
        .bare()
        .into_any(),
        None => text_input(draft)
            .placeholder(crate::i18n::ui("add_tag"))
            .on_submit(move |text| add(&text))
            .style(|s| {
                s.fill_width()
                    .border(0.0, peniko::Color::TRANSPARENT)
                    .background(peniko::Color::TRANSPARENT)
            })
            .into_any(),
    };
    // Backspace in the empty input removes the last tag (the text field would swallow it).
    let focused = StoredValue::new(false);
    crate::shortcuts::capture_keys(move |key, modifiers| {
        if key == NamedKey::Backspace
            && modifiers.is_empty()
            && focused.get_value()
            && draft.with_untracked(String::is_empty)
            && tags.with_untracked(|t| !t.is_empty())
        {
            tags.update(|t| {
                t.pop();
            });
            return true;
        }
        false
    });
    let input = {
        let element = input.build();
        interact(
            element,
            Role::GenericContainer,
            InteractFlags {
                watch: true,
                ..Default::default()
            },
            InteractState::default(),
            move |action| {
                if let InteractAction::FocusWithin(f) = action {
                    focused.update_value(|v| *v = *f);
                }
            },
        )
        .style(|s| s.fill_width())
    };
    column((chips, input))
        .style(|s| {
            let t = theme();
            s.gap(4.0)
                .padding(6.0)
                .rounded()
                .border(crate::theme::border_width(), t.border_input)
                .background(t.input_background)
                .fill_width()
        })
        .build()
}

// --- MARK: Breadcrumbs

crate::view::element_view!(
    /// What [`breadcrumbs`] returns.
    BreadcrumbsView
);

/// A path of links (`Home › Projects › deltaui`); the last item is the current one. Long
/// paths collapse their middle into a "…" menu.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let path = signal(vec![(1, String::from("Home")), (2, String::from("Docs"))]);
/// # let go_to = |key: i32| {};
/// ui! {
///     breadcrumbs(move || path.get(), move |key| go_to(key))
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
/// # let path = signal(vec![(1, String::from("Home")), (2, String::from("Docs"))]);
/// # let go_to = |key: i32| {};
/// breadcrumbs(move || path.get(), move |key| go_to(key))
/// # }; }
/// ```
pub fn breadcrumbs<K: Clone + 'static>(
    items: impl Fn() -> Vec<(K, String)> + 'static,
    on_select: impl FnMut(K) + 'static,
) -> BreadcrumbsView {
    BreadcrumbsView::new(move || {
        let on_select: Rc<dyn Fn(K)> = crate::util::shared1(on_select);
        let items = Rc::new(items);
        let labels = items.clone();
        crate::control::dynamic(
            move || labels().into_iter().map(|(_, l)| l).collect::<Vec<_>>(),
            {
                move |_labels| {
                    let list = items();
                    let count = list.len();
                    // Keep the first and the last two; the rest goes into "…".
                    let collapsed = count > 4;
                    let mut parts: Vec<AnyView> = Vec::new();
                    let separator = || {
                        icon(Icon::ChevronRight)
                            .style(|s| s.color(theme().text_muted))
                            .into_any()
                    };
                    for (index, (key, label)) in list.iter().cloned().enumerate() {
                        if collapsed && index > 0 && index < count - 2 {
                            if index == 1 {
                                let hidden: Vec<(K, String)> = list[1..count - 2].to_vec();
                                let on_select = on_select.clone();
                                parts.push(separator());
                                parts.push(ellipsis_menu(hidden, on_select));
                            }
                            continue;
                        }
                        if index > 0 {
                            parts.push(separator());
                        }
                        if index + 1 == count {
                            parts.push(text(label).bold().into_any());
                        } else {
                            let on_select = on_select.clone();
                            parts.push(link(label, move || on_select(key.clone())).into_any());
                        }
                    }
                    let crumbs = row(parts).style(|s| s.gap(4.0)).build();
                    interact(
                        crumbs,
                        Role::Navigation,
                        InteractFlags::default(),
                        InteractState {
                            label: Some(crate::i18n::ui("breadcrumbs").get()),
                            ..Default::default()
                        },
                        |_| {},
                    )
                    .into_any()
                }
            },
        )
        .build()
    })
}

fn ellipsis_menu<K: Clone + 'static>(
    hidden: Vec<(K, String)>,
    on_select: Rc<dyn Fn(K)>,
) -> AnyView {
    let open = Signal::new(false);
    let more = button("…")
        .on_click(move || open.update(|o| *o = !*o))
        .style(|s| {
            s.padding_xy(6.0, 0.0)
                .min_height(0.0)
                .background(peniko::Color::TRANSPARENT)
                .border_color(peniko::Color::TRANSPARENT)
        })
        .build();
    let anchor = more.id;
    let hidden = Rc::new(hidden);
    menu_layer(
        open,
        Rc::new(std::cell::Cell::new(MenuAnchor::Below(anchor))),
        Rc::new(move || {
            hidden.iter().cloned().fold(menu(), |m, (key, label)| {
                let on_select = on_select.clone();
                m.item(label, move || on_select(key.clone()))
            })
        }),
        None,
        Rc::new(std::cell::Cell::new(false)),
    );
    more.into_any()
}

// --- MARK: Pagination

crate::view::element_view!(
    /// What [`pagination`] returns.
    PaginationView
);

/// Page buttons for `page` (1-based) out of `page_count()`: previous/next and the pages
/// around the current one, with "…" gaps.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let (page, total_pages) = (signal(1_usize), signal(10_usize));
/// ui! {
///     pagination(page, move || total_pages.get())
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
/// # let (page, total_pages) = (signal(1_usize), signal(10_usize));
/// pagination(page, move || total_pages.get())
/// # }; }
/// ```
pub fn pagination(
    page: impl Into<deltaui_reactive::Binding<usize>> + 'static,
    page_count: impl deltaui_reactive::IntoReactive<usize> + 'static,
) -> PaginationView {
    PaginationView::new(move || {
        let page_count = deltaui_reactive::IntoReactive::into_reactive(page_count).into_fn();
        let page: deltaui_reactive::Binding<usize> = page.into();
        crate::control::dynamic(
            move || (page.get(), page_count()),
            move |(current, count)| {
                let count = count.max(1);
                let mut shown: Vec<usize> =
                    vec![1, count, current.saturating_sub(1), current, current + 1]
                        .into_iter()
                        .filter(|p| *p >= 1 && *p <= count)
                        .collect();
                shown.sort_unstable();
                shown.dedup();
                let mut items: Vec<AnyView> = Vec::new();
                let nav = |label: Icon, target: Option<usize>, tip: crate::i18n::Tr| {
                    let enabled = target.is_some();
                    button(icon(label))
                        .label(tip.clone())
                        .on_click(move || {
                            if let Some(t) = target {
                                page.set(t);
                            }
                        })
                        .disabled(move || !enabled)
                        .style(|s| s.padding_xy(6.0, 4.0))
                        .tooltip(tip)
                        .into_any()
                };
                let previous = nav(
                    Icon::ChevronLeft,
                    (current > 1).then(|| current - 1),
                    crate::i18n::ui("previous_page"),
                );
                let mut last = 0;
                for p in shown {
                    if p > last + 1 {
                        items.push(
                            text("…")
                                .style(|s| s.color(theme().text_muted).padding_xy(4.0, 0.0))
                                .into_any(),
                        );
                    }
                    last = p;
                    let is_current = p == current;
                    items.push(
                        button(p.to_string())
                            .on_click(move || page.set(p))
                            .style(move |s| {
                                let t = theme();
                                s.padding_xy(9.0, 4.0)
                                    .min_height(0.0)
                                    .when(is_current, |s| {
                                        s.background(t.accent)
                                            .border_color(t.accent)
                                            .color(t.on_accent)
                                    })
                            })
                            .into_any(),
                    );
                }
                let next = nav(
                    Icon::ChevronRight,
                    (current < count).then(|| current + 1),
                    crate::i18n::ui("next_page"),
                );
                // As wide as the container: the arrows at its edges, the pages between them
                // with the free space spread out, onto a second line only when too narrow.
                let pages = wrap(items).gap(4.0).center_items().build();
                with_tree(|t| {
                    t.set_base(pages.id, |b| {
                        b.justify_content = taffy::JustifyContent::SPACE_BETWEEN;
                        b.flex_grow = 1.0;
                        b.flex_basis = taffy::prelude::length(0.0);
                    })
                });
                row((previous, pages, next))
                    .align(crate::widgets::Align::Center)
                    .style(|s| s.gap(4.0).fill_width())
                    .into_any()
            },
        )
        .build()
    })
}

crate::view::element_view!(
    /// What [`load_more`] returns.
    LoadMoreView
);

/// A "Load more" button that shows a spinner while `loading()` and hides once
/// `has_more()` is false.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let (loading, has_more) = (signal(false), signal(true));
/// # let load_next_page = || {};
/// ui! {
///     load_more(move || loading.get(), move || has_more.get(), load_next_page)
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
/// # let (loading, has_more) = (signal(false), signal(true));
/// # let load_next_page = || {};
/// load_more(move || loading.get(), move || has_more.get(), load_next_page)
/// # }; }
/// ```
pub fn load_more(
    loading: impl deltaui_reactive::IntoReactive<bool> + 'static,
    has_more: impl deltaui_reactive::IntoReactive<bool> + 'static,
    on_load: impl FnMut() + 'static,
) -> LoadMoreView {
    LoadMoreView::new(move || {
        let has_more = deltaui_reactive::IntoReactive::into_reactive(has_more).into_fn();
        let loading = deltaui_reactive::IntoReactive::into_reactive(loading).into_fn();
        let loading = Rc::new(loading);
        let on_load = crate::util::shared0(on_load);
        crate::control::show(has_more, move || {
            let (loading, on_load) = (loading.clone(), on_load.clone());
            let busy = loading.clone();
            crate::control::dynamic(
                move || busy(),
                move |is_loading| {
                    if is_loading {
                        row((crate::widgets::spinner(), text(crate::i18n::ui("loading"))))
                            .style(|s| s.gap(8.0))
                            .into_any()
                    } else {
                        let on_load = on_load.clone();
                        button(crate::i18n::ui("load_more"))
                            .on_click(move || on_load())
                            .into_any()
                    }
                },
            )
            .into_any()
        })
        .build()
    })
}

// --- MARK: Banner

pub use crate::widgets::ToastKind as BannerKind;

/// A message inside the page (unlike a toast, it stays): info, success, warning or error,
/// with an optional action and close button.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let dismiss = || {};
/// ui! {
///     banner(BannerKind::Warning, "Your trial ends in 3 days.", on_dismiss: dismiss)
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
/// # let dismiss = || {};
/// banner(BannerKind::Warning, "Your trial ends in 3 days.").on_dismiss(dismiss)
/// # }; }
/// ```
pub fn banner(kind: BannerKind, message: impl IntoText) -> BannerView {
    BannerView {
        mods: Default::default(),
        kind,
        message: message.into_text(),
        action: None,
        on_dismiss: None,
    }
}

/// A banner; see [`banner`].
pub struct BannerView {
    kind: BannerKind,
    message: crate::view::TextSource,
    action: Option<(String, Rc<dyn Fn()>)>,
    on_dismiss: Option<Rc<dyn Fn()>>,
    mods: crate::view::Mods,
}

impl BannerView {
    /// A button in the banner.
    pub fn action(mut self, label: impl Into<String>, f: impl FnMut() + 'static) -> Self {
        self.action = Some((label.into(), crate::util::shared0(f)));
        self
    }

    /// Shows a close button; `f` should hide the banner.
    pub fn on_dismiss(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_dismiss = Some(crate::util::shared0(f));
        self
    }
}

impl crate::view::Widget for BannerView {
    fn base_style(&self) -> Option<crate::view::BaseStyle> {
        let kind = self.kind;
        Some(Rc::new(move |s| {
            let a = banner_accent(kind);
            s.fill_width()
                .padding_xy(12.0, 8.0)
                .rounded_large()
                .background(a.with_alpha(0.12))
                .border(crate::theme::border_width(), a.with_alpha(0.45))
        }))
    }

    fn build_node(self) -> Element {
        let kind = self.kind;
        let content = row((
            container(crate::widgets::empty()).style(move |s| {
                s.size(4.0, 22.0)
                    .radius(2.0)
                    .background(banner_accent(kind))
            }),
            text(self.message).wrap().flex(1.0),
            self.action
                .map(|(label, f)| button(label).on_click(move || f())),
            self.on_dismiss.map(|f| {
                button(icon(Icon::Close))
                    .on_click(move || f())
                    .style(|s| {
                        s.padding(3.0)
                            .min_height(0.0)
                            .background(peniko::Color::TRANSPARENT)
                            .border_color(peniko::Color::TRANSPARENT)
                    })
                    .label(crate::i18n::ui("dismiss"))
                    .tooltip(crate::i18n::ui("dismiss"))
            }),
        ))
        .style(|s| s.gap(10.0).fill_width())
        .build();
        let role = if matches!(kind, BannerKind::Error | BannerKind::Warning) {
            Role::Alert
        } else {
            Role::Status
        };
        interact(
            content,
            role,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        )
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget BannerView);

/// The color of a banner of `kind` in the current theme.
fn banner_accent(kind: BannerKind) -> peniko::Color {
    let t = theme();
    match kind {
        BannerKind::Info => t.accent,
        BannerKind::Success => t.success,
        BannerKind::Warning => t.warning,
        BannerKind::Error => t.danger,
    }
}

// --- MARK: Accordion

/// Sections where at most one is open; `open` holds its index.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let open = signal(Some(0_usize));
/// # let shipping = || text("Shipping options");
/// # let payment = || text("Payment options");
/// ui! {
///     accordion(open)
///         .section("Shipping", shipping)
///         .section("Payment", payment)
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
/// # let open = signal(Some(0_usize));
/// # let shipping = || text("Shipping options");
/// # let payment = || text("Payment options");
/// accordion(open).section("Shipping", shipping).section("Payment", payment)
/// # }; }
/// ```
pub fn accordion(open: Signal<Option<usize>>) -> AccordionView {
    AccordionView {
        mods: Default::default(),
        open,
        sections: Vec::new(),
    }
}

/// An accordion; see [`accordion`].
pub struct AccordionView {
    open: Signal<Option<usize>>,
    sections: Vec<(String, Rc<dyn Fn() -> AnyView>)>,
    mods: crate::view::Mods,
}

impl AccordionView {
    /// Adds a section; `content` is built while it's open.
    pub fn section<V: View>(
        mut self,
        title: impl Into<String>,
        content: impl Fn() -> V + 'static,
    ) -> Self {
        self.sections
            .push((title.into(), Rc::new(move || content().into_any())));
        self
    }
}

impl crate::view::Widget for AccordionView {
    fn build_node(self) -> Element {
        let open = self.open;
        let mut parts: Vec<AnyView> = Vec::new();
        for (index, (title, content)) in self.sections.into_iter().enumerate() {
            let is_open = move || open.get() == Some(index);
            let header = row((
                crate::widgets::icon(move || {
                    if is_open() {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    }
                }),
                text(title).bold().flex(1.0),
            ))
            .style(|s| s.gap(8.0))
            .build();
            let widget = interact(
                header,
                Role::Button,
                InteractFlags {
                    focusable: true,
                    activate: true,
                    ..Default::default()
                },
                InteractState {
                    expanded: Some(false),
                    ..Default::default()
                },
                move |action| {
                    if let InteractAction::Activate(_) = action {
                        open.update(|o| *o = if *o == Some(index) { None } else { Some(index) });
                    }
                },
            );
            if index > 0 {
                parts.push(crate::widgets::divider().into_any());
            }
            parts.push(
                widget
                    .style(|s| {
                        let t = theme();
                        s.fill_width()
                            .padding_xy(8.0, 10.0)
                            .rounded()
                            .when_hovered(|s| s.background(t.control_hover))
                            .border(crate::theme::border_width(), peniko::Color::TRANSPARENT)
                            .when_focused(|s| s.border_color(t.focus))
                    })
                    .into_any(),
            );
            parts.push(
                crate::control::show(is_open, move || {
                    container(content()).style(|s| s.padding_each(4.0, 8.0, 12.0, 32.0))
                })
                .into_any(),
            );
        }
        column(parts).build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget AccordionView);

// --- MARK: Stepper

crate::view::element_view!(
    /// What [`stepper`] returns.
    StepperView
);

/// A step indicator: numbered circles with labels, done steps checked. Clicking a done
/// step goes back to it.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let step = signal(0_usize);
/// ui! {
///     stepper(step, ["Cart", "Address", "Payment", "Done"])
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
/// # let step = signal(0_usize);
/// stepper(step, ["Cart", "Address", "Payment", "Done"])
/// # }; }
/// ```
pub fn stepper(
    current: impl Into<deltaui_reactive::Binding<usize>> + 'static,
    steps: impl IntoIterator<Item = impl Into<String>> + 'static,
) -> StepperView {
    StepperView::new(move || {
        let current: deltaui_reactive::Binding<usize> = current.into();
        let steps: Vec<String> = steps.into_iter().map(Into::into).collect();
        let count = steps.len();
        let mut parts: Vec<AnyView> = Vec::new();
        for (index, label) in steps.into_iter().enumerate() {
            if index > 0 {
                parts.push(
                    container(crate::widgets::empty())
                        .style(move |s| {
                            let t = theme();
                            s.height(2.0).background(if current.get() >= index {
                                t.accent
                            } else {
                                t.border
                            })
                        })
                        .flex(1.0)
                        .into_any(),
                );
            }
            let marker = crate::control::dynamic(
                move || current.get().cmp(&index),
                move |state| {
                    let content: AnyView = match state {
                        std::cmp::Ordering::Greater => icon(Icon::Check).into_any(),
                        std::cmp::Ordering::Equal => {
                            text((index + 1).to_string()).bold().into_any()
                        }
                        std::cmp::Ordering::Less => text((index + 1).to_string()).into_any(),
                    };
                    // The colors are read in the style so they follow the theme.
                    crate::widgets::center(content)
                        .style(move |s| {
                            let t = theme();
                            let (background, color) = match state {
                                std::cmp::Ordering::Less => (t.control, t.text_muted),
                                _ => (t.accent, t.on_accent),
                            };
                            s.size(26.0, 26.0)
                                .radius(999.0)
                                .background(background)
                                .color(color)
                        })
                        .into_any()
                },
            );
            let step = row((
                marker,
                text(label)
                    .style(move |s| s.when(current.get() < index, |s| s.color(theme().text_muted))),
            ))
            .style(|s| s.gap(8.0))
            .build();
            let element = interact(
                step,
                Role::ListItem,
                InteractFlags {
                    activate: true,
                    ..Default::default()
                },
                InteractState::default(),
                move |action| {
                    if let InteractAction::Activate(_) = action
                        && index < current.get_untracked()
                    {
                        current.set(index);
                    }
                },
            );
            parts.push(element.into_any());
        }
        let _ = count;
        let list = row(parts).style(|s| s.gap(8.0).fill_width()).build();
        interact(
            list,
            Role::List,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        )
        .style(|s| s.fill_width())
        .build()
    })
}
