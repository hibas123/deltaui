//! Runtime permissions: check, request, and react to the answer.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! use deltaui::permission::{self, Permission};
//!
//! // Shows "GRANT" while it is missing; the signal follows the answer and coming back from the
//! // system settings.
//! let phone = permission::granted_signal(Permission::PhoneState);
//! button("Allow").on_click(move || permission::request(Permission::PhoneState, |ok| {
//!     println!("granted: {ok}");
//! }));
//! # }; }
//! ```
//!
//! The manifest needs the `<uses-permission>` entry of every permission you ask for. The
//! answer reaches the app through the system dialog (a callback) and, when the user changes it
//! later in the system settings, when the app comes back to the foreground (the signals of
//! [`granted_signal`] are read again). Where there is nothing to ask (the desktop, the browser)
//! every permission counts as granted.
//!
//! A permission the user denied twice (or with "don't ask again") shows no dialog any more: send
//! them to [`open_app_settings`].

use std::cell::{Cell, RefCell};

use deltaui_reactive::{Effect, Signal, create_root, signal};

/// A permission an app can ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Permission {
    /// `READ_CALENDAR`.
    Calendar,
    /// `READ_PHONE_STATE` (the SIMs' signal and network).
    PhoneState,
    /// `ACCESS_FINE_LOCATION`.
    Location,
    /// `READ_CONTACTS`.
    Contacts,
    /// `CAMERA`.
    Camera,
    /// `RECORD_AUDIO`.
    Microphone,
    /// `POST_NOTIFICATIONS` (Android 13+; granted before).
    PostNotifications,
    /// Any other runtime permission, by its Android name (`android.permission.…`).
    Custom(&'static str),
}

impl Permission {
    /// The Android name of the permission.
    pub fn android_name(self) -> &'static str {
        match self {
            Permission::Calendar => "android.permission.READ_CALENDAR",
            Permission::PhoneState => "android.permission.READ_PHONE_STATE",
            Permission::Location => "android.permission.ACCESS_FINE_LOCATION",
            Permission::Contacts => "android.permission.READ_CONTACTS",
            Permission::Camera => "android.permission.CAMERA",
            Permission::Microphone => "android.permission.RECORD_AUDIO",
            Permission::PostNotifications => "android.permission.POST_NOTIFICATIONS",
            Permission::Custom(name) => name,
        }
    }

    fn key(self) -> String {
        self.android_name().to_owned()
    }
}

type Answer = Box<dyn FnOnce(bool)>;

thread_local! {
    static PENDING: RefCell<Vec<(Permission, Answer)>> = const { RefCell::new(Vec::new()) };
    static SIGNALS: RefCell<Vec<(Permission, Signal<bool>)>> = const { RefCell::new(Vec::new()) };
    static HOOKED: Cell<bool> = const { Cell::new(false) };
}

/// What a failed call into deltaui's Java part says, and where to look.
#[cfg(target_os = "android")]
const JAVA_FAILED: &str = "couldn't call dev.hibas.deltaui.DeltauiPermissions: is deltaui's \
    Java part in the app, and kept by R8 in release builds (crates/deltaui/android/\
    proguard-rules.pro)? The log has the Java exception";

/// Whether `permission` is granted right now. `false` too when it can't be told (see
/// [`try_granted`]).
pub fn granted(permission: Permission) -> bool {
    try_granted(permission).unwrap_or_else(|e| {
        tracing::warn!("{e}");
        false
    })
}

