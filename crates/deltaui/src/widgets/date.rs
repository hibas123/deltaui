//! Dates and times: a calendar, a date picker field and a time input.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! let due = signal(None::<Date>);
//! let picker = date_picker(due).min(Date::today());
//!
//! let at = signal(Time::new(9, 30));
//! time_input(at)
//! # }; }
//! ```

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use accesskit::Role;
use deltaui_reactive::{Signal, StoredValue};
use taffy::NodeId;

use crate::date::{Date, Time};
use crate::theme::theme;
use crate::view::{Element, View, ViewExt};
use crate::widgets::overlay::{OverlaySpec, Side, layer_view};
use crate::widgets::{
    Icon, InteractAction, InteractFlags, InteractState, NavKey, button, column, icon, interact,
    row, text,
};

crate::view::element_view!(
    /// What [`time_input`] returns.
    TimeInputView
);

/// Hour and minute fields bound to `value`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let start = signal(Time::new(9, 0));
/// ui! {
///     time_input(start)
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
/// # let start = signal(Time::new(9, 0));
/// time_input(start)
/// # }; }
/// ```
pub fn time_input(value: impl Into<deltaui_reactive::Binding<Time>> + 'static) -> TimeInputView {
    TimeInputView::new(move || {
        let value: deltaui_reactive::Binding<Time> = value.into();
        let hour = Signal::new(value.get_untracked().hour as i64);
        let minute = Signal::new(value.get_untracked().minute as i64);
        // Two-way: the fields follow `value`, `value` follows the fields.
        deltaui_reactive::Effect::new(move || {
            let t = value.get();
            deltaui_reactive::untrack(|| {
                hour.set_if_changed(t.hour as i64);
                minute.set_if_changed(t.minute as i64);
            });
        });
        deltaui_reactive::Effect::new(move || {
            let t = Time::new(hour.get() as u8, minute.get() as u8);
            deltaui_reactive::untrack(|| value.set_if_changed(t));
        });
        row((
            spin_field(hour, 23),
            text(":").bold(),
            spin_field(minute, 59),
        ))
        .style(|s| s.gap(6.0))
        .build()
    })
}

/// A two-digit field for `0..=max` with a small step button at each outer edge; stepping
/// wraps around.
fn spin_field(value: Signal<i64>, max: i64) -> Element {
    let digits = Signal::new(format!("{:02}", value.get_untracked()));
    // The field follows `value` unless it already shows it (so typing "9" isn't rewritten).
    deltaui_reactive::Effect::new(move || {
        let v = value.get();
        deltaui_reactive::untrack(|| {
            if digits.with(|d| d.parse::<i64>().ok()) != Some(v) {
                digits.set(format!("{v:02}"));
            }
        });
    });
    deltaui_reactive::Effect::new(move || {
        let parsed = digits.with(|d| d.parse::<i64>().ok());
        if let Some(n) = parsed.filter(|n| (0..=max).contains(n)) {
            deltaui_reactive::untrack(|| value.set_if_changed(n));
        }
    });
    let step = move |by: i64| {
        value.set((value.get_untracked() + by).rem_euclid(max + 1));
        digits.set(format!("{:02}", value.get_untracked()));
    };
    let edge = move |glyph: Icon, by: i64, label: crate::i18n::Tr| {
        button(icon(glyph))
            .on_click(move || step(by))
            .style(|s| {
                s.padding(3.0)
                    .min_height(0.0)
                    .background(peniko::Color::TRANSPARENT)
                    .border_color(peniko::Color::TRANSPARENT)
                    .color(theme().text_muted)
                    .when_hovered(|s| s.background(theme().control_hover))
            })
            .tooltip(label)
    };
    crate::widgets::zstack((
        crate::widgets::text_input(digits)
            .kind(crate::InputKind::Number)
            .style(|s| s.fill_width().padding_each(6.0, 26.0, 6.0, 26.0)),
        crate::widgets::place(
            crate::layout::UnitPoint::LEFT,
            edge(Icon::ChevronDown, -1, crate::i18n::ui("decrease")),
        )
        .style(|s| s.padding_each(0.0, 0.0, 0.0, 3.0)),
        crate::widgets::place(
            crate::layout::UnitPoint::RIGHT,
            edge(Icon::ChevronUp, 1, crate::i18n::ui("increase")),
        )
        .style(|s| s.padding_each(0.0, 3.0, 0.0, 0.0)),
    ))
    .style(|s| s.width(96.0))
    .build()
}

