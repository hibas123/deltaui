//! Translating the UI: message catalogs per language, plurals, locale-aware numbers and dates.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! # let (user, n) = ("Ada", 3);
//! // Texts live in catalogs (`key = value`, `{name}` placeholders, `key.one` / `key.other`
//! // for plurals). Load them from files embedded in the binary:
//! i18n::add_catalog("de", "greeting = Hallo {name}!\nfiles.one = 1 Datei\nfiles.other = {count} Dateien");
//! i18n::use_system_locale();              // or i18n::set_locale("de")
//!
//! let hello = text(t("greeting").arg("name", user)); // "Hallo Ada!" – follows locale changes
//! let files = text(t("files").count(n));             // "1 Datei" / "3 Dateien"
//! # }; }
//! ```
//!
//! The library's own texts (tooltips, dialog buttons, month names, …) are built in for
//! English, German, French and Spanish and live under the keys `ui.*` and `date.*`; an app can
//! override any of them or add other languages with [`add_catalog`].
//!
//! Lookups try the full locale (`de-AT`), then its language (`de`), then the fallback locale
//! (English by default), and finally show the key itself.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::fmt::Display;

use deltaui_reactive::{Owner, Signal};

use crate::view::{IntoText, TextSource};

/// The catalogs shipped with the library.
const BUILTIN: [(&str, &str); 5] = [
    ("en", include_str!("i18n/en.txt")),
    ("en-GB", include_str!("i18n/en-GB.txt")),
    ("de", include_str!("i18n/de.txt")),
    ("fr", include_str!("i18n/fr.txt")),
    ("es", include_str!("i18n/es.txt")),
];

type Messages = HashMap<String, String>;

#[derive(Default)]
struct State {
    catalogs: HashMap<String, Messages>,
    fallback: String,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::with_builtin());
    static SIGNALS: RefCell<Option<(Signal<String>, Signal<u64>)>> = const { RefCell::new(None) };
}

impl State {
    fn with_builtin() -> Self {
        let mut state = State {
            catalogs: HashMap::new(),
            fallback: "en".into(),
        };
        for (locale, source) in BUILTIN {
            state
                .catalogs
                .entry(normalize(locale))
                .or_default()
                .extend(parse(source));
        }
        state
    }
}

/// The current locale and a counter that changes whenever catalogs are added; reading
/// either subscribes to changes.
fn signals() -> (Signal<String>, Signal<u64>) {
    SIGNALS.with(|s| {
        *s.borrow_mut().get_or_insert_with(|| {
            // Like the theme, the locale outlives every component.
            Owner::new_root().with(|| (Signal::new(String::from("en")), Signal::new(0)))
        })
    })
}

// --- MARK: Catalogs

/// `de_at` / `DE-at` → `de-AT`.
fn normalize(tag: &str) -> String {
    let tag = tag.split(['.', '@']).next().unwrap_or(tag);
    let mut parts = tag.split(['-', '_']);
    let mut out = parts.next().unwrap_or("").to_lowercase();
    for part in parts {
        out.push('-');
        if part.len() == 2 {
            out.push_str(&part.to_uppercase());
        } else {
            out.push_str(part);
        }
    }
    out
}

