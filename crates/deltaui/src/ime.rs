//! What the input method and the on-screen keyboard are told: whether a text field has the
//! focus, what kind of text it takes, and where its caret is.

use std::cell::RefCell;

use kurbo::Rect;

use crate::tree::WinId;

/// What a single-line text field takes. It picks the on-screen keyboard (digits, a key for `@`,
/// one for `.com`) and, on the web, the type of the browser's field, which the browser's
/// suggestions and autofill go by.
///
/// ```no_run
/// # use deltaui::prelude::*;
/// # fn main() {
/// let mail = signal(String::new());
/// let field = text_input(mail).kind(InputKind::Email).autofill(Autofill::Email);
/// # }
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum InputKind {
    #[default]
    Text,
    /// Whole numbers: a keypad with digits and a minus sign.
    Number,
    /// Numbers with a decimal separator.
    Decimal,
    Email,
    Url,
    /// A phone number: the dial pad.
    Phone,
    /// A search query: the keyboard's Enter key says "search".
    Search,
}

/// Which letters the on-screen keyboard capitalizes by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Capitalize {
    /// None (the default of single-line fields: user names, codes, search terms).
    #[default]
    None,
    /// The first letter of each sentence (the default of text areas).
    Sentences,
    /// The first letter of each word (names, titles).
    Words,
    /// Every letter (codes, licence plates).
    Characters,
}

/// What a field holds, for password managers and the browser's autofill. On the web it is the
/// field's `autocomplete`; a login form whose name field has [`Autofill::Username`] and whose
/// password field is a [`password_input`](crate::widgets::password_input) can be filled by the
/// browser's password manager. Other platforms ignore it for now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Autofill {
    Username,
    Email,
    /// The password of an existing account (the default of `password_input`).
    CurrentPassword,
    /// A password being chosen: password managers offer to generate one.
    NewPassword,
    /// A code sent by text message or e-mail.
    OneTimeCode,
    Name,
    GivenName,
    FamilyName,
    Phone,
    Organization,
    StreetAddress,
    PostalCode,
    City,
    Country,
    /// Any other token of HTML's `autocomplete` attribute.
    Other(&'static str),
}

impl Autofill {
    /// The token of HTML's `autocomplete` attribute.
    pub fn token(self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::Email => "email",
            Self::CurrentPassword => "current-password",
            Self::NewPassword => "new-password",
            Self::OneTimeCode => "one-time-code",
            Self::Name => "name",
            Self::GivenName => "given-name",
            Self::FamilyName => "family-name",
            Self::Phone => "tel",
            Self::Organization => "organization",
            Self::StreetAddress => "street-address",
            Self::PostalCode => "postal-code",
            Self::City => "address-level2",
            Self::Country => "country-name",
            Self::Other(token) => token,
        }
    }
}

/// The keyboard a focused field asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Keyboard {
    pub kind: InputKind,
    /// Several lines: Enter is a newline, not "done".
    pub multiline: bool,
    /// A password: no suggestions, no learning, no composing.
    pub password: bool,
    pub capitalize: Capitalize,
    /// Whether the keyboard may correct and suggest words.
    pub autocorrect: bool,
    /// Whether the keyboard may learn from what is typed.
    pub learning: bool,
    /// What is typed is code: nothing but the keys that are pressed.
    pub code: bool,
    /// A custom view's, which has no text field the keyboard could edit (see
    /// [`set_custom_input`]).
    pub custom: bool,
}

/// What a window's input method should be told; the host applies it after each event.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Request {
    /// A text field gained (`true`) or lost the focus: the input method is on only while one has
    /// it, so keys in a list or on a button aren't composed.
    pub allowed: Option<bool>,
    /// Where the caret or the composed word is, in logical window coordinates: the candidate
    /// window opens below it.
    pub area: Option<Rect>,
    /// The keyboard the focused field asks for.
    pub keyboard: Option<Keyboard>,
    /// The field's font size, for a host that mirrors the field (the web).
    pub font_size: Option<f32>,
}

impl Request {
    /// Takes what `newer` says, keeping the rest.
    fn update(&mut self, newer: Request) {
        self.allowed = newer.allowed.or(self.allowed);
        self.area = newer.area.or(self.area);
        self.keyboard = newer.keyboard.or(self.keyboard);
        self.font_size = newer.font_size.or(self.font_size);
    }
}

thread_local! {
    static REQUESTS: RefCell<Vec<(WinId, Request)>> = const { RefCell::new(Vec::new()) };
}

fn request(win: WinId, f: impl FnOnce(&mut Request)) {
    REQUESTS.with(|r| {
        let mut all = r.borrow_mut();
        let at = match all.iter().position(|(w, _)| *w == win) {
            Some(i) => i,
            None => {
                all.push((win, Request::default()));
                all.len() - 1
            }
        };
        f(&mut all[at].1);
        #[cfg(feature = "testing")]
        LAST_REQUEST.with(|l| l.borrow_mut().update(all[at].1));
    });
    crate::frames::request_frame();
}

/// The requests since the last call, by window (hosts).
#[cfg_attr(feature = "testing", allow(dead_code))]
pub(crate) fn take_requests() -> Vec<(WinId, Request)> {
    REQUESTS.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

/// Keeps a request a host couldn't apply yet (its window isn't open); newer ones win.
#[cfg_attr(
    any(feature = "testing", target_os = "android", target_arch = "wasm32"),
    allow(dead_code)
)]
pub(crate) fn put_back(win: WinId, old: Request) {
    REQUESTS.with(|r| {
        let mut all = r.borrow_mut();
        match all.iter_mut().find(|(w, _)| *w == win) {
            Some((_, new)) => {
                let mut merged = old;
                merged.update(*new);
                *new = merged;
            }
            None => all.push((win, old)),
        }
    });
}

