//! Dates and times: a calendar, a date picker field and a time input.
//!
//! ```ignore
//! let due = signal(None::<Date>);
//! date_picker(due).min(Date::today())
//!
//! let at = signal(Time::new(9, 30));
//! time_input(at)
//! ```

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use deltaui_reactive::{Signal, StoredValue};
use masonry::accesskit::Role;
use masonry::core::{NewWidget, WidgetId};

use crate::bridge::{self, LazyId, bind_widget};
use crate::theme::theme;
use crate::view::{Element, View, ViewExt};
use crate::widgets::overlay::{FloatingLayer, LayerRoot, Placement, Side, layer_view, window_rect};
use crate::widgets::{
    Icon, InteractAction, InteractFlags, InteractState, InteractWidget, NavKey, button, column,
    icon, row, text,
};

// --- MARK: Date

/// A calendar date (proleptic Gregorian).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    /// The year, e.g. 2026.
    pub year: i32,
    /// 1–12.
    pub month: u8,
    /// 1–31.
    pub day: u8,
}

impl Date {
    /// A date; `None` if it doesn't exist (e.g. February 30).
    pub fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        ((1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month))
            .then_some(Self { year, month, day })
    }

    /// Today in the local time zone.
    pub fn today() -> Self {
        use chrono::Datelike;
        let now = chrono::Local::now().date_naive();
        Self {
            year: now.year(),
            month: now.month() as u8,
            day: now.day() as u8,
        }
    }

    /// Days since 1970-01-01 (negative before).
    pub fn days_since_epoch(self) -> i64 {
        // Howard Hinnant's days_from_civil.
        let (y, m, d) = (self.year as i64, self.month as i64, self.day as i64);
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// The date `days` after 1970-01-01.
    pub fn from_days_since_epoch(days: i64) -> Self {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
        let year = (yoe + era * 400 + if month <= 2 { 1 } else { 0 }) as i32;
        Self { year, month, day }
    }

    /// `days` later (or earlier, if negative).
    pub fn add_days(self, days: i64) -> Self {
        Self::from_days_since_epoch(self.days_since_epoch() + days)
    }

    /// `months` later (or earlier); the day is clamped to the month's length.
    pub fn add_months(self, months: i32) -> Self {
        let index = self.year * 12 + self.month as i32 - 1 + months;
        let (year, month) = (index.div_euclid(12), (index.rem_euclid(12) + 1) as u8);
        Self {
            year,
            month,
            day: self.day.min(days_in_month(year, month)),
        }
    }

    /// Monday = 0 … Sunday = 6.
    pub fn weekday(self) -> u8 {
        // 1970-01-01 was a Thursday (3).
        ((self.days_since_epoch() + 3).rem_euclid(7)) as u8
    }

    /// The month's name in the current language (see [`crate::i18n`]).
    pub fn month_name(self) -> String {
        crate::i18n::month_name(self.month)
    }
}

/// ISO format: `2026-10-15`.
impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Parses `2026-10-15`.
impl std::str::FromStr for Date {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let mut parts = s.trim().splitn(3, '-');
        let mut next = || parts.next().and_then(|p| p.parse::<i64>().ok());
        match (next(), next(), next()) {
            (Some(y), Some(m), Some(d)) => {
                Date::new(y as i32, m as u8, d as u8).ok_or_else(|| format!("no such date: {s}"))
            }
            _ => Err(format!("not a date (YYYY-MM-DD): {s}")),
        }
    }
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

// --- MARK: Time

/// A time of day (hours and minutes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time {
    /// 0–23.
    pub hour: u8,
    /// 0–59.
    pub minute: u8,
}

impl Time {
    /// A time; values are clamped to their ranges.
    pub fn new(hour: u8, minute: u8) -> Self {
        Self {
            hour: hour.min(23),
            minute: minute.min(59),
        }
    }
}

