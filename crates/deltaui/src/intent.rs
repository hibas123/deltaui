//! Activity events for apps that are the user's home screen (or otherwise care about how they
//! are started and left): a new intent reached the running activity, Home was pressed, the user
//! is leaving.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # #[derive(Clone, PartialEq)] enum Page { Home }
//! # fn main() { let _ = {
//! # let page = signal(Page::Home);
//! # let drawer_open = signal(false);
//! on_home_pressed(move || {
//!     page.set(Page::Home);   // back to the start page, as Home does on any launcher
//!     drawer_open.set(false);
//! });
//! # }; }
//! ```
//!
//! With `launchMode="singleTask"` pressing Home while the app is already running reaches the
//! activity as a new intent with `CATEGORY_HOME`. [`on_resume`](crate::on_resume) also fires when
//! the user comes back from another app, where the page should stay as it was; the events here
//! tell the cases apart. Only Android delivers anything; elsewhere the handlers never run.

use std::cell::RefCell;
use std::rc::Rc;

use deltaui_reactive::{Owner, batch, on_cleanup};

/// What the activity was started or brought to the front with (`Intent`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntentInfo {
    /// The intent's action, for example `android.intent.action.MAIN`.
    pub action: Option<String>,
    /// The intent's categories, for example `android.intent.category.HOME`.
    pub categories: Vec<String>,
    /// Extras that are strings, numbers or booleans, as text.
    pub extras: Vec<(String, String)>,
}

impl IntentInfo {
    /// The intent has `category`.
    pub fn has_category(&self, category: &str) -> bool {
        self.categories.iter().any(|c| c == category)
    }

    /// The Home button (or gesture) brought the activity to the front.
    pub fn is_home(&self) -> bool {
        self.has_category("android.intent.category.HOME")
    }

    /// The text of the extra `key`.
    pub fn extra(&self, key: &str) -> Option<&str> {
        self.extras
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

type NewIntentHandler = Rc<RefCell<dyn FnMut(&IntentInfo)>>;
type LeaveHandler = Rc<RefCell<dyn FnMut()>>;

thread_local! {
    static NEW_INTENT: RefCell<Vec<NewIntentHandler>> = const { RefCell::new(Vec::new()) };
    static LEAVE: RefCell<Vec<LeaveHandler>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` whenever the running activity receives a new intent (`onNewIntent`): Home pressed
/// while the app is open, a notification or shortcut that points at it. Call it while building
/// the app; the handler is removed together with the component that registered it.
pub fn on_new_intent(f: impl FnMut(&IntentInfo) + 'static) {
    let handler = with_owner(f);
    let registered = handler.clone();
    NEW_INTENT.with(|h| h.borrow_mut().push(handler));
    on_cleanup(move || NEW_INTENT.with(|h| h.borrow_mut().retain(|x| !Rc::ptr_eq(x, &registered))));
}

/// Runs `f` when the user pressed Home while the app was already running (a new intent with
/// `CATEGORY_HOME`). A launcher goes back to its start page here.
pub fn on_home_pressed(mut f: impl FnMut() + 'static) {
    on_new_intent(move |intent| {
        if intent.is_home() {
            f();
        }
    });
}

/// Runs `f` when the user leaves the app by their own choice (`onUserLeaveHint`: Home, recents),
/// not when another activity takes over by itself.
pub fn on_user_leave_hint(f: impl FnMut() + 'static) {
    let mut f = f;
    let owner = Owner::current();
    let handler: LeaveHandler = Rc::new(RefCell::new(move || match owner {
        Some(owner) if !owner.is_disposed() => deltaui_reactive::run_handler(owner, &mut f),
        Some(_) => (),
        None => f(),
    }));
    let registered = handler.clone();
    LEAVE.with(|h| h.borrow_mut().push(handler));
    on_cleanup(move || LEAVE.with(|h| h.borrow_mut().retain(|x| !Rc::ptr_eq(x, &registered))));
}

fn with_owner(f: impl FnMut(&IntentInfo) + 'static) -> NewIntentHandler {
    let owner = Owner::current();
    let mut f = f;
    Rc::new(RefCell::new(move |intent: &IntentInfo| match owner {
        Some(owner) if !owner.is_disposed() => deltaui_reactive::run_handler(owner, || f(intent)),
        Some(_) => (),
        None => f(intent),
    }))
}

/// Delivers a new intent (called by the Android backend).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn deliver_new_intent(intent: IntentInfo) {
    let handlers: Vec<NewIntentHandler> = NEW_INTENT.with(|h| h.borrow().clone());
    batch(|| {
        for handler in handlers {
            (handler.borrow_mut())(&intent);
        }
    });
}

/// Delivers "the user is leaving" (called by the Android backend).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn deliver_user_leave_hint() {
    let handlers: Vec<LeaveHandler> = LEAVE.with(|h| h.borrow().clone());
    batch(|| {
        for handler in handlers {
            (handler.borrow_mut())();
        }
    });
}

/// Builds an [`IntentInfo`] from what the activity reports: the action, the categories and the
/// extras, the last two with one entry per line (`key=value` for extras).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn parse(action: &str, categories: &str, extras: &str) -> IntentInfo {
    IntentInfo {
        action: (!action.is_empty()).then(|| action.to_owned()),
        categories: categories
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect(),
        extras: extras
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn home_pressed_only_reacts_to_the_home_category() {
        let owner = Owner::new_root();
        let (homes, intents) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let (h, i) = (homes.clone(), intents.clone());
        owner.with(|| {
            on_home_pressed(move || h.set(h.get() + 1));
            on_new_intent(move |_| i.set(i.get() + 1));
        });

        deliver_new_intent(parse(
            "android.intent.action.MAIN",
            "android.intent.category.HOME\nandroid.intent.category.DEFAULT\n",
            "",
        ));
        deliver_new_intent(parse("android.intent.action.VIEW", "", "page=notes\n"));
        assert_eq!((homes.get(), intents.get()), (1, 2));

        // Handlers go away with their component.
        owner.dispose();
        deliver_new_intent(parse("", "android.intent.category.HOME\n", ""));
        assert_eq!((homes.get(), intents.get()), (1, 2));
    }

    #[test]
    fn parses_what_the_activity_reports() {
        let intent = parse("a.B", "c.One\nc.Two\n", "page=notes\nflag=true\nbroken\n");
        assert_eq!(intent.action.as_deref(), Some("a.B"));
        assert!(intent.has_category("c.Two"));
        assert_eq!(intent.extra("page"), Some("notes"));
        assert_eq!(intent.extra("flag"), Some("true"));
        assert_eq!(intent.extras.len(), 2);
        assert_eq!(parse("", "", "").action, None);
    }

    #[test]
    fn user_leave_hint_reaches_handlers() {
        let owner = Owner::new_root();
        let n = Rc::new(Cell::new(0));
        let c = n.clone();
        owner.with(|| on_user_leave_hint(move || c.set(c.get() + 1)));
        deliver_user_leave_hint();
        assert_eq!(n.get(), 1);
        owner.dispose();
        deliver_user_leave_hint();
        assert_eq!(n.get(), 1);
    }
}