/// Parses `key = value` lines. `#` starts a comment line; a line starting with whitespace
/// continues the previous value on a new line; `\n` and `\\` are escapes.
fn parse(source: &str) -> Messages {
    let mut out = Messages::new();
    let mut last: Option<String> = None;
    for line in source.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') && !line.starts_with(' ') {
            continue;
        }
        if line.starts_with([' ', '\t'])
            && let Some(key) = &last
        {
            if let Some(value) = out.get_mut(key) {
                value.push('\n');
                value.push_str(&unescape(line.trim()));
            }
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim().to_string();
            out.insert(key.clone(), unescape(value.trim()));
            last = Some(key);
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Adds the messages of a catalog file for `locale` (e.g. `"de"` or `"pt-BR"`). Existing keys
/// are replaced, so an app can override the library's texts.
pub fn add_catalog(locale: &str, source: &str) {
    add_messages(locale, parse(source));
}

/// Adds messages for `locale` from key/value pairs.
pub fn add_messages<K: Into<String>, V: Into<String>>(
    locale: &str,
    messages: impl IntoIterator<Item = (K, V)>,
) {
    STATE.with(|s| {
        s.borrow_mut()
            .catalogs
            .entry(normalize(locale))
            .or_default()
            .extend(messages.into_iter().map(|(k, v)| (k.into(), v.into())));
    });
    signals().1.update(|v| *v += 1);
}

/// The locale used when a text is missing in the current one (default `"en"`).
pub fn set_fallback_locale(locale: &str) {
    STATE.with(|s| s.borrow_mut().fallback = normalize(locale));
    signals().1.update(|v| *v += 1);
}

/// The locales that have a catalog, sorted (for a language picker).
pub fn available_locales() -> Vec<String> {
    let set: BTreeSet<String> = STATE.with(|s| s.borrow().catalogs.keys().cloned().collect());
    // Region-only overrides such as `en-GB` aren't languages of their own.
    set.into_iter().filter(|l| !l.contains('-')).collect()
}

/// The language's own name, e.g. `"Deutsch"` for `"de"` (the tag for unknown languages).
pub fn locale_name(locale: &str) -> String {
    let language = normalize(locale);
    let language = language.split('-').next().unwrap_or("");
    match language {
        "en" => "English",
        "de" => "Deutsch",
        "fr" => "Français",
        "es" => "Español",
        "it" => "Italiano",
        "pt" => "Português",
        "nl" => "Nederlands",
        "pl" => "Polski",
        "cs" => "Čeština",
        "sv" => "Svenska",
        "da" => "Dansk",
        "nb" | "no" => "Norsk",
        "fi" => "Suomi",
        "ru" => "Русский",
        "uk" => "Українська",
        "tr" => "Türkçe",
        "ar" => "العربية",
        "he" => "עברית",
        "ja" => "日本語",
        "ko" => "한국어",
        "zh" => "中文",
        other => return other.to_string(),
    }
    .to_string()
}

// --- MARK: Locale

/// The current locale tag, e.g. `"de"` or `"en-GB"`. Reading it in a style or effect
/// subscribes to changes.
pub fn locale() -> String {
    signals().0.get()
}

/// Switches the language of the whole UI.
pub fn set_locale(locale: &str) {
    signals().0.set_if_changed(normalize(locale));
}

/// The language of the operating system (or browser), e.g. `"de-DE"`.
pub fn system_locale() -> Option<String> {
    sys_locale::get_locale().map(|l| normalize(&l))
}

/// Uses the system language if there is a catalog for it, otherwise keeps the current one.
pub fn use_system_locale() {
    if let Some(system) = system_locale() {
        let language = system.split('-').next().unwrap_or("").to_string();
        let has = |l: &str| STATE.with(|s| s.borrow().catalogs.contains_key(l));
        if has(&system) {
            set_locale(&system);
        } else if has(&language) {
            set_locale(&language);
        }
    }
}

/// Registers `catalogs` (`(locale, source)`, the first one is the fallback) and follows the
/// user's language choice, which is saved under `key`: `"auto"` (the default) uses the system
/// language when there is a catalog for it, any other value is a locale tag. Returns the choice;
/// set it (e.g. from a language picker) to switch the UI language and remember it.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// const LANGUAGES: [(&str, &str); 2] = [("en", "hello = Hello"), ("de", "hello = Hallo")];
/// let language = i18n::init_with_user_choice(&LANGUAGES, "app.language");
/// # }; }
/// ```
pub fn init_with_user_choice(
    catalogs: &[(&str, &str)],
    key: impl Into<String>,
) -> deltaui_reactive::Signal<String> {
    for (locale, source) in catalogs {
        add_catalog(locale, source);
    }
    if let Some((first, _)) = catalogs.first() {
        set_fallback_locale(first);
    }
    let choice = crate::persist::persisted(key, "auto".to_owned());
    deltaui_reactive::effect(move || {
        let choice = choice.get();
        if choice == "auto" {
            // Untracked: the system language doesn't change while the app runs.
            deltaui_reactive::untrack(use_system_locale);
        } else {
            set_locale(&choice);
        }
    });
    choice
}

/// Whether the current language is written right to left. (Layouts are not mirrored
/// automatically; apps can use this to adapt.)
pub fn is_rtl() -> bool {
    let locale = locale();
    matches!(
        locale.split('-').next().unwrap_or(""),
        "ar" | "he" | "fa" | "ur" | "ps" | "yi"
    )
}

// --- MARK: Plurals

/// A plural category (CLDR).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plural {
    /// Used by languages with a separate form for 0 (Arabic, …).
    Zero,
    /// Singular.
    One,
    /// Dual (Arabic, Hebrew, …).
    Two,
    /// A few (Slavic languages, …).
    Few,
    /// Many (Slavic languages, …).
    Many,
    /// Everything else.
    Other,
}