/// Whether `permission` is granted right now, or why that can't be told (on Android: the call
/// into deltaui's Java part failed, as when R8 removed it from a release build).
pub fn try_granted(permission: Permission) -> Result<bool, String> {
    #[cfg(target_os = "android")]
    {
        use crate::android::calls::class;
        class("dev.hibas.deltaui.DeltauiPermissions")
            .call_bool("has", (permission.android_name(),))
            .ok_or_else(|| JAVA_FAILED.to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = permission;
        Ok(true)
    }
}

/// A signal that is `true` while `permission` is granted: it follows the user's answer and
/// coming back from the settings. Call it on the UI thread; it lives with the current component.
pub fn granted_signal(permission: Permission) -> Signal<bool> {
    ensure_hook();
    let state = signal(granted(permission));
    SIGNALS.with_borrow_mut(|s| s.push((permission, state)));
    state
}

/// Asks for `permission` and calls `answer(granted)` once the user decided (right away if it is
/// granted already). When it can't be asked, `answer(false)` comes right away and the reason is
/// logged; [`try_request`] hands the reason over instead.
pub fn request(permission: Permission, answer: impl FnOnce(bool) + 'static) {
    try_request(permission, move |result| {
        answer(result.unwrap_or_else(|e| {
            tracing::warn!("{e}");
            false
        }))
    });
}

/// Like [`request`], but tells a failure apart from a "no": `answer(Err(reason))` (right away)
/// when the system can't be asked (on Android: the call into deltaui's Java part failed, as when
/// R8 removed it from a release build), so the app can show an error instead of waiting.
pub fn try_request(permission: Permission, answer: impl FnOnce(Result<bool, String>) + 'static) {
    match try_granted(permission) {
        Ok(true) => return answer(Ok(true)),
        Ok(false) => {}
        Err(e) => return answer(Err(e)),
    }
    ensure_hook();
    // Waiting before asking (the answer may come at any time after); taken back if asking fails.
    let answer = std::rc::Rc::new(Cell::new(Some(answer)));
    let waiting = answer.clone();
    let owner = deltaui_reactive::Owner::current();
    PENDING.with_borrow_mut(|p| {
        p.push((
            permission,
            Box::new(move |ok| {
                if let Some(answer) = waiting.take() {
                    match owner {
                        Some(o) if o.is_disposed() => {}
                        Some(o) => o.with(|| answer(Ok(ok))),
                        None => answer(Ok(ok)),
                    }
                }
            }),
        ))
    });
    #[cfg(target_os = "android")]
    {
        use crate::android::calls::class;
        let asked = class("dev.hibas.deltaui.DeltauiPermissions")
            .call_void("request", (permission.android_name(),));
        if asked.is_none()
            && let Some(answer) = answer.take()
        {
            answer(Err(JAVA_FAILED.to_string()));
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = answer;
        deliver_all();
    }
}

/// Opens the app's page in the system settings, where a permission that was denied for good can
/// be granted.
pub fn open_app_settings() {
    #[cfg(target_os = "android")]
    {
        crate::android::calls::class("dev.hibas.deltaui.DeltauiPermissions")
            .call_void("openAppSettings", ());
    }
}

/// The system dialog's answer for the permission `name` (called by the Android backend).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn deliver(name: &str, granted_now: bool) {
    let answers: Vec<Answer> = PENDING.with_borrow_mut(|p| {
        let mut out = Vec::new();
        let mut i = 0;
        while i < p.len() {
            if p[i].0.key() == name {
                out.push(p.remove(i).1);
            } else {
                i += 1;
            }
        }
        out
    });
    refresh_signals();
    deltaui_reactive::batch(|| {
        for answer in answers {
            answer(granted_now);
        }
    });
}

/// The app came back (or there is nothing to ask): settle what waits for a settings screen.
#[cfg(not(target_os = "android"))]
fn deliver_all() {
    let pending: Vec<(Permission, Answer)> = PENDING.with_borrow_mut(std::mem::take);
    refresh_signals();
    deltaui_reactive::batch(|| {
        for (permission, answer) in pending {
            answer(granted(permission));
        }
    });
}

fn refresh_signals() {
    // A subscriber can register another permission signal synchronously.
    deltaui_reactive::batch(|| {
        SIGNALS.with_borrow_mut(|signals| {
            signals.retain(|(permission, state)| {
                state.try_set_if_changed(granted(*permission)).is_some()
            });
        });
    });
}

/// Re-reads everything when the app comes back to the foreground: the user may have granted
/// something on the settings screen (the signals follow).
fn ensure_hook() {
    if HOOKED.replace(true) {
        return;
    }
    let (_, owner) = create_root(|| {
        let state = crate::system::app_state();
        let first = Cell::new(true);
        Effect::new(move || {
            let now = state.get();
            if !first.replace(false) && now == crate::system::AppState::Foreground {
                deltaui_reactive::untrack(refresh_signals);
            }
        });
    });
    // The root is never disposed: the hook lives as long as the app.
    let _ = owner;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_the_runtime_permissions() {
        assert_eq!(
            Permission::PhoneState.android_name(),
            "android.permission.READ_PHONE_STATE"
        );
        assert_eq!(Permission::Custom("x.Y").android_name(), "x.Y");
    }

    #[test]
    fn answers_go_to_the_waiting_callbacks_of_that_permission() {
        let owner = deltaui_reactive::Owner::new_root();
        let seen = std::rc::Rc::new(RefCell::new(Vec::<(&str, bool)>::new()));
        PENDING.with_borrow_mut(|p| {
            let s = seen.clone();
            p.push((
                Permission::Camera,
                Box::new(move |ok| s.borrow_mut().push(("camera", ok))),
            ));
            let s = seen.clone();
            p.push((
                Permission::Contacts,
                Box::new(move |ok| s.borrow_mut().push(("contacts", ok))),
            ));
        });
        deliver("android.permission.CAMERA", true);
        assert_eq!(*seen.borrow(), [("camera", true)]);
        deliver("android.permission.CAMERA", false); // nobody waits any more
        assert_eq!(seen.borrow().len(), 1);
        deliver("android.permission.READ_CONTACTS", false);
        assert_eq!(seen.borrow()[1], ("contacts", false));
        owner.dispose();
    }

    #[test]
    fn on_the_desktop_everything_is_granted() {
        #[cfg(not(target_os = "android"))]
        {
            assert!(granted(Permission::Camera));
            let got = std::rc::Rc::new(Cell::new(None));
            let g = got.clone();
            request(Permission::Camera, move |ok| g.set(Some(ok)));
            assert_eq!(got.get(), Some(true));
            assert_eq!(try_granted(Permission::Camera), Ok(true));
            let tried = std::rc::Rc::new(RefCell::new(None));
            let t = tried.clone();
            try_request(Permission::Contacts, move |answer| {
                *t.borrow_mut() = Some(answer)
            });
            assert_eq!(*tried.borrow(), Some(Ok(true)));
        }
    }
}