// --- MARK: Calendar

/// A month calendar choosing a date for `value`. Arrow keys move by day and week, Page
/// Up/Down by month, Enter or Space chooses.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let day = signal(None::<Date>);
/// ui! {
///     calendar(day, min: Date::today())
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
/// # let day = signal(None::<Date>);
/// calendar(day).min(Date::today())
/// # }; }
/// ```
pub fn calendar(value: impl Into<deltaui_reactive::Binding<Option<Date>>>) -> CalendarView {
    let value: deltaui_reactive::Binding<Option<Date>> = value.into();
    CalendarView {
        mods: Default::default(),
        value,
        min: None,
        max: None,
        on_pick: None,
        autofocus: false,
    }
}

/// A calendar; see [`calendar`].
pub struct CalendarView {
    value: deltaui_reactive::Binding<Option<Date>>,
    min: Option<Date>,
    max: Option<Date>,
    on_pick: Option<Rc<dyn Fn(Date)>>,
    autofocus: bool,
    mods: crate::view::Mods,
}

impl CalendarView {
    /// Called when the user changes the value, with the picked day. The bound value is set first;
    /// changes made to it from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut(Option<crate::date::Date>) + 'static) -> Self {
        self.value = self.value.on_set(f);
        self
    }
}

impl CalendarView {
    /// The earliest date that can be chosen.
    pub fn min(mut self, date: Date) -> Self {
        self.min = Some(date);
        self
    }

    /// The latest date that can be chosen.
    pub fn max(mut self, date: Date) -> Self {
        self.max = Some(date);
        self
    }

    pub(crate) fn on_pick(mut self, f: impl Fn(Date) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }

    /// Focuses the selected day (or today) when shown.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }
}