impl Plural {
    fn suffix(self) -> &'static str {
        match self {
            Plural::Zero => "zero",
            Plural::One => "one",
            Plural::Two => "two",
            Plural::Few => "few",
            Plural::Many => "many",
            Plural::Other => "other",
        }
    }
}

/// The plural category of `n` in `locale`'s language.
pub fn plural_category(locale: &str, n: f64) -> Plural {
    let language = normalize(locale);
    let language = language.split('-').next().unwrap_or("");
    let integer = n.fract() == 0.0;
    let i = n.abs() as u64;
    let (m10, m100) = (i % 10, i % 100);
    match language {
        "ja" | "zh" | "ko" | "vi" | "th" | "id" | "ms" => Plural::Other,
        "fr" | "pt" => {
            if (0.0..2.0).contains(&n) {
                Plural::One
            } else {
                Plural::Other
            }
        }
        "ru" | "uk" | "be" => {
            if !integer {
                Plural::Other
            } else if m10 == 1 && m100 != 11 {
                Plural::One
            } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
                Plural::Few
            } else {
                Plural::Many
            }
        }
        "pl" => {
            if !integer {
                Plural::Other
            } else if i == 1 {
                Plural::One
            } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
                Plural::Few
            } else {
                Plural::Many
            }
        }
        "cs" | "sk" => {
            if !integer {
                Plural::Many
            } else if i == 1 {
                Plural::One
            } else if (2..=4).contains(&i) {
                Plural::Few
            } else {
                Plural::Other
            }
        }
        "ar" => {
            if !integer {
                Plural::Other
            } else if i == 0 {
                Plural::Zero
            } else if i == 1 {
                Plural::One
            } else if i == 2 {
                Plural::Two
            } else if (3..=10).contains(&m100) {
                Plural::Few
            } else if (11..=99).contains(&m100) {
                Plural::Many
            } else {
                Plural::Other
            }
        }
        "he" => match i {
            1 if integer => Plural::One,
            2 if integer => Plural::Two,
            _ => Plural::Other,
        },
        _ => {
            if n == 1.0 {
                Plural::One
            } else {
                Plural::Other
            }
        }
    }
}

// --- MARK: Looking up

/// The locales to try, most specific first.
fn chain(locale: &str) -> Vec<String> {
    let locale = normalize(locale);
    let fallback = STATE.with(|s| s.borrow().fallback.clone());
    let mut out = vec![locale.clone()];
    if let Some((language, _)) = locale.split_once('-') {
        out.push(language.to_string());
    }
    out.push(fallback.clone());
    if let Some((language, _)) = fallback.split_once('-') {
        out.push(language.to_string());
    }
    out.dedup();
    out
}

fn lookup(locale: &str, key: &str, count: Option<f64>) -> Option<String> {
    STATE.with(|s| {
        let state = s.borrow();
        for candidate in chain(locale) {
            let Some(messages) = state.catalogs.get(&candidate) else {
                continue;
            };
            if let Some(n) = count {
                let category = plural_category(&candidate, n).suffix();
                for suffix in [category, "other"] {
                    if let Some(m) = messages.get(&format!("{key}.{suffix}")) {
                        return Some(m.clone());
                    }
                }
            }
            if let Some(m) = messages.get(key) {
                return Some(m.clone());
            }
        }
        None
    })
}

