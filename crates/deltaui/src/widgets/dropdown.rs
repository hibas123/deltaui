//! Dropdowns (choose one of several values) and comboboxes (a text field with suggestions).
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # const FLAG_GB: &str = "<svg/>";
//! # const FLAG_DE: &str = "<svg/>";
//! # #[derive(Clone, PartialEq)] enum Sort { Name, Size, Date }
//! # #[derive(Clone, PartialEq)] enum Lang { En, De, Fr }
//! # fn cities_starting_with(s: &str) -> Vec<String> { vec![] }
//! # fn main() { let _ = {
//! # let (sort, language, city) = (signal(Sort::Name), signal(Lang::En), signal(String::new()));
//! let by = dropdown(sort, [(Sort::Name, "Name"), (Sort::Size, "Size"), (Sort::Date, "Date")]);
//!
//! let lang = dropdown(language, [
//!     DropdownOption::new(Lang::En, "English").icon(Icon::svg(FLAG_GB)),
//!     DropdownOption::new(Lang::De, "Deutsch").icon(Icon::svg(FLAG_DE)),
//!     DropdownOption::new(Lang::Fr, "Français").disabled(),
//! ]);
//!
//! combobox(city, move |typed| cities_starting_with(typed))
//! # }; }
//! ```

use std::rc::Rc;
use std::time::Duration;

use accesskit::Role;
use deltaui_reactive::{Memo, Signal, StoredValue, timeout, untrack};
use taffy::NodeId;
use ui_events::keyboard::NamedKey;

use crate::theme::theme;
use crate::view::{Element, View};
use crate::widgets::overlay::{OverlaySpec, Side, layer_view};
use crate::widgets::rows::{RowNav, nav_target};
use crate::widgets::{
    Icon, InteractAction, InteractFlags, InteractState, NavKey, column, icon, interact, row, text,
    virtual_list_ctl,
};

/// Height of a row in the lists.
const ROW: f64 = 32.0;
/// At most this many rows are visible; longer lists scroll.
const VISIBLE_ROWS: usize = 8;
/// Typed letters within this time form one search ("ger" → "Germany").
const TYPE_AHEAD: Duration = Duration::from_millis(800);

// --- MARK: Options

/// An option of a [`dropdown`].
#[derive(Clone)]
pub struct DropdownOption<T> {
    pub(crate) value: T,
    pub(crate) label: String,
    pub(crate) icon: Option<Icon>,
    pub(crate) disabled: bool,
}

impl<T> DropdownOption<T> {
    /// An option showing `label`.
    pub fn new(value: T, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
            icon: None,
            disabled: false,
        }
    }

    /// An icon before the label.
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Shown, but can't be chosen.
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }
}

impl DropdownOption<usize> {
    /// Options whose values are their positions: `dropdown(choice, DropdownOption::indexed(
    /// ["Red", "Green", "Blue"]))` with a `Signal<usize>`.
    pub fn indexed(labels: impl IntoIterator<Item = impl Into<String>>) -> Vec<Self> {
        labels
            .into_iter()
            .enumerate()
            .map(|(i, label)| Self::new(i, label))
            .collect()
    }
}

impl<T, L: Into<String>> From<(T, L)> for DropdownOption<T> {
    fn from((value, label): (T, L)) -> Self {
        Self::new(value, label)
    }
}

/// The next enabled index from `from` in `direction` (wrapping), for keys on a closed
/// dropdown and in lists.
fn step<T>(options: &[DropdownOption<T>], from: Option<usize>, forward: bool) -> Option<usize> {
    let n = options.len();
    (1..=n)
        .map(|i| match from {
            Some(f) if forward => (f + i) % n,
            Some(f) => (f + n - i % n) % n,
            None if forward => i - 1,
            None => n - i,
        })
        .find(|&i| !options[i].disabled)
}