impl crate::view::Widget for CalendarView {
    fn build_node(self) -> Element {
        let value = self.value;
        let (min, max) = (self.min, self.max);
        let allowed = move |d: Date| min.is_none_or(|m| d >= m) && max.is_none_or(|m| d <= m);
        let today = Date::today();
        let start = value.get_untracked().unwrap_or(today);
        // The month shown, and the day with keyboard focus.
        let shown = Signal::new((start.year, start.month));
        let cursor = StoredValue::new(start);
        // The month changed by keyboard: focus the cursor's day once it's built.
        let refocus = StoredValue::new(self.autofocus);
        let on_pick = self.on_pick;
        let cells: Rc<RefCell<HashMap<Date, NodeId>>> = Rc::default();
        let grid_cells = cells;
        // Days of a month, the months of a year, or the years of a decade: the title switches
        // to the wider view, a choice there back to the narrower one.
        let level = Signal::new(Level::Days);
        let range = Range { min, max };

        // The arrows page by the level's step; one that would only reach dates outside the
        // range is disabled.
        let step = move |back: bool| {
            let (y, m) = shown.get_untracked();
            let sign = if back { -1 } else { 1 };
            let (y, m) = match level.get_untracked() {
                Level::Days => {
                    let d = Date {
                        year: y,
                        month: m,
                        day: 1,
                    }
                    .add_months(sign);
                    (d.year, d.month)
                }
                Level::Months => (y + sign, m),
                Level::Years => (y + 10 * sign, m),
            };
            shown.set((y, m));
        };
        let can_step = move |back: bool| {
            let (y, m) = shown.get();
            match level.get() {
                Level::Days => {
                    let d = Date {
                        year: y,
                        month: m,
                        day: 1,
                    }
                    .add_months(if back { -1 } else { 1 });
                    range.month(d.year, d.month)
                }
                Level::Months => range.year(if back { y - 1 } else { y + 1 }),
                Level::Years => {
                    let decade = decade_of(y);
                    if back {
                        range.min.is_none_or(|m| m.year < decade)
                    } else {
                        range.max.is_none_or(|m| m.year >= decade + 10)
                    }
                }
            }
        };
        let arrow = move |back: bool| {
            let tip = move || match (level.get(), back) {
                (Level::Days, true) => crate::i18n::ui("previous_month"),
                (Level::Days, false) => crate::i18n::ui("next_month"),
                (Level::Months, true) => crate::i18n::ui("previous_year"),
                (Level::Months, false) => crate::i18n::ui("next_year"),
                (Level::Years, true) => crate::i18n::ui("previous_years"),
                (Level::Years, false) => crate::i18n::ui("next_years"),
            };
            button(icon(if back {
                Icon::ChevronLeft
            } else {
                Icon::ChevronRight
            }))
            .on_click(move || step(back))
            .disabled(move || !can_step(back))
            .style(|s| s.padding(4.0))
            .label(move || tip().get())
            .tooltip(move || tip().get())
        };
        let title = button(
            row((
                text(move || {
                    let (y, m) = shown.get();
                    match level.get() {
                        Level::Days => format!("{} {y}", crate::i18n::month_name(m)),
                        Level::Months => y.to_string(),
                        Level::Years => {
                            let d = decade_of(y);
                            format!("{d}–{}", d + 9)
                        }
                    }
                })
                .bold(),
                // A hint that the title opens the wider view.
                crate::control::show(
                    move || level.get() != Level::Years,
                    || icon(Icon::ChevronDown).style(|s| s.color(theme().text_muted)),
                ),
            ))
            .style(|s| s.gap(4.0)),
        )
        .on_click(move || {
            level.update(|l| {
                *l = match l {
                    Level::Days => Level::Months,
                    Level::Months | Level::Years => Level::Years,
                }
            })
        })
        .label(move || match level.get() {
            Level::Days => crate::i18n::ui("choose_month").get(),
            _ => crate::i18n::ui("choose_year").get(),
        })
        .style(move |s| {
            let s = s
                .padding_xy(8.0, 4.0)
                .background(peniko::Color::TRANSPARENT)
                .border_color(peniko::Color::TRANSPARENT);
            if level.get() == Level::Years {
                // The widest view: nothing more to switch to.
                s.when_hovered(|s| s.background(peniko::Color::TRANSPARENT))
            } else {
                s.when_hovered(|s| s.background(theme().control_hover))
            }
        });
        let header = row((
            arrow(true),
            crate::widgets::center(title).flex(1.0),
            arrow(false),
        ));
        // The weekday names belong to the days only.
        let weekdays = crate::control::show(
            move || level.get() == Level::Days,
            || {
                row((1..=7u8)
                    .map(|d| {
                        text(move || crate::i18n::weekday_short(d))
                            .font_xsmall()
                            .style(|s| s.width(35.0).color(theme().text_muted))
                            .into_any()
                    })
                    .collect::<Vec<_>>())
                .style(|s| s.gap(2.0))
            },
        );

        let grid = crate::control::dynamic(
            move || (level.get(), shown.get()),
            move |(lvl, (year, month))| match lvl {
                Level::Months => {
                    let chosen = value.get_untracked();
                    choice_grid(
                        (1..=12u8)
                            .map(|m| {
                                (
                                    crate::i18n::month_name(m),
                                    range.month(year, m),
                                    chosen.is_some_and(|d| (d.year, d.month) == (year, m)),
                                    false,
                                    Box::new(move || {
                                        shown.set((year, m));
                                        cursor.update_value(|c| {
                                            *c = range.clamp(Date {
                                                year,
                                                month: m,
                                                day: 1,
                                            })
                                        });
                                        refocus.update_value(|r| *r = true);
                                        level.set(Level::Days);
                                    }) as Box<dyn Fn()>,
                                )
                            })
                            .collect(),
                    )
                }
                Level::Years => {
                    let chosen = value.get_untracked();
                    let d = decade_of(year);
                    choice_grid(
                        (d - 1..=d + 10)
                            .map(|y| {
                                (
                                    y.to_string(),
                                    range.year(y),
                                    chosen.is_some_and(|c| c.year == y),
                                    y < d || y > d + 9,
                                    Box::new(move || {
                                        shown.update(|s| s.0 = y);
                                        level.set(Level::Months);
                                    }) as Box<dyn Fn()>,
                                )
                            })
                            .collect(),
                    )
                }
                Level::Days => {
                    grid_cells.borrow_mut().clear();
                    let first = Date {
                        year,
                        month,
                        day: 1,
                    };
                    let start = first.add_days(-(first.weekday() as i64));
                    let mut weeks = Vec::new();
                    for week in 0..6 {
                        let mut days = Vec::new();
                        for weekday in 0..7 {
                            let date = start.add_days(week * 7 + weekday);
                            days.push(day_cell(
                                date,
                                month,
                                today,
                                value,
                                allowed(date),
                                cursor,
                                refocus,
                                shown,
                                grid_cells.clone(),
                                on_pick.clone(),
                                allowed,
                            ));
                        }
                        weeks.push(row(days).style(|s| s.gap(2.0)).into_any());
                    }
                    if refocus.get_value() {
                        refocus.update_value(|r| *r = false);
                        if let Some(id) = grid_cells.borrow().get(&cursor.get_value()).copied() {
                            // The cells are in the tree once this build returned.
                            crate::widgets::menu::focus_when_mounted(id, 8);
                        }
                    }
                    column(weeks).style(|s| s.gap(2.0)).into_any()
                }
            },
        );
        let content = column((header, weekdays, grid))
            .style(|s| s.gap(6.0))
            .build();
        interact(
            content,
            Role::Grid,
            InteractFlags::default(),
            InteractState::default(),
            |_| {},
        )
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget CalendarView);

/// What the calendar shows.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Level {
    Days,
    Months,
    Years,
}

