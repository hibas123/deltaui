//! Routing: the address of the app as a signal, history (back and forward) and links.
//!
//! In the browser the address is the page's URL (`pushState`, the back button, deep links, or
//! `#/path` with [`set_hash_mode`] for hosting without a server fallback). Elsewhere the same
//! API works on an in-memory history, so the app code is the same everywhere.
//!
//! The address is a [`Location`] signal. An app usually maps it to its own route type:
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! #[derive(Clone, PartialEq)]
//! enum Page { Overview, Users, User(u32), NotFound }
//!
//! impl Route for Page {
//!     fn from_location(location: &Location) -> Self {
//!         match location.segments().as_slice() {
//!             [] => Page::Overview,
//!             ["users"] => Page::Users,
//!             ["users", id] => id.parse().map_or(Page::NotFound, Page::User),
//!             _ => Page::NotFound,
//!         }
//!     }
//!     fn to_url(&self) -> String {
//!         match self {
//!             Page::Overview | Page::NotFound => "/".into(),
//!             Page::Users => "/users".into(),
//!             Page::User(id) => format!("/users/{id}"),
//!         }
//!     }
//! }
//!
//! let router = router::<Page>();
//! column((
//!     router.link(Page::Users, "Users"),
//!     dynamic(move || router.get(), |page| match page {
//!         Page::Users => text("Users"),
//!         _ => text("Overview"),
//!     }),
//! ))
//! # }; }
//! ```

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;

use deltaui_reactive::{Memo, Signal};

use crate::view::Element;

// --- MARK: Location

/// An address inside the app: a path and a query (`/users/7?tab=keys`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    path: String,
    query: Vec<(String, String)>,
}

impl Default for Location {
    fn default() -> Self {
        Location::parse("/")
    }
}

impl Location {
    /// Parses `/path?key=value&other=1` (percent-encoding is decoded; a `#fragment` is
    /// ignored). A path always starts with `/`.
    pub fn parse(url: &str) -> Self {
        let url = url.split('#').next().unwrap_or("");
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        let mut path = decode(path);
        if !path.starts_with('/') {
            path.insert(0, '/');
        }
        let query = query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
                (decode(key), decode(value))
            })
            .collect();
        Location { path, query }
    }

    /// The path, starting with `/`.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The non-empty parts of the path: `/users/7` gives `["users", "7"]`.
    pub fn segments(&self) -> Vec<&str> {
        self.path.split('/').filter(|s| !s.is_empty()).collect()
    }

    /// The first value of the query parameter `key`.
    pub fn query(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// All query parameters in order.
    pub fn query_pairs(&self) -> &[(String, String)] {
        &self.query
    }

    /// This location with the query parameter `key` set to `value`.
    pub fn with_query(mut self, key: &str, value: &str) -> Self {
        match self.query.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value.into(),
            None => self.query.push((key.into(), value.into())),
        }
        self
    }

    /// Matches the path against `pattern` such as `/users/:id`; `:name` parts capture a
    /// segment and `*` as the last part captures the rest (as `*`).
    ///
    /// ```
    /// # use deltaui::router::Location;
    /// let location = Location::parse("/users/7/keys");
    /// let params = location.matches("/users/:id/*").unwrap();
    /// assert_eq!(params["id"], "7");
    /// assert_eq!(params["*"], "keys");
    /// ```
    pub fn matches(&self, pattern: &str) -> Option<BTreeMap<String, String>> {
        let mut params = BTreeMap::new();
        let mut path = self.segments().into_iter();
        let mut pattern = pattern.split('/').filter(|s| !s.is_empty()).peekable();
        while let Some(part) = pattern.next() {
            if part == "*" && pattern.peek().is_none() {
                let rest: Vec<&str> = path.by_ref().collect();
                params.insert("*".into(), rest.join("/"));
                return Some(params);
            }
            let segment = path.next()?;
            match part.strip_prefix(':') {
                Some(name) => {
                    params.insert(name.into(), segment.into());
                }
                None if part == segment => {}
                None => return None,
            }
        }
        path.next().is_none().then_some(params)
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", encode(&self.path, true))?;
        for (i, (key, value)) in self.query.iter().enumerate() {
            let sep = if i == 0 { '?' } else { '&' };
            write!(f, "{sep}{}={}", encode(key, false), encode(value, false))?;
        }
        Ok(())
    }
}

impl From<&str> for Location {
    fn from(url: &str) -> Self {
        Location::parse(url)
    }
}