/// `09:30`.
impl std::fmt::Display for Time {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

/// Hour and minute fields bound to `value`.
///
/// ```ignore
/// ui! {
///     time_input(start)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// time_input(start)
/// ```
pub fn time_input(value: Signal<Time>) -> Element {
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
                    .background(masonry::peniko::Color::TRANSPARENT)
                    .border_color(masonry::peniko::Color::TRANSPARENT)
                    .color(theme().text_muted)
                    .hovered(|s| s.background(theme().control_hover))
            })
            .tooltip(label)
    };
    crate::widgets::zstack((
        crate::widgets::text_input(digits)
            .style(|s| s.fill_width().padding_each(6.0, 26.0, 6.0, 26.0)),
        crate::widgets::place(
            masonry::layout::UnitPoint::LEFT,
            edge(Icon::ChevronDown, -1, crate::i18n::ui("decrease")),
        )
        .style(|s| s.padding_each(0.0, 0.0, 0.0, 3.0)),
        crate::widgets::place(
            masonry::layout::UnitPoint::RIGHT,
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
/// ```ignore
/// ui! {
///     calendar(day, min: Date::today())
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// calendar(day).min(Date::today())
/// ```
pub fn calendar(value: Signal<Option<Date>>) -> CalendarView {
    CalendarView {
        value,
        min: None,
        max: None,
        on_pick: None,
        autofocus: false,
    }
}

/// A calendar; see [`calendar`].
pub struct CalendarView {
    value: Signal<Option<Date>>,
    min: Option<Date>,
    max: Option<Date>,
    on_pick: Option<Rc<dyn Fn(Date)>>,
    autofocus: bool,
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

impl View for CalendarView {
    fn build(self) -> Element {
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
        let cells: Rc<RefCell<HashMap<Date, WidgetId>>> = Rc::default();
        let grid_cells = cells;

        let header = row((
            button(icon(Icon::ChevronLeft))
                .on_click(move || {
                    let (y, m) = shown.get_untracked();
                    let previous = Date {
                        year: y,
                        month: m,
                        day: 1,
                    }
                    .add_months(-1);
                    shown.set((previous.year, previous.month));
                })
                .style(|s| s.padding(4.0))
                .label(crate::i18n::ui("previous_month"))
                .tooltip(crate::i18n::ui("previous_month")),
            text(move || {
                let (y, m) = shown.get();
                format!("{} {y}", crate::i18n::month_name(m))
            })
            .bold()
            .flex(1.0)
            .style(|s| s.padding_xy(8.0, 0.0)),
            button(icon(Icon::ChevronRight))
                .on_click(move || {
                    let (y, m) = shown.get_untracked();
                    let next = Date {
                        year: y,
                        month: m,
                        day: 1,
                    }
                    .add_months(1);
                    shown.set((next.year, next.month));
                })
                .style(|s| s.padding(4.0))
                .label(crate::i18n::ui("next_month"))
                .tooltip(crate::i18n::ui("next_month")),
        ))
        .style(|s| s.fill_width());
        let weekdays = row((1..=7u8)
            .map(|d| {
                text(move || crate::i18n::weekday_short(d))
                    .font_xsmall()
                    .style(|s| s.width(35.0).color(theme().text_muted))
                    .into_any()
            })
            .collect::<Vec<_>>())
        .style(|s| s.gap(2.0));

        let grid = crate::control::dynamic(
            move || shown.get(),
            move |(year, month)| {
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
                    if let Some(id) = grid_cells.borrow().get(&cursor.get_value()) {
                        bridge::queue_focus(*id);
                    }
                }
                column(weeks).style(|s| s.gap(2.0)).into_any()
            },
        );
        let content = column((header, weekdays, grid))
            .style(|s| s.gap(6.0))
            .build();
        Element::new(NewWidget::new(InteractWidget::new(
            content.widget,
            Role::Grid,
            InteractFlags::default(),
            InteractState::default(),
        )))
    }
}

#[allow(clippy::too_many_arguments)]
fn day_cell(
    date: Date,
    month: u8,
    today: Date,
    value: Signal<Option<Date>>,
    enabled: bool,
    cursor: StoredValue<Date>,
    refocus: StoredValue<bool>,
    shown: Signal<(i32, u8)>,
    cells: Rc<RefCell<HashMap<Date, WidgetId>>>,
    on_pick: Option<Rc<dyn Fn(Date)>>,
    allowed: impl Fn(Date) -> bool + 'static,
) -> crate::view::AnyView {
    let content = crate::widgets::center(text(date.day.to_string())).build();
    let id = LazyId::new();
    let initial = bind_widget::<InteractWidget, _>(
        &id,
        move || InteractState {
            selected: Some(value.get() == Some(date)),
            label: Some(crate::i18n::format_date(date, crate::i18n::DateStyle::Long)),
            ..InteractState::default()
        },
        InteractWidget::set_state,
    );
    let widget = NewWidget::new(InteractWidget::new(
        content.widget,
        Role::Cell,
        InteractFlags {
            focusable: true,
            activate: enabled,
            nav_keys: true,
            ..InteractFlags::default()
        },
        initial,
    ));
    let cell_id = widget.id();
    id.set(cell_id);
    cells.borrow_mut().insert(date, cell_id);
    let focus_cells = cells.clone();
    bridge::on_typed_action::<InteractAction>(cell_id, move |action| {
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
        } else if let Some(id) = focus_cells.borrow().get(&target) {
            bridge::queue_focus(*id);
        }
    });
    let outside = date.month != month;
    Element::new(widget)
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
                    .hovered(|s| s.background(t.control_hover))
            } else {
                s.hovered(|s| s.background(t.control_hover))
            };
            let s = if date == today && !selected {
                s.border(crate::theme::border_width(), t.accent)
            } else {
                s
            };
            s.border(2.0, masonry::peniko::Color::TRANSPARENT)
                .focused(|s| s.border_color(t.focus))
        })
        .into_any()
}