/// Type-ahead: the first enabled option whose label starts with `typed` (case-insensitive),
/// searching after `current` when the same letter is repeated.
fn find_typed<T>(
    options: &[DropdownOption<T>],
    typed: &str,
    current: Option<usize>,
) -> Option<usize> {
    let typed = typed.to_lowercase();
    let repeated = typed.chars().count() > 1 && typed.chars().all(|c| typed.starts_with(c));
    let needle: String = if repeated {
        typed.chars().take(1).collect()
    } else {
        typed
    };
    let n = options.len();
    let start = if repeated {
        current.map_or(0, |c| c + 1)
    } else {
        0
    };
    (0..n)
        .map(|i| (start + i) % n)
        .find(|&i| !options[i].disabled && options[i].label.to_lowercase().starts_with(&needle))
}

/// Collects typed characters into one search for a moment.
#[derive(Clone, Copy)]
struct TypeAhead {
    buffer: StoredValue<String>,
    generation: StoredValue<u64>,
}

impl TypeAhead {
    fn new() -> Self {
        Self {
            buffer: StoredValue::new(String::new()),
            generation: StoredValue::new(0),
        }
    }

    /// Adds `typed` and returns the search so far.
    fn push(self, typed: &str) -> String {
        self.buffer.update_value(|b| b.push_str(typed));
        let generation = self.generation.update_value(|g| {
            *g += 1;
            *g
        });
        let this = self;
        timeout(TYPE_AHEAD, move || {
            if this.generation.try_with_value(|g| *g) == Some(generation) {
                this.buffer.update_value(String::clear);
            }
        });
        self.buffer.get_value()
    }
}

fn list_style(s: crate::Style) -> crate::Style {
    let t = theme();
    let s = s
        .fill_width()
        .padding(4.0)
        .background(t.surface)
        .border(crate::theme::border_width(), t.border)
        .rounded_large()
        .shadow_of(crate::theme::shadow_medium())
        .color(t.text);
    crate::theme::popup_style(s)
}

fn row_style(highlighted: bool) -> impl Fn(crate::Style) -> crate::Style {
    move |s| {
        let t = theme();
        let s = s
            .fill_width()
            .height(ROW)
            .padding_xy(10.0, 0.0)
            .rounded_small()
            .when(highlighted, |s| s.background(t.accent.with_alpha(0.28)))
            .when_disabled(|s| s.color(t.text_disabled));
        crate::theme::popup_item_style(s, highlighted)
    }
}

// --- MARK: Dropdown

/// A dropdown choosing one of `options` for `value`. Options are `(value, label)` pairs or
/// [`DropdownOption`]s (with icons, disabled). Arrow keys change the value while closed;
/// typing jumps to a matching option.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let size = signal("m");
/// ui! {
///     dropdown(size, [("s", "Small"), ("m", "Medium"), ("l", "Large")], placeholder: "Size")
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
/// # let size = signal("m");
/// dropdown(size, [("s", "Small"), ("m", "Medium"), ("l", "Large")]).placeholder("Size")
/// # }; }
/// ```
pub fn dropdown<T: Clone + PartialEq + 'static>(
    value: impl Into<deltaui_reactive::Binding<T>>,
    options: impl IntoOptions<T>,
) -> DropdownView<T> {
    DropdownView {
        mods: Default::default(),
        value: value.into(),
        options: options.into_options(),
        placeholder: None,
    }
}

/// The options of a [`dropdown`]: an array or a `Vec` of options (or `(value, label)` pairs),
/// or a closure returning a `Vec<DropdownOption<T>>`, which is run again whenever the signals
/// it reads change (a list loaded from a server, options depending on another field). The
/// shown label follows; a value without a matching option shows the placeholder.
pub trait IntoOptions<T> {
    #[doc(hidden)]
    fn into_options(self) -> Rc<dyn Fn() -> Vec<DropdownOption<T>>>;
}