/// Replaces `{name}` with the argument of that name; `{{` and `}}` are literal braces.
fn interpolate(template: &str, args: &[(String, String)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                let mut name = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    name.push(c);
                }
                match args.iter().find(|(n, _)| *n == name) {
                    Some((_, value)) if closed => out.push_str(value),
                    _ => {
                        out.push('{');
                        out.push_str(&name);
                        if closed {
                            out.push('}');
                        }
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// A translated text: resolves against the current locale whenever it is shown, so UI built
/// with it follows [`set_locale`]. Created by [`t`].
#[derive(Clone, Debug)]
pub struct Tr {
    key: String,
    count: Option<f64>,
    args: Vec<(String, String)>,
}

/// The text for `key` in the current language.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # struct User { name: String }
/// # fn main() { let _ = {
/// # let user = User { name: "Ada".into() };
/// # let unread = 3;
/// let title = text(t("settings.title"));
/// let welcome = text(t("welcome").arg("name", &user.name));
/// let unread = text(t("inbox.unread").count(unread)); // inbox.unread.one / inbox.unread.other
/// # }; }
/// ```
pub fn t(key: impl Into<String>) -> Tr {
    Tr {
        key: key.into(),
        count: None,
        args: Vec::new(),
    }
}

impl Tr {
    /// Fills `{name}` in the message.
    pub fn arg(mut self, name: &str, value: impl Display) -> Self {
        self.args.push((name.to_string(), value.to_string()));
        self
    }

    /// Chooses the plural form for `n` (`key.one`, `key.other`, …) and fills `{count}` with
    /// `n` formatted for the language.
    pub fn count(mut self, n: impl Into<f64>) -> Self {
        self.count = Some(n.into());
        self
    }

    /// The text now. Inside a style or effect this subscribes to locale changes.
    pub fn get(&self) -> String {
        let (locale, version) = signals();
        version.track();
        self.resolve(&locale.get())
    }

    fn resolve(&self, locale: &str) -> String {
        let Some(template) = lookup(locale, &self.key, self.count) else {
            tracing::warn!(key = %self.key, locale, "missing translation");
            return self.key.clone();
        };
        let mut args = self.args.clone();
        if let Some(n) = self.count
            && !args.iter().any(|(name, _)| name == "count")
        {
            args.push(("count".into(), format_number_in(locale, n, 3)));
        }
        interpolate(&template, &args)
    }
}

impl Display for Tr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.get())
    }
}

impl IntoText for Tr {
    fn into_text(self) -> TextSource {
        TextSource::Dynamic(Box::new(move || self.get()))
    }
}

impl From<Tr> for String {
    fn from(tr: Tr) -> Self {
        tr.get()
    }
}

impl crate::view::View for Tr {
    fn build(self) -> crate::view::Element {
        crate::view::View::build(crate::widgets::text(self))
    }
}

/// A built-in library text (`ui.<name>`).
pub(crate) fn ui(name: &str) -> Tr {
    t(format!("ui.{name}"))
}

// --- MARK: Numbers and dates

/// (grouping separator, decimal separator) of a language.
fn separators(locale: &str) -> (&'static str, &'static str) {
    let locale = normalize(locale);
    if locale == "de-CH" || locale == "de-LI" {
        return ("’", ".");
    }
    match locale.split('-').next().unwrap_or("") {
        "de" | "es" | "it" | "nl" | "pt" | "da" | "tr" | "id" | "el" | "ro" | "hr" | "sl" => {
            (".", ",")
        }
        "fr" => ("\u{202f}", ","),
        "ru" | "uk" | "pl" | "cs" | "sk" | "sv" | "nb" | "no" | "fi" | "bg" | "hu" => {
            ("\u{a0}", ",")
        }
        _ => (",", "."),
    }
}