// --- MARK: Date picker

/// A field showing `value` that opens a [`calendar`] below it.
///
/// ```ignore
/// ui! {
///     date_picker(due, placeholder: "Due date")
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// date_picker(due).placeholder("Due date")
/// ```
pub fn date_picker(value: Signal<Option<Date>>) -> DatePickerView {
    DatePickerView {
        value,
        min: None,
        max: None,
        placeholder: crate::view::IntoText::into_text(crate::i18n::ui("pick_date")),
    }
}

/// A date picker; see [`date_picker`].
pub struct DatePickerView {
    value: Signal<Option<Date>>,
    min: Option<Date>,
    max: Option<Date>,
    placeholder: crate::view::TextSource,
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

impl View for DatePickerView {
    fn build(self) -> Element {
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
        let widget = NewWidget::new(InteractWidget::new(
            content.widget,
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
        ));
        let field_id = widget.id();
        bridge::on_typed_action::<InteractAction>(field_id, move |action| {
            if let InteractAction::Activate(_) = action {
                open.update(|o| *o = !*o);
            }
        });
        let (min, max) = (self.min, self.max);
        let _ = layer_view(
            open,
            move |element, tree| {
                let anchor = window_rect(tree, field_id)?;
                let layer = FloatingLayer::new(element.widget, Placement::new(anchor, Side::Below));
                Some(LayerRoot::new(layer.into_root()))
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
        Element::new(widget)
            .style(crate::widgets::menu::button_style)
            .build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_arithmetic() {
        let d = Date::new(2024, 2, 28).unwrap();
        assert_eq!(d.add_days(1), Date::new(2024, 2, 29).unwrap(), "leap year");
        assert_eq!(d.add_days(2), Date::new(2024, 3, 1).unwrap());
        assert_eq!(Date::new(2023, 2, 29), None);
        assert_eq!(
            Date::new(2026, 1, 31).unwrap().add_months(1),
            Date::new(2026, 2, 28).unwrap()
        );
        assert_eq!(
            Date::new(2026, 1, 15).unwrap().add_months(-1),
            Date::new(2025, 12, 15).unwrap()
        );
        assert_eq!(Date::new(1970, 1, 1).unwrap().days_since_epoch(), 0);
        assert_eq!(Date::new(2026, 10, 15).unwrap().weekday(), 3, "a Thursday");
        assert_eq!(
            Date::from_days_since_epoch(-1),
            Date::new(1969, 12, 31).unwrap()
        );
        assert_eq!(
            "2026-10-15".parse::<Date>(),
            Ok(Date::new(2026, 10, 15).unwrap())
        );
        assert!("2026-02-30".parse::<Date>().is_err());
        assert_eq!(Date::new(2026, 3, 7).unwrap().to_string(), "2026-03-07");
    }
}