impl From<String> for Location {
    fn from(url: String) -> Self {
        Location::parse(&url)
    }
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len()
                && hex(bytes[i + 1]).is_some()
                && hex(bytes[i + 2]).is_some() =>
            {
                out.push(hex(bytes[i + 1]).unwrap() * 16 + hex(bytes[i + 2]).unwrap());
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

fn encode(s: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        let plain = b.is_ascii_alphanumeric()
            || matches!(b, b'-' | b'_' | b'.' | b'~')
            || (keep_slash && b == b'/');
        if plain {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// --- MARK: History

struct State {
    location: Signal<Location>,
    /// The history on platforms without a browser; the browser keeps its own on the web.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    stack: Vec<Location>,
    /// How many entries of this app lie before the current one (on the web it travels with
    /// each history entry, so it survives reloads and the browser's buttons).
    index: usize,
    hash_mode: bool,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let state = state.get_or_insert_with(|| {
            let start = platform::initial(false);
            State {
                // The first router user can be a short-lived page or effect.
                location: deltaui_reactive::Owner::new_root().with(|| Signal::new(start.clone())),
                stack: vec![start],
                index: platform::initial_index(),
                hash_mode: false,
            }
        });
        f(state)
    })
}

/// Where the app currently is (reactive).
pub fn location() -> Signal<Location> {
    let signal = with_state(|s| s.location);
    #[cfg(target_arch = "wasm32")]
    platform::listen_once();
    signal
}

/// Goes to `url` (`/users/7?tab=keys`) and adds a history entry, so back returns here.
pub fn push(url: impl Into<Location>) {
    let target = url.into();
    let (signal, hash) = with_state(|s| (s.location, s.hash_mode));
    if signal.with_untracked(|l| *l == target) {
        return;
    }
    let index = with_state(|s| {
        s.stack.truncate(s.index.saturating_add(1));
        s.stack.push(target.clone());
        s.index = s.index.saturating_add(1);
        s.index
    });
    platform::push(&target, hash, false, index);
    signal.set(target);
}

/// Goes to `url` without adding a history entry (a redirect, or a state like a filter).
pub fn replace(url: impl Into<Location>) {
    let target = url.into();
    let (signal, hash) = with_state(|s| (s.location, s.hash_mode));
    let index = with_state(|s| {
        let index = s.index;
        if let Some(entry) = s.stack.get_mut(index) {
            *entry = target.clone();
        }
        index
    });
    platform::push(&target, hash, true, index);
    signal.set_if_changed(target);
}

/// One entry back in the history (the browser's back button). Does nothing at the start.
pub fn back() {
    go(-1);
}

/// One entry forward in the history. Does nothing at the end.
pub fn forward() {
    go(1);
}

fn go(delta: isize) {
    #[cfg(target_arch = "wasm32")]
    platform::go(delta);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (target, signal) = with_state(|s| {
            let next = s.index as isize + delta;
            if next < 0 || next as usize >= s.stack.len() {
                return (None, s.location);
            }
            s.index = next as usize;
            (Some(s.stack[s.index].clone()), s.location)
        });
        if let Some(target) = target {
            signal.set_if_changed(target);
        }
    }
}

/// Whether [`back`] stays in the app: there is an earlier entry of this app in the history. On
/// the web a page opened from a link or a bookmark has none, even when the browser's back
/// button would go to another site.
pub fn can_go_back() -> bool {
    #[cfg(target_arch = "wasm32")]
    platform::listen_once();
    with_state(|s| s.index > 0)
}

/// Goes back when that stays in the app, else replaces the current entry with `fallback`: a
/// detail page's back arrow, which leads to its list when the page was opened directly.
pub fn back_or(fallback: impl Into<Location>) {
    if can_go_back() {
        back();
    } else {
        replace(fallback);
    }
}

/// Uses `#/path` instead of `/path` in the browser's address bar, which works with hosting that
/// serves one file only. Call it before the first use of the router. No effect off the web.
pub fn set_hash_mode(enabled: bool) {
    let start = platform::initial(enabled);
    let location = with_state(|s| {
        s.hash_mode = enabled;
        s.stack = vec![start.clone()];
        s.index = platform::initial_index();
        s.location
    });
    // Subscribers can synchronously navigate again.
    location.set_if_changed(start);
}

/// Leaves the app for `url` in the same tab: a full page load in the browser (an OIDC login
/// redirect), the default browser elsewhere. Use [`push`] for pages of the app and
/// [`open_url`](crate::open_url) for a new tab.
pub fn navigate(url: &str) {
    platform::navigate(url);
}

// --- MARK: Typed routes

/// An app's pages: how an address maps to a page and back.
pub trait Route: Clone + PartialEq + 'static {
    /// The page for an address. Make it total: unknown addresses map to a "not found" page.
    fn from_location(location: &Location) -> Self;

    /// The address of a page.
    fn to_url(&self) -> String;
}

/// The current page of type `R`; see [`router`].
pub struct Router<R: Route> {
    current: Memo<R>,
}

impl<R: Route> Clone for Router<R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R: Route> Copy for Router<R> {}

/// The router for the page type `R`, following [`location()`].
pub fn router<R: Route>() -> Router<R> {
    let location = location();
    Router {
        current: Memo::new(move || location.with(R::from_location)),
    }
}

impl<R: Route> Router<R> {
    /// The current page (reactive).
    pub fn get(&self) -> R {
        self.current.get()
    }

    /// Reads the current page without a copy (reactive).
    pub fn with<T>(&self, f: impl FnOnce(&R) -> T) -> T {
        self.current.with(f)
    }