/// Where the focused field's caret, or the word being composed, is (logical window
/// coordinates), with the field's font size.
pub(crate) fn set_area(win: WinId, area: Rect, font_size: f32) {
    request(win, |r| {
        r.area = Some(area);
        r.font_size = Some(font_size);
    });
}

/// For a custom view that takes typed text (a terminal, a code view): switches the input
/// method on when it gains the focus and off when it loses it. Call it from the node's `focus`
/// handler, and set its `text` and `preedit` handlers (see
/// [`Tree::handlers_mut`](crate::low_level::Tree::handlers_mut)) to receive what is composed.
///
/// The on-screen keyboard it asks for neither capitalizes nor corrects, and Enter is a key
/// like any other. On Android the view has no text the keyboard could edit: what is typed
/// arrives at the `text` handler (a word being composed at `preedit`), and Enter, Backspace and
/// Delete as keys, however the keyboard does them. The keyboard is asked not to learn from what
/// is typed.
pub fn set_custom_input(win: WinId, active: bool) {
    set_active(
        Some(win),
        active,
        Keyboard {
            multiline: true,
            custom: true,
            ..Keyboard::default()
        },
    );
}

/// Where the caret of a custom view is, in logical window coordinates, so the input method's
/// candidate window opens next to it. See [`set_custom_input`].
pub fn set_custom_caret(win: WinId, area: Rect, font_size: f32) {
    set_area(win, area, font_size);
}

/// A text field in `win` gained (`true`) or lost focus: the on-screen keyboard comes up (the
/// kind `keyboard` describes) or goes away, and the input method is switched on or off.
pub(crate) fn set_active(win: Option<WinId>, active: bool, keyboard: Keyboard) {
    #[cfg(feature = "testing")]
    LAST_ACTIVE.with(|a| a.set(Some(active)));
    let keyboard = if active {
        keyboard
    } else {
        Keyboard::default()
    };
    if let Some(win) = win {
        request(win, |r| {
            r.allowed = Some(active);
            r.keyboard = Some(keyboard);
        });
    }
    // Android's host starts the keyboard's session for the focused field (or ends it).
    #[cfg(target_os = "android")]
    crate::android::set_ime_active(active.then_some(keyboard));
}

/// Gives the on-screen keyboard the text before the caret of the focused field, as context for
/// predictions and autocorrect. No host needs it any more (Android's keyboard sees the whole
/// field); the tests look at it.
pub(crate) fn set_context(before_caret: &str) {
    #[cfg(feature = "testing")]
    LAST_CONTEXT.with(|c| *c.borrow_mut() = Some(before_caret.to_owned()));
    let _ = before_caret;
}

/// The field committed the word the keyboard was composing (a button was tapped while typing):
/// the keyboard starts over, with `before_caret` as its context, so it doesn't compose that word
/// again. Only Android's keyboard keeps such a state; elsewhere this does nothing.
pub(crate) fn restart(before_caret: &str) {
    #[cfg(feature = "testing")]
    RESTARTS.with(|r| r.set(r.get() + 1));
    #[cfg(target_os = "android")]
    crate::android::restart_ime();
    let _ = before_caret;
}

#[cfg(feature = "testing")]
thread_local! {
    static RESTARTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static LAST_ACTIVE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    static LAST_CONTEXT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static LAST_REQUEST: std::cell::RefCell<Request> = const { std::cell::RefCell::new(Request {
        allowed: None,
        area: None,
        keyboard: None,
        font_size: None,
    }) };
}

/// What the input method was last told: on or off, the caret area (logical window coordinates)
/// and whether a password is typed (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn last_request() -> (Option<bool>, Option<Rect>, Option<bool>) {
    LAST_REQUEST.with(|l| {
        let l = l.borrow();
        (l.allowed, l.area, l.keyboard.map(|k| k.password))
    })
}

/// The keyboard the last focused field asked for: its kind, capitalization, and whether it
/// corrects words (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn last_keyboard() -> Option<(InputKind, Capitalize, bool)> {
    LAST_REQUEST.with(|l| {
        l.borrow()
            .keyboard
            .map(|k| (k.kind, k.capitalize, k.autocorrect))
    })
}

/// The keyboard the text field `id` asks for where its caret is now: capitalization, and whether
/// it corrects words (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn keyboard_at_caret(id: taffy::NodeId) -> Option<(Capitalize, bool)> {
    let (_, bridge) = crate::input::text_bridge(id)?;
    let k = (bridge.keyboard)();
    Some((k.capitalize, k.autocorrect))
}

/// Whether the keyboard the last focused field asked for may learn from what is typed (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn last_learning() -> Option<bool> {
    LAST_REQUEST.with(|l| l.borrow().keyboard.map(|k| k.learning))
}

/// The last text-before-the-caret handed to the keyboard (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn last_context() -> Option<String> {
    LAST_CONTEXT.with(|c| c.borrow().clone())
}

/// Whether the last request to the on-screen keyboard was to show (`true`) or hide it (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn last_active() -> Option<bool> {
    LAST_ACTIVE.with(|a| a.get())
}

/// How often the keyboard was asked to start over (tests).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn restarts() -> usize {
    RESTARTS.with(|r| r.get())
}