impl<T: Clone + 'static, O: Into<DropdownOption<T>>> IntoOptions<T> for Vec<O> {
    fn into_options(self) -> Rc<dyn Fn() -> Vec<DropdownOption<T>>> {
        let options: Vec<DropdownOption<T>> = self.into_iter().map(Into::into).collect();
        Rc::new(move || options.clone())
    }
}

impl<T: Clone + 'static, O: Into<DropdownOption<T>>, const N: usize> IntoOptions<T> for [O; N] {
    fn into_options(self) -> Rc<dyn Fn() -> Vec<DropdownOption<T>>> {
        Vec::from(self).into_options()
    }
}

impl<T, F: Fn() -> Vec<DropdownOption<T>> + 'static> IntoOptions<T> for F {
    fn into_options(self) -> Rc<dyn Fn() -> Vec<DropdownOption<T>>> {
        Rc::new(self)
    }
}

/// A dropdown whose options come from a function that is run again whenever the signals it
/// reads change (e.g. a list loaded from a server, or options depending on another field).
/// The shown label follows; a value without a matching option shows the placeholder.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Clone)] struct City { id: u32, name: String }
/// # fn main() { let _ = {
/// # let city = signal(0_u32);
/// # let cities = signal(Vec::<City>::new());
/// ui! {
///     dropdown_dynamic(city, move || {
///         cities.get().into_iter().map(|c| DropdownOption::new(c.id, c.name)).collect()
///     })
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
/// # #[derive(Clone)] struct City { id: u32, name: String }
/// # fn main() { let _ = {
/// # let city = signal(0_u32);
/// # let cities = signal(Vec::<City>::new());
/// dropdown_dynamic(city, move || {
///     cities.get().into_iter().map(|c| DropdownOption::new(c.id, c.name)).collect()
/// })
/// # }; }
/// ```
#[deprecated(
    since = "0.1.0",
    note = "use `dropdown(value, f)`: it takes a closure too"
)]
pub fn dropdown_dynamic<T: Clone + PartialEq + 'static>(
    value: impl Into<deltaui_reactive::Binding<T>>,
    options: impl Fn() -> Vec<DropdownOption<T>> + 'static,
) -> DropdownView<T> {
    dropdown(value, options)
}

/// A dropdown; see [`dropdown`].
pub struct DropdownView<T> {
    value: deltaui_reactive::Binding<T>,
    options: Rc<dyn Fn() -> Vec<DropdownOption<T>>>,
    placeholder: Option<crate::view::TextSource>,
    mods: crate::view::Mods,
}

impl<T: Clone + PartialEq + 'static> DropdownView<T> {
    /// Called when the user changes the value, with the chosen option. The bound value is set first;
    /// changes made to it from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut(T) + 'static) -> Self {
        self.value = self.value.on_set(f);
        self
    }
}

impl<T> DropdownView<T> {
    /// Shown when the value matches no option.
    pub fn placeholder(mut self, text: impl crate::view::IntoText) -> Self {
        self.placeholder = Some(text.into_text());
        self
    }
}