/// The first year of the decade `year` is in.
fn decade_of(year: i32) -> i32 {
    year - year.rem_euclid(10)
}

/// The dates that can be chosen.
#[derive(Clone, Copy)]
struct Range {
    min: Option<Date>,
    max: Option<Date>,
}

impl Range {
    /// Whether some day of the month can be chosen.
    fn month(self, year: i32, month: u8) -> bool {
        let first = Date {
            year,
            month,
            day: 1,
        };
        let last = first.add_months(1).add_days(-1);
        self.max.is_none_or(|m| first <= m) && self.min.is_none_or(|m| last >= m)
    }

    /// Whether some day of the year can be chosen.
    fn year(self, year: i32) -> bool {
        self.max.is_none_or(|m| m.year >= year) && self.min.is_none_or(|m| m.year <= year)
    }

    /// The closest date that can be chosen.
    fn clamp(self, date: Date) -> Date {
        match (self.min, self.max) {
            (Some(min), _) if date < min => min,
            (_, Some(max)) if date > max => max,
            _ => date,
        }
    }
}

/// A month or year to choose: its label, whether it can be chosen, whether it holds the value,
/// whether it is outside the page (the years around a decade), and what choosing it does.
type Choice = (String, bool, bool, bool, Box<dyn Fn()>);