fn format_number_in(locale: &str, n: f64, max_decimals: usize) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    let (group, decimal) = separators(locale);
    let text = format!("{:.*}", max_decimals, n.abs());
    let (int_part, frac) = text.split_once('.').unwrap_or((&text, ""));
    let frac = frac.trim_end_matches('0');
    let mut grouped = String::new();
    for (i, c) in int_part.chars().enumerate() {
        if i > 0 && (int_part.len() - i).is_multiple_of(3) {
            grouped.push_str(group);
        }
        grouped.push(c);
    }
    let mut out = String::new();
    if n < 0.0 && (grouped != "0" || !frac.is_empty()) {
        out.push('-');
    }
    out.push_str(&grouped);
    if !frac.is_empty() {
        out.push_str(decimal);
        out.push_str(frac);
    }
    out
}

/// `1234.5` as `1,234.5` (English), `1.234,5` (German), `1 234,5` (French), … with at most
/// `max_decimals` decimals (trailing zeros dropped). Reactive like [`Tr::get`].
pub fn format_number(n: f64, max_decimals: usize) -> String {
    format_number_in(&locale(), n, max_decimals)
}

/// Digits of a currency's minor unit (ISO 4217): 0 for the yen, 3 for the dinars, else 2.
pub fn currency_digits(currency: &str) -> u32 {
    match currency.to_ascii_uppercase().as_str() {
        "JPY" | "KRW" | "VND" | "CLP" | "ISK" | "PYG" | "UGX" | "XAF" | "XOF" | "HUF" => 0,
        "BHD" | "KWD" | "OMR" | "JOD" | "TND" | "LYD" | "IQD" => 3,
        _ => 2,
    }
}

fn currency_symbol(currency: &str) -> Option<&'static str> {
    Some(match currency.to_ascii_uppercase().as_str() {
        "EUR" => "€",
        "USD" => "$",
        "GBP" => "£",
        "JPY" => "¥",
        "INR" => "₹",
        "KRW" => "₩",
        "PLN" => "zł",
        "RUB" => "₽",
        "UAH" => "₴",
        "TRY" => "₺",
        "ILS" => "₪",
        "BRL" => "R$",
        _ => return None,
    })
}

fn group_digits(digits: &str, group: &str) -> String {
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(group);
        }
        out.push(c);
    }
    out
}

fn format_money_in(locale: &str, minor: i64, currency: &str) -> String {
    let (group, decimal) = separators(locale);
    let digits = currency_digits(currency);
    let abs = minor.unsigned_abs();
    let scale = 10u64.pow(digits);
    let whole = group_digits(&(abs / scale).to_string(), group);
    let amount = if digits == 0 {
        whole
    } else {
        format!(
            "{whole}{decimal}{:0width$}",
            abs % scale,
            width = digits as usize
        )
    };
    let sign = if minor < 0 { "-" } else { "" };
    let lang = normalize(locale);
    let lang = lang.split('-').next().unwrap_or("");
    // English and East Asian languages put the symbol first; most others after, with a space.
    let before =
        matches!(lang, "en" | "ja" | "zh" | "ko" | "he" | "th" | "hi" | "") || lang == "nl";
    match (currency_symbol(currency), before) {
        (Some(sym), true) if lang == "nl" => format!("{sym}\u{a0}{sign}{amount}"),
        (Some(sym), true) => format!("{sign}{sym}{amount}"),
        (None, true) => format!("{sign}{}\u{a0}{amount}", currency.to_ascii_uppercase()),
        (sym, false) => format!(
            "{sign}{amount}\u{a0}{}",
            sym.map_or_else(|| currency.to_ascii_uppercase(), str::to_owned)
        ),
    }
}

/// An amount of money in minor units (cents) as the current language writes it:
/// `format_money(123450, "EUR")` is `€1,234.50` in English, `1.234,50 €` in German. The digits
/// after the separator follow the currency (none for the yen). Reactive like [`Tr::get`].
pub fn format_money(minor: i64, currency: &str) -> String {
    format_money_in(&locale(), minor, currency)
}