impl<T: Clone + PartialEq + 'static> crate::view::Widget for DropdownView<T> {
    fn base_style(&self) -> Option<crate::view::BaseStyle> {
        Some(Rc::new(|s| {
            crate::widgets::menu::button_style(s).merged(&theme().components.dropdown)
        }))
    }

    fn build_node(self) -> Element {
        let value = self.value;
        let placeholder = self.placeholder;
        // The options as last computed; `version` changes with them (the open list follows).
        let source = self.options;
        let options = Signal::new(Rc::new(untrack(|| source())));
        let version = Signal::new(0u64);
        deltaui_reactive::Effect::new(move || {
            let fresh = Rc::new(source());
            untrack(|| {
                options.set(fresh);
                version.update(|v| *v += 1);
            });
        });
        let current = move || {
            let options = options.get();
            value.with(|v| options.iter().position(|o| &o.value == v))
        };
        let has_icons = move || options.with(|o| o.iter().any(|o| o.icon.is_some()));
        let open = Signal::new(false);
        let type_ahead = TypeAhead::new();

        let label = {
            move || match current() {
                Some(i) => options.with(|o| o[i].label.clone()),
                None => placeholder.as_ref().map(|p| p.get()).unwrap_or_default(),
            }
        };
        let current_icon = {
            move || {
                current()
                    .and_then(|i| options.with(|o| o[i].icon.clone()))
                    .unwrap_or(Icon::None)
            }
        };
        let content = row((
            crate::control::show(has_icons, move || icon(current_icon)),
            text(label).flex(1.0),
            icon(Icon::ChevronDown).style(|s| s.color(theme().text_muted)),
        ))
        .style(|s| s.gap(8.0))
        .build();
        let choose = move |index: usize| {
            if let Some(v) = options.with_untracked(|o| o.get(index).map(|o| o.value.clone())) {
                value.set(v);
            }
        };
        let element = interact(
            content,
            Role::ComboBox,
            InteractFlags {
                focusable: true,
                activate: true,
                nav_keys: true,
                type_ahead: true,
                ..Default::default()
            },
            InteractState {
                expanded: Some(false),
                has_popup: true,
                ..Default::default()
            },
            move |action| {
                let snapshot = options.get_untracked();
                let current = untrack(current);
                match action {
                    InteractAction::Activate(_) => open.update(|o| *o = !*o),
                    InteractAction::Nav(NavKey::Down) => {
                        if let Some(i) = step(&snapshot, current, true) {
                            choose(i);
                        }
                    }
                    InteractAction::Nav(NavKey::Up) => {
                        if let Some(i) = step(&snapshot, current, false) {
                            choose(i);
                        }
                    }
                    InteractAction::Typed(typed) => {
                        let search = type_ahead.push(typed);
                        if let Some(i) = find_typed(&snapshot, &search, current) {
                            choose(i);
                        }
                    }
                    _ => {}
                }
            },
        );
        let button_id = element.id;

        let list_current = current;
        let _ = layer_view(
            open,
            move || OverlaySpec {
                anchor: Some(button_id),
                placement: Some((Side::Below, 4.0, false)),
                match_anchor_width: true,
                dismiss_outside: true,
                escape: true,
                keep: vec![button_id],
                ..Default::default()
            },
            Rc::new(move || {
                // Rebuilt when the options change while the list is open.
                let list_current = list_current;
                crate::control::dynamic(
                    move || version.get(),
                    move |_| {
                        let snapshot = options.get_untracked();
                        let has_icons = snapshot.iter().any(|o| o.icon.is_some());
                        option_list(
                            snapshot,
                            untrack(list_current),
                            has_icons,
                            choose,
                            open,
                            type_ahead,
                        )
                    },
                )
                .build()
            }),
        );
        element
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[T: Clone + PartialEq + 'static] DropdownView<T>);

/// The open list of a dropdown; focus starts on the current option.
fn option_list<T: Clone + PartialEq + 'static>(
    options: Rc<Vec<DropdownOption<T>>>,
    current: Option<usize>,
    has_icons: bool,
    choose: impl Fn(usize) + Clone + 'static,
    open: Signal<bool>,
    type_ahead: TypeAhead,
) -> Element {
    let nav = Rc::new(RowNav::default());
    let count = options.len();
    let nav_rows = nav.clone();
    let (list, list_ctl) = virtual_list_ctl(
        move || count,
        move |index| {
            let option = &options[index];
            let content = row((
                has_icons.then(|| icon(option.icon.clone().unwrap_or(Icon::None))),
                text(option.label.clone()).flex(1.0),
                (Some(index) == current).then(|| icon(Icon::Check)),
            ))
            .style(|s| s.gap(8.0))
            .build();
            let disabled = option.disabled;
            let (nav, options, choose) = (nav_rows.clone(), options.clone(), choose.clone());
            let focused = Signal::new(false);
            let element = interact(
                content,
                Role::ListBoxOption,
                InteractFlags {
                    focusable: true,
                    activate: true,
                    nav_keys: true,
                    focus_on_hover: true,
                    type_ahead: true,
                    ..Default::default()
                },
                InteractState {
                    selected: Some(Some(index) == current),
                    ..Default::default()
                },
                move |action| match action {
                    InteractAction::Focus(f) => focused.set(*f),
                    InteractAction::Activate(_) if !options[index].disabled => {
                        choose(index);
                        open.set(false);
                    }
                    InteractAction::Nav(key @ (NavKey::Up | NavKey::Down)) => {
                        if let Some(i) = step(&options, Some(index), *key == NavKey::Down) {
                            nav.focus(i);
                        }
                    }
                    InteractAction::Nav(key) => {
                        if let Some(i) = nav_target(*key, index, options.len()) {
                            nav.focus(i);
                        }
                    }
                    InteractAction::Typed(typed) => {
                        let search = type_ahead.push(typed);
                        if let Some(i) = find_typed(&options, &search, Some(index)) {
                            nav.focus(i);
                        }
                    }
                    _ => {}
                },
            );
            element
                .style(move |s| row_style(focused.get())(s))
                .disabled(move || disabled)
        },
        None,
    );
    nav.set_ctl(list_ctl);
    nav.focus(current.unwrap_or(0));
    let height = count.min(VISIBLE_ROWS) as f64 * ROW;
    let list = list.style(move |s| s.height(height).fill_width()).build();
    interact(
        column((list,)).style(|s| s.fill_width()).build(),
        Role::ListBox,
        InteractFlags::default(),
        InteractState::default(),
        |_| {},
    )
    .style(list_style)
    .build()
}

// --- MARK: Combobox

/// A text field bound to `value` that suggests completions while typing. Arrow keys move
/// through the suggestions, Enter or a click takes one, Escape closes them.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let city = signal(String::new());
/// # let names = vec![String::from("Berlin"), String::from("Bern")];
/// ui! {
///     combobox(city, move |q| names.iter().filter(|n| n.starts_with(q)).cloned().collect(), placeholder: "City")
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
/// # let city = signal(String::new());
/// # let names = vec![String::from("Berlin"), String::from("Bern")];
/// combobox(city, move |q| names.iter().filter(|n| n.starts_with(q)).cloned().collect()).placeholder("City")
/// # }; }
/// ```
pub fn combobox(
    value: impl Into<deltaui_reactive::Binding<String>>,
    suggestions: impl Fn(&str) -> Vec<String> + 'static,
) -> ComboboxView {
    ComboboxView {
        mods: Default::default(),
        value: value.into(),
        suggestions: Rc::new(suggestions),
        placeholder: None,
        on_select: None,
        on_submit: None,
        bare: false,
    }
}

type Suggestions = Rc<dyn Fn(&str) -> Vec<String>>;

/// A combobox; see [`combobox`].
pub struct ComboboxView {
    value: deltaui_reactive::Binding<String>,
    suggestions: Suggestions,
    placeholder: Option<crate::view::TextSource>,
    on_select: Option<Rc<dyn Fn(String)>>,
    on_submit: Option<Rc<dyn Fn(String)>>,
    bare: bool,
    mods: crate::view::Mods,
}

impl ComboboxView {
    /// Called when the user changes the value, with the new text. The bound value is set first;
    /// changes made to it from elsewhere don't call it.
    pub fn on_change(mut self, f: impl FnMut(String) + 'static) -> Self {
        self.value = self.value.on_set(f);
        self
    }
}

impl ComboboxView {
    /// Hint text shown while the field is empty.
    pub fn placeholder(mut self, text: impl crate::view::IntoText) -> Self {
        self.placeholder = Some(text.into_text());
        self
    }

    /// Called when Enter is pressed with no suggestion highlighted, with the typed text.
    pub fn on_submit(mut self, f: impl FnMut(String) + 'static) -> Self {
        self.on_submit = Some(crate::util::shared1(f));
        self
    }

    /// Without the field's own border and background, for a combobox inside another field
    /// (the tag input).
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Called when a suggestion is taken (after `value` was set to it).
    pub fn on_select(mut self, f: impl FnMut(String) + 'static) -> Self {
        self.on_select = Some(crate::util::shared1(f));
        self
    }
}

impl crate::view::Widget for ComboboxView {
    fn build_node(self) -> Element {
        let value = self.value;
        let suggestions = self.suggestions;
        let items = Memo::new(move || suggestions(&value.get()));
        let open = Signal::new(false);
        let active = Signal::new(None::<usize>);
        let focused = StoredValue::new(false);
        // The pointer is on the suggestions (a click there takes the focus from the field
        // for a moment; that mustn't close them).
        let over_list = StoredValue::new(false);
        let field_id: Rc<std::cell::Cell<Option<NodeId>>> = Rc::default();
        // Taking a suggestion changes the text: don't reopen for that change.
        let accepting = StoredValue::new(false);
        let on_select = self.on_select;
        let on_submit = self.on_submit;
        let bare = self.bare;

        deltaui_reactive::Effect::new(move || {
            let has_items = items.with(|i| !i.is_empty());
            value.with(|_| ());
            let (is_focused, is_accepting) = (focused.get_value(), accepting.get_value());
            deltaui_reactive::untrack(|| {
                if is_accepting {
                    accepting.update_value(|a| *a = false);
                    open.set(false);
                } else {
                    open.set(is_focused && has_items);
                    active.set(None);
                }
            });
        });

        let field_for_accept = field_id.clone();
        let accept = Rc::new(move |index: usize| {
            if let Some(text) = items.with_untracked(|i| i.get(index).cloned()) {
                accepting.update_value(|a| *a = true);
                value.set(text.clone());
                open.set(false);
                over_list.update_value(|o| *o = false);
                if let Some(id) = field_for_accept.get() {
                    crate::input::focus(id);
                }
                if let Some(f) = &on_select {
                    f(text);
                }
            }
        });

        let mut input = crate::widgets::text_input(value);
        if let Some(placeholder) = self.placeholder {
            input = input.placeholder(placeholder);
        }
        if let Some(f) = on_submit {
            input = input.on_submit(move |text| f(text));
        }
        let field = if bare {
            input
                .style(|s| {
                    s.fill_width()
                        .border(0.0, peniko::Color::TRANSPARENT)
                        .background(peniko::Color::TRANSPARENT)
                })
                .build()
        } else {
            input.build()
        };
        let wrapper = interact(
            field,
            Role::GenericContainer,
            InteractFlags {
                watch: true,
                ..Default::default()
            },
            InteractState {
                has_popup: true,
                ..Default::default()
            },
            move |action| {
                if let InteractAction::FocusWithin(f) = action {
                    focused.update_value(|v| *v = *f);
                    if !f && !over_list.get_value() {
                        open.set(false);
                    }
                }
            },
        );
        let wrapper_id = wrapper.id;
        field_id.set(Some(wrapper_id));

        let _ = layer_view(
            open,
            move || OverlaySpec {
                anchor: Some(wrapper_id),
                placement: Some((Side::Below, 4.0, false)),
                match_anchor_width: true,
                keep: vec![wrapper_id],
                ..Default::default()
            },
            Rc::new(move || suggestion_list(items, active, open, over_list, accept.clone())),
        );
        wrapper.style(|s| s.fill_width()).build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget ComboboxView);

/// The suggestions under a combobox; the text field keeps the focus, arrow keys are
/// captured while the list is open.
fn suggestion_list(
    items: Memo<Vec<String>>,
    active: Signal<Option<usize>>,
    open: Signal<bool>,
    over_list: StoredValue<bool>,
    accept: Rc<dyn Fn(usize)>,
) -> Element {
    let nav = Rc::new(RowNav::default());
    let accept_key = accept.clone();
    let nav_keys = nav.clone();
    crate::shortcuts::capture_keys(move |key, modifiers| {
        if !modifiers.is_empty() {
            return false;
        }
        let len = items.with_untracked(|i| i.len());
        let from = active.get_untracked();
        let target = match key {
            NamedKey::ArrowDown => Some(from.map_or(0, |a| (a + 1) % len.max(1))),
            NamedKey::ArrowUp => {
                Some(from.map_or(len.saturating_sub(1), |a| (a + len - 1) % len.max(1)))
            }
            NamedKey::PageDown | NamedKey::PageUp | NamedKey::Home | NamedKey::End => from
                .and_then(|a| {
                    let nav_key = match key {
                        NamedKey::PageDown => NavKey::PageDown,
                        NamedKey::PageUp => NavKey::PageUp,
                        NamedKey::Home => NavKey::Home,
                        _ => NavKey::End,
                    };
                    nav_target(nav_key, a, len)
                }),
            NamedKey::Enter => {
                return match from {
                    Some(index) => {
                        accept_key(index);
                        true
                    }
                    None => false,
                };
            }
            NamedKey::Escape => {
                open.set(false);
                return true;
            }
            _ => return false,
        };
        if let Some(target) = target
            && len > 0
        {
            active.set(Some(target));
            nav_keys.reveal(target);
        }
        true
    });

    let _nav_rows = nav.clone();
    let (list, list_ctl) = virtual_list_ctl(
        move || items.with(|i| i.len()),
        move |index| {
            let label = move || items.with(|i| i.get(index).cloned().unwrap_or_default());
            let content = row((text(label).flex(1.0),)).build();
            let accept = accept.clone();
            let element = interact(
                content,
                Role::ListBoxOption,
                InteractFlags {
                    activate: true,
                    watch: true,
                    ..Default::default()
                },
                InteractState::default(),
                move |action| match action {
                    InteractAction::Activate(_) => accept(index),
                    InteractAction::Hover(hovered) => {
                        over_list.update_value(|o| *o = *hovered);
                        if *hovered {
                            active.set(Some(index));
                        }
                    }
                    _ => {}
                },
            );
            element.style(move |s| row_style(active.get() == Some(index))(s))
        },
        None,
    );
    nav.set_ctl(list_ctl);
    let list = list
        .style(move |s| {
            let rows = items.with(|i| i.len()).clamp(1, VISIBLE_ROWS);
            s.height(rows as f64 * ROW).fill_width()
        })
        .build();
    interact(
        list,
        Role::ListBox,
        InteractFlags::default(),
        InteractState::default(),
        |_| {},
    )
    .style(list_style)
    .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Vec<DropdownOption<u8>> {
        vec![
            DropdownOption::new(0, "Austria"),
            DropdownOption::new(1, "Belgium").disabled(),
            DropdownOption::new(2, "Bulgaria"),
            DropdownOption::new(3, "Germany"),
            DropdownOption::new(4, "Greece"),
        ]
    }

    #[test]
    fn stepping_skips_disabled_and_wraps() {
        let o = options();
        assert_eq!(step(&o, Some(0), true), Some(2));
        assert_eq!(step(&o, Some(2), false), Some(0));
        assert_eq!(step(&o, Some(4), true), Some(0));
        assert_eq!(step(&o, None, true), Some(0));
        assert_eq!(step(&o, None, false), Some(4));
    }

    #[test]
    fn type_ahead_matches_prefixes_and_cycles() {
        let o = options();
        assert_eq!(find_typed(&o, "g", None), Some(3));
        assert_eq!(find_typed(&o, "gr", None), Some(4));
        assert_eq!(
            find_typed(&o, "b", None),
            Some(2),
            "skips the disabled Belgium"
        );
        // Repeating a letter cycles through the matches.
        assert_eq!(find_typed(&o, "gg", Some(3)), Some(4));
        assert_eq!(find_typed(&o, "x", None), None);
    }
}