/// Twelve months or years in three columns, as tall as a month of days.
fn choice_grid(choices: Vec<Choice>) -> crate::view::AnyView {
    let mut rows = Vec::new();
    let mut choices = choices.into_iter();
    for _ in 0..4 {
        let cells: Vec<crate::view::AnyView> = choices
            .by_ref()
            .take(3)
            .map(|(label, enabled, selected, outside, choose)| {
                button(text(label))
                    .on_click(choose)
                    .disabled(move || !enabled)
                    .flex(1.0)
                    .style(move |s| {
                        let t = theme();
                        let s = s
                            .height(44.0)
                            .min_width(0.0)
                            .padding_xy(4.0, 0.0)
                            .background(peniko::Color::TRANSPARENT)
                            .border_color(peniko::Color::TRANSPARENT);
                        // Out of range: dimmed text, no box.
                        let s = s.when_disabled(|s| {
                            s.background(peniko::Color::TRANSPARENT)
                                .border_color(peniko::Color::TRANSPARENT)
                                .color(t.text_disabled)
                        });
                        if selected {
                            s.background(t.accent).color(t.on_accent)
                        } else if outside {
                            s.color(t.text_muted)
                                .when_hovered(|s| s.background(t.control_hover))
                        } else {
                            s.when_hovered(|s| s.background(t.control_hover))
                        }
                    })
                    .into_any()
            })
            .collect();
        rows.push(row(cells).style(|s| s.gap(4.0).fill_width()).into_any());
    }
    // As wide as the seven day columns, so the popup keeps its size.
    column(rows)
        .style(|s| s.gap(6.0).width(7.0 * 35.0 + 6.0 * 2.0))
        .into_any()
}

#[allow(clippy::too_many_arguments)]
fn day_cell(
    date: Date,
    month: u8,
    today: Date,
    value: deltaui_reactive::Binding<Option<Date>>,
    enabled: bool,
    cursor: StoredValue<Date>,
    refocus: StoredValue<bool>,
    shown: Signal<(i32, u8)>,
    cells: Rc<RefCell<HashMap<Date, NodeId>>>,
    on_pick: Option<Rc<dyn Fn(Date)>>,
    allowed: impl Fn(Date) -> bool + 'static,
) -> crate::view::AnyView {
    let content = crate::widgets::center(text(date.day.to_string())).build();
    let label = crate::i18n::format_date(date, crate::i18n::DateStyle::Long);
    let focus_cells = cells.clone();
    let element = interact(
        content,
        Role::Cell,
        InteractFlags {
            focusable: true,
            activate: enabled,
            nav_keys: true,
            ..InteractFlags::default()
        },
        InteractState {
            label: Some(label),
            ..InteractState::default()
        },
        move |action| {
            let target = match action {
                InteractAction::Activate(_) => {
                    value.set(Some(date));
                    if let Some(f) = &on_pick {
                        f(date);
                    }
                    return;
                }
                InteractAction::Focus(true) => {
                    cursor.update_value(|c| *c = date);
                    return;
                }
                InteractAction::Nav(NavKey::Left) => date.add_days(-1),
                InteractAction::Nav(NavKey::Right) => date.add_days(1),
                InteractAction::Nav(NavKey::Up) => date.add_days(-7),
                InteractAction::Nav(NavKey::Down) => date.add_days(7),
                InteractAction::Nav(NavKey::PageUp) => date.add_months(-1),
                InteractAction::Nav(NavKey::PageDown) => date.add_months(1),
                InteractAction::Nav(NavKey::Home) => date.add_days(-(date.weekday() as i64)),
                InteractAction::Nav(NavKey::End) => date.add_days(6 - date.weekday() as i64),
                _ => return,
            };
            if !allowed(target) {
                return;
            }
            cursor.update_value(|c| *c = target);
            if (target.year, target.month) != (date.year, month) {
                refocus.update_value(|r| *r = true);
                shown.set((target.year, target.month));
            } else if let Some(id) = focus_cells.borrow().get(&target).copied() {
                crate::input::focus(id);
            }
        },
    );
    cells.borrow_mut().insert(date, element.id);
    if !enabled {
        // Outside min/max: shown, but not to be chosen (screen readers say so too).
        crate::tree::with_tree(|t| t.set_disabled(element.id, true));
    }
    let outside = date.month != month;
    element
        .style(move |s| {
            let t = theme();
            let selected = value.get() == Some(date);
            let s = s.size(35.0, 32.0).rounded().padding_xy(0.0, 6.0);
            let s = if selected {
                s.background(t.accent).color(t.on_accent)
            } else if !enabled {
                s.color(t.text_disabled)
            } else if outside {
                s.color(t.text_muted)
                    .when_hovered(|s| s.background(t.control_hover))
            } else {
                s.when_hovered(|s| s.background(t.control_hover))
            };
            let s = if date == today && !selected {
                s.border(crate::theme::border_width(), t.accent)
            } else {
                s
            };
            s.border(2.0, peniko::Color::TRANSPARENT)
                .when_focused(|s| s.border_color(t.focus))
        })
        .into_any()
}