    /// Whether `route` is the current page (reactive); for highlighting navigation items.
    pub fn is_active(&self, route: &R) -> bool {
        self.current.with(|current| current == route)
    }

    /// Goes to `route` and adds a history entry.
    pub fn push(&self, route: &R) {
        push(route.to_url());
    }

    /// Goes to `route` without a history entry.
    pub fn replace(&self, route: &R) {
        replace(route.to_url());
    }

    /// Back when that stays in the app, else to `fallback`; see [`back_or`].
    pub fn back_or(&self, fallback: &R) {
        back_or(fallback.to_url());
    }

    /// A link to `route`: like [`link`](crate::link) but it navigates inside the app.
    pub fn link(&self, route: R, label: impl crate::IntoText + 'static) -> Element {
        link_to(route.to_url(), label)
    }
}

/// A link to the address `url` inside the app: like [`link`](crate::link), but it calls
/// [`push`].
pub fn link_to(url: impl Into<String>, label: impl crate::IntoText + 'static) -> Element {
    let url = url.into();
    crate::view::View::build(crate::link(label, move || push(url.as_str())))
}

// --- MARK: Platform

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use super::Location;

    pub fn initial(_: bool) -> Location {
        Location::parse("/")
    }

    pub fn initial_index() -> usize {
        0
    }

    pub fn push(_: &Location, _: bool, _: bool, _: usize) {}

    pub fn navigate(url: &str) {
        crate::open_url(url);
    }
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use std::cell::Cell;

    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;

    use super::{Location, with_state};

    fn history() -> Option<web_sys::History> {
        web_sys::window()?.history().ok()
    }

    /// The page's address as an app address.
    fn read(hash: bool) -> Location {
        let Some(window) = web_sys::window() else {
            return Location::parse("/");
        };
        let location = window.location();
        if hash {
            let fragment = location.hash().unwrap_or_default();
            Location::parse(fragment.trim_start_matches('#'))
        } else {
            let path = location.pathname().unwrap_or_default();
            let search = location.search().unwrap_or_default();
            Location::parse(&format!("{path}{search}"))
        }
    }

    pub fn initial(hash: bool) -> Location {
        read(hash)
    }

    /// The index stored with the current entry (after a reload), else 0, stored now.
    pub fn initial_index() -> usize {
        let Some(history) = history() else {
            return 0;
        };
        match history.state().ok().and_then(|s| s.as_f64()) {
            Some(n) if n >= 0.0 => n as usize,
            _ => {
                let _ = history.replace_state(&wasm_bindgen::JsValue::from(0), "");
                0
            }
        }
    }

    pub fn push(target: &Location, hash: bool, replace: bool, index: usize) {
        let Some(history) = history() else {
            return;
        };
        let url = if hash {
            format!("#{target}")
        } else {
            target.to_string()
        };
        let state = wasm_bindgen::JsValue::from(index as f64);
        let _ = if replace {
            history.replace_state_with_url(&state, "", Some(&url))
        } else {
            history.push_state_with_url(&state, "", Some(&url))
        };
    }

    pub fn go(delta: isize) {
        if let Some(history) = history() {
            let _ = history.go_with_delta(delta as i32);
        }
    }

    pub fn navigate(url: &str) {
        if let Some(window) = web_sys::window() {
            let _ = window.location().assign(url);
        }
    }

    /// The back and forward buttons (and `history.go`) change the page's address: follow them.
    pub fn listen_once() {
        thread_local! {
            static LISTENING: Cell<bool> = const { Cell::new(false) };
        }
        let Some(window) = web_sys::window() else {
            return;
        };
        if LISTENING.with(|l| l.replace(true)) {
            return;
        }
        let closure = Closure::<dyn FnMut()>::new(|| {
            let (signal, hash) = with_state(|s| (s.location, s.hash_mode));
            signal.set_if_changed(read(hash));
        });
        // The entry the browser went to says how deep it is; one typed into the address bar
        // (a new hash) has no index yet and lies one past the last.
        let popstate = Closure::<dyn FnMut()>::new(|| {
            let state = history().and_then(|h| h.state().ok());
            let index = with_state(|s| {
                s.index = match state.as_ref().and_then(|s| s.as_f64()) {
                    Some(n) if n >= 0.0 => n as usize,
                    _ => s.index.saturating_add(1),
                };
                s.index
            });
            if state.as_ref().is_none_or(|s| s.as_f64().is_none())
                && let Some(history) = history()
            {
                let _ = history.replace_state(&wasm_bindgen::JsValue::from(index as f64), "");
            }
        });
        let target: &web_sys::EventTarget = window.as_ref();
        let _ =
            target.add_event_listener_with_callback("popstate", popstate.as_ref().unchecked_ref());
        popstate.forget();
        let _ =
            target.add_event_listener_with_callback("popstate", closure.as_ref().unchecked_ref());
        let _ =
            target.add_event_listener_with_callback("hashchange", closure.as_ref().unchecked_ref());
        closure.forget();
    }
}