fn parse_number_in(locale: &str, input: &str) -> Option<f64> {
    let (_, decimal) = separators(locale);
    // A currency sign or code, and the minus, before or after the digits.
    let outer = |c: char| {
        c.is_alphabetic()
            || c.is_whitespace()
            || matches!(
                c,
                '-' | '−' | '€' | '$' | '£' | '¥' | '₹' | '₩' | '₽' | '₴' | '₺' | '₪'
            )
    };
    let t = input.trim();
    let start = t.find(|c: char| !outer(c)).unwrap_or(t.len());
    let negative = t[..start].contains(['-', '−']);
    let core = t[start..].trim_end_matches(outer);
    let mut cleaned = String::new();
    for c in core.chars() {
        match c {
            '0'..='9' | '.' | ',' => cleaned.push(c),
            // Group separators that are spaces or apostrophes.
            _ if c.is_whitespace() || matches!(c, '\'' | '’' | '\u{202f}') => {}
            _ => return None,
        }
    }
    if cleaned.is_empty() {
        return None;
    }
    let (commas, dots) = (cleaned.matches(',').count(), cleaned.matches('.').count());
    let decimal_sep = match (commas, dots) {
        (0, 0) => None,
        // Both: the last one is the decimal separator.
        (_, _) if commas > 0 && dots > 0 => {
            if cleaned.rfind(',') > cleaned.rfind('.') {
                Some(',')
            } else {
                Some('.')
            }
        }
        // One kind, several times: grouping.
        (n, 0) | (0, n) if n > 1 => None,
        // One separator once: the language's decimal one, or a group of exactly three digits.
        _ => {
            let sep = if commas == 1 { ',' } else { '.' };
            let after = cleaned.len() - cleaned.find(sep).unwrap() - 1;
            if decimal.starts_with(sep) || after != 3 {
                Some(sep)
            } else {
                None
            }
        }
    };
    let normalized: String = cleaned
        .chars()
        .filter_map(|c| match c {
            '.' | ',' if Some(c) == decimal_sep => Some('.'),
            '.' | ',' => None,
            c => Some(c),
        })
        .collect();
    let value: f64 = normalized.parse().ok()?;
    value
        .is_finite()
        .then_some(if negative { -value } else { value })
}

/// A number as people type it in the current language: `1,234.5` or `1.234,5`, `1 234,5`,
/// `12,50 €`. Grouping separators, spaces and currency signs are skipped; with both `.` and
/// `,` the last one is the decimal separator; a single one is decimal unless it is the
/// language's grouping separator before exactly three digits. `None` for anything else.
pub fn parse_number(input: &str) -> Option<f64> {
    parse_number_in(&locale(), input)
}

/// An amount of money typed in the current language, in minor units of `currency`:
/// `parse_money("12,50 €", "EUR")` is `Some(1250)` in German. Rounded to the currency's
/// digits.
pub fn parse_money(input: &str, currency: &str) -> Option<i64> {
    let value = parse_number(input)?;
    let minor = (value * 10f64.powi(currency_digits(currency) as i32)).round();
    (minor.abs() < 9.0e15).then_some(minor as i64)
}

/// How much of a date [`format_date`] writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateStyle {
    /// Numeric: `10/15/2026`, `15.10.2026`.
    Short,
    /// With the month's name: `October 15, 2026`, `15. Oktober 2026`.
    Long,
}

/// A date in the current language's order and month names.
pub fn format_date(date: crate::Date, style: DateStyle) -> String {
    let key = match style {
        DateStyle::Short => "date.short",
        DateStyle::Long => "date.long",
    };
    let month = match style {
        DateStyle::Short => format!("{:02}", date.month),
        DateStyle::Long => month_name(date.month),
    };
    let day = match style {
        DateStyle::Short => format!("{:02}", date.day),
        DateStyle::Long => date.day.to_string(),
    };
    t(key)
        .arg("year", date.year)
        .arg("month", month)
        .arg("day", day)
        .get()
}

/// The name of month `1..=12`.
pub fn month_name(month: u8) -> String {
    t(format!("date.month.{month}")).get()
}

/// The short name of a weekday `1..=7` (Monday first).
pub fn weekday_short(weekday: u8) -> String {
    t(format!("date.weekday.{weekday}")).get()
}