// --- MARK: Date picker

/// A field showing `value` that opens a [`calendar`] below it.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let due = signal(None::<Date>);
/// ui! {
///     date_picker(due, placeholder: "Due date")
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
/// # let due = signal(None::<Date>);
/// date_picker(due).placeholder("Due date")
/// # }; }
/// ```
pub fn date_picker(value: impl Into<deltaui_reactive::Binding<Option<Date>>>) -> DatePickerView {
    let value: deltaui_reactive::Binding<Option<Date>> = value.into();
    DatePickerView {
        mods: Default::default(),
        value,
        min: None,
        max: None,
        placeholder: crate::view::IntoText::into_text(crate::i18n::ui("pick_date")),
    }
}

/// A date picker; see [`date_picker`].
pub struct DatePickerView {
    value: deltaui_reactive::Binding<Option<Date>>,
    min: Option<Date>,
    max: Option<Date>,
    placeholder: crate::view::TextSource,
    mods: crate::view::Mods,
}

impl DatePickerView {
    /// Called when the user changes the value, with the picked day. The bound value is set first;
    /// changes made to it from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut(Option<crate::date::Date>) + 'static) -> Self {
        self.value = self.value.on_set(f);
        self
    }
}

impl DatePickerView {
    /// The earliest date that can be chosen.
    pub fn min(mut self, date: Date) -> Self {
        self.min = Some(date);
        self
    }

    /// The latest date that can be chosen.
    pub fn max(mut self, date: Date) -> Self {
        self.max = Some(date);
        self
    }

    /// Shown while no date is chosen.
    pub fn placeholder(mut self, text: impl crate::view::IntoText) -> Self {
        self.placeholder = text.into_text();
        self
    }
}

impl crate::view::Widget for DatePickerView {
    fn build_node(self) -> Element {
        let value = self.value;
        let open = Signal::new(false);
        let placeholder = self.placeholder;
        let content = row((
            text(move || match value.get() {
                Some(d) => crate::i18n::format_date(d, crate::i18n::DateStyle::Long),
                None => placeholder.get(),
            })
            .flex(1.0),
            icon(Icon::ChevronDown).style(|s| s.color(theme().text_muted)),
        ))
        .style(|s| s.gap(8.0))
        .build();
        let widget = interact(
            content,
            Role::ComboBox,
            InteractFlags {
                focusable: true,
                activate: true,
                ..InteractFlags::default()
            },
            InteractState {
                has_popup: true,
                ..InteractState::default()
            },
            move |action| {
                if let InteractAction::Activate(_) = action {
                    open.update(|o| *o = !*o);
                }
            },
        );
        let field_id = widget.id;
        let (min, max) = (self.min, self.max);
        let _ = layer_view(
            open,
            move || OverlaySpec {
                anchor: Some(field_id),
                placement: Some((Side::Below, 4.0, false)),
                dismiss_outside: true,
                escape: true,
                keep: vec![field_id],
                ..Default::default()
            },
            Rc::new(move || {
                let mut cal = calendar(value)
                    .autofocus()
                    .on_pick(move |_| open.set(false));
                if let Some(min) = min {
                    cal = cal.min(min);
                }
                if let Some(max) = max {
                    cal = cal.max(max);
                }
                cal.style(|s| {
                    let t = theme();
                    let s = s
                        .padding(10.0)
                        .rounded_large()
                        .background(t.surface)
                        .border(crate::theme::border_width(), t.border)
                        .shadow_of(crate::theme::shadow_medium())
                        .color(t.text);
                    crate::theme::popup_style(s)
                })
                .build()
            }),
        );
        widget.style(crate::widgets::menu::button_style).build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget DatePickerView);