#[cfg(test)]
mod tests {
    #[test]
    fn money_is_written_as_the_language_does() {
        assert_eq!(super::format_money_in("en", 123450, "EUR"), "€1,234.50");
        assert_eq!(super::format_money_in("en-US", -500, "usd"), "-$5.00");
        assert_eq!(
            super::format_money_in("de", 123450, "EUR"),
            "1.234,50\u{a0}€"
        );
        assert_eq!(super::format_money_in("de", 5, "EUR"), "0,05\u{a0}€");
        assert_eq!(
            super::format_money_in("fr", 123450, "CHF"),
            "1\u{202f}234,50\u{a0}CHF"
        );
        assert_eq!(
            super::format_money_in("en", 123450, "CHF"),
            "CHF\u{a0}1,234.50"
        );
        assert_eq!(super::format_money_in("ja", 1500, "JPY"), "¥1,500");
        assert_eq!(super::format_money_in("en", 1500, "KWD"), "KWD\u{a0}1.500");
    }

    #[test]
    fn numbers_are_read_as_people_type_them() {
        let en = |s| super::parse_number_in("en", s);
        let de = |s| super::parse_number_in("de", s);
        assert_eq!(en("1,234.5"), Some(1234.5));
        assert_eq!(en("1,234"), Some(1234.0), "English grouping");
        assert_eq!(de("1,234"), Some(1.234), "German decimal");
        assert_eq!(de("1.234"), Some(1234.0), "German grouping");
        assert_eq!(de("1.234,50 €"), Some(1234.5));
        assert_eq!(en("12.5"), Some(12.5));
        assert_eq!(en("12,50"), Some(12.5), "two digits after: decimal");
        assert_eq!(de("1 299,00"), Some(1299.0));
        assert_eq!(en("1,000,000"), Some(1e6));
        assert_eq!(en("-€3.10"), Some(-3.1));
        assert_eq!(en("CHF 1'234.50"), Some(1234.5));
        assert_eq!(en(""), None);
        assert_eq!(en("12 kg"), Some(12.0), "a unit after the digits");
        assert_eq!(en("12a3"), None, "but not between them");
        assert_eq!(en("€-3.10"), Some(-3.1));
        assert_eq!(en("1/2"), None);
    }

    use super::*;

    #[test]
    fn parse_format() {
        let m = parse("# comment\na = One\nb = Line one\n  line two\nc = x \\n y\n");
        assert_eq!(m["a"], "One");
        assert_eq!(m["b"], "Line one\nline two");
        assert_eq!(m["c"], "x \n y");
    }

    #[test]
    fn interpolation() {
        let args = vec![("name".to_string(), "Ada".to_string())];
        assert_eq!(interpolate("Hi {name}!", &args), "Hi Ada!");
        assert_eq!(
            interpolate("{{x}} {name} {other}", &args),
            "{x} Ada {other}"
        );
    }

    #[test]
    fn plural_rules() {
        assert_eq!(plural_category("en", 1.0), Plural::One);
        assert_eq!(plural_category("en", 0.0), Plural::Other);
        assert_eq!(plural_category("fr", 0.0), Plural::One);
        assert_eq!(plural_category("ru", 21.0), Plural::One);
        assert_eq!(plural_category("ru", 3.0), Plural::Few);
        assert_eq!(plural_category("ru", 11.0), Plural::Many);
        assert_eq!(plural_category("pl", 22.0), Plural::Few);
        assert_eq!(plural_category("ar", 0.0), Plural::Zero);
        assert_eq!(plural_category("ja", 1.0), Plural::Other);
    }

    #[test]
    fn numbers() {
        assert_eq!(format_number_in("en", 1234567.891, 2), "1,234,567.89");
        assert_eq!(format_number_in("de", 1234.5, 2), "1.234,5");
        assert_eq!(format_number_in("fr", 1234.5, 2), "1\u{202f}234,5");
        assert_eq!(format_number_in("de-CH", 1234.0, 0), "1’234");
        assert_eq!(format_number_in("en", -0.0004, 3), "0");
    }

    #[test]
    fn lookup_falls_back() {
        add_messages("en", [("only_en", "English"), ("both", "Both")]);
        add_messages("de", [("both", "Beide")]);
        assert_eq!(lookup("de-AT", "both", None).as_deref(), Some("Beide"));
        assert_eq!(lookup("de-AT", "only_en", None).as_deref(), Some("English"));
        assert_eq!(lookup("de", "missing", None), None);
    }
}
