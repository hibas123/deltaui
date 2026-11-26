//! System notifications: Android, the Linux desktop (the freedesktop notification service) and
//! the web (the Notification API). Windows and macOS return
//! [`Error::Unsupported`](crate::Error::Unsupported) for now.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! spawn_local(async {
//!     if request_notification_permission().await {
//!         notify(Notification::new("Download finished").body("report.pdf is ready"));
//!     }
//! });
//! # }; }
//! ```
//!
//! On Android 13 and later the person has to allow notifications first (the manifest needs
//! `<uses-permission android:name="android.permission.POST_NOTIFICATIONS"/>`). Tapping a
//! notification brings the app back. Browsers ask too, and only while the person is doing
//! something on the page (call [`request_notification_permission`] from a click). On Linux no
//! permission is needed; notifications are allowed when a notification service runs.

/// A notification.
#[derive(Clone, Debug)]
#[cfg_attr(
    not(any(
        target_os = "android",
        all(
            unix,
            not(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "android",
                target_arch = "wasm32"
            ))
        ),
        target_arch = "wasm32"
    )),
    allow(dead_code)
)]
pub struct Notification {
    id: i32,
    title: String,
    body: String,
}

impl Notification {
    /// A notification with a title. Notifications with the same [`id`](Self::id) replace each
    /// other.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: 0,
            title: title.into(),
            body: String::new(),
        }
    }

    /// The text under the title.
    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self
    }

    /// Identifies the notification, to replace or [cancel](cancel_notification) it later.
    pub fn id(mut self, id: i32) -> Self {
        self.id = id;
        self
    }
}

/// Whether the app may show notifications right now (`false` where the platform has none).
#[cfg_attr(
    not(any(
        target_os = "android",
        target_arch = "wasm32",
        all(unix, not(any(target_os = "macos", target_os = "ios")))
    )),
    allow(clippy::needless_bool)
)]
pub fn notifications_allowed() -> bool {
    if CAPTURED.with_borrow(Option::is_some) {
        return true;
    }
    #[cfg(target_os = "android")]
    return crate::android::notifications_allowed().unwrap_or(false);
    #[cfg(all(
        unix,
        not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "android",
            target_arch = "wasm32"
        ))
    ))]
    return linux::available();
    #[cfg(target_arch = "wasm32")]
    return web::permission() == web_sys::NotificationPermission::Granted;
    #[cfg(not(any(
        target_os = "android",
        all(
            unix,
            not(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "android",
                target_arch = "wasm32"
            ))
        ),
        target_arch = "wasm32"
    )))]
    false
}

/// Asks the person for the permission to show notifications (a system prompt on Android 13 and
/// later) and tells whether it is granted. Returns right away if it is already decided.
pub async fn request_notification_permission() -> bool {
    #[cfg(target_os = "android")]
    {
        if notifications_allowed() {
            return true;
        }
        crate::android::ask_notifications().await
    }
    #[cfg(target_arch = "wasm32")]
    return web::request().await;
    #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
    notifications_allowed()
}

/// Shows `notification`. Fails with [`Error::PermissionDenied`](crate::Error::PermissionDenied)
/// without the permission (see [`request_notification_permission`]) and with
/// [`Error::Unsupported`](crate::Error::Unsupported) where the platform has no notifications.
pub fn notify(notification: Notification) -> Result<(), crate::Error> {
    // In a test harness nothing reaches the system.
    let captured = CAPTURED.with_borrow_mut(|c| {
        c.as_mut().map(|shown| {
            shown.retain(|(id, _, _)| *id != notification.id);
            shown.push((
                notification.id,
                notification.title.clone(),
                notification.body.clone(),
            ));
        })
    });
    if captured.is_some() {
        return Ok(());
    }
    #[cfg(target_os = "android")]
    {
        if !notifications_allowed() {
            return Err(crate::Error::PermissionDenied);
        }
        if crate::android::notify(notification.id, &notification.title, &notification.body) {
            Ok(())
        } else {
            Err(crate::Error::Platform(
                "the notification was not posted".into(),
            ))
        }
    }
    #[cfg(all(
        unix,
        not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "android",
            target_arch = "wasm32"
        ))
    ))]
    {
        if !linux::available() {
            return Err(crate::Error::Unsupported);
        }
        linux::send(linux::Request::Show(notification));
        Ok(())
    }
    #[cfg(target_arch = "wasm32")]
    {
        if !notifications_allowed() {
            return Err(crate::Error::PermissionDenied);
        }
        web::show(&notification)
    }
    #[cfg(not(any(
        target_os = "android",
        all(
            unix,
            not(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "android",
                target_arch = "wasm32"
            ))
        ),
        target_arch = "wasm32"
    )))]
    {
        let _ = notification;
        Err(crate::Error::Unsupported)
    }
}

/// Removes the notification with `id`.
pub fn cancel_notification(id: i32) {
    if CAPTURED
        .with_borrow_mut(|c| c.as_mut().map(|shown| shown.retain(|(i, _, _)| *i != id)))
        .is_some()
    {
        return;
    }
    #[cfg(target_os = "android")]
    crate::android::cancel_notification(id);
    #[cfg(all(
        unix,
        not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "android",
            target_arch = "wasm32"
        ))
    ))]
    if linux::available() {
        linux::send(linux::Request::Close(id));
    }
    #[cfg(target_arch = "wasm32")]
    web::close(id);
    #[cfg(not(any(
        target_os = "android",
        all(
            unix,
            not(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "android",
                target_arch = "wasm32"
            ))
        ),
        target_arch = "wasm32"
    )))]
    let _ = id;
}

thread_local! {
    /// In a test harness: the notifications shown (id, title, body) instead of the system's.
    static CAPTURED: std::cell::RefCell<Option<Vec<(i32, String, String)>>> =
        const { std::cell::RefCell::new(None) };
}

/// Keeps notifications inside the app from now on (the test harness).
#[cfg(feature = "testing")]
pub(crate) fn capture() {
    CAPTURED.with_borrow_mut(|c| {
        c.get_or_insert_with(Vec::new);
    });
}

/// The notifications shown so far while captured.
#[cfg(feature = "testing")]
pub(crate) fn captured() -> Vec<(i32, String, String)> {
    CAPTURED.with_borrow(|c| c.clone().unwrap_or_default())
}

static APP_NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The name notifications are sent under (the main window's title).
pub(crate) fn set_app_name(name: &str) {
    let _ = APP_NAME.set(name.to_string());
}

/// The freedesktop notification service (`org.freedesktop.Notifications`), on a thread of its
/// own: the D-Bus calls never wait on the UI thread.
#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "android",
        target_arch = "wasm32"
    ))
))]
mod linux {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    use std::sync::mpsc::{Sender, channel};

    use super::Notification;

    pub(super) enum Request {
        Show(Notification),
        Close(i32),
    }

    const SERVICE: &str = "org.freedesktop.Notifications";

    fn proxy(conn: &zbus::blocking::Connection) -> zbus::Result<zbus::blocking::Proxy<'_>> {
        zbus::blocking::Proxy::new(conn, SERVICE, "/org/freedesktop/Notifications", SERVICE)
    }

    /// Whether a notification service runs (asked once).
    pub(super) fn available() -> bool {
        static AVAILABLE: OnceLock<bool> = OnceLock::new();
        *AVAILABLE.get_or_init(|| {
            let ask = || -> zbus::Result<bool> {
                let conn = zbus::blocking::Connection::session()?;
                let dbus = zbus::blocking::fdo::DBusProxy::new(&conn)?;
                // Running, or started on demand by the bus.
                Ok(dbus.name_has_owner(SERVICE.try_into()?)?
                    || dbus
                        .list_activatable_names()?
                        .iter()
                        .any(|n| n.as_str() == SERVICE))
            };
            ask().unwrap_or(false)
        })
    }

    pub(super) fn send(request: Request) {
        static TX: OnceLock<Option<std::sync::Mutex<Sender<Request>>>> = OnceLock::new();
        let tx = TX.get_or_init(|| {
            let (tx, rx) = channel::<Request>();
            std::thread::Builder::new()
                .name("deltaui-notify".into())
                .spawn(move || {
                    if let Err(e) = serve(rx) {
                        tracing::warn!("notifications: {e}");
                    }
                })
                .ok()?;
            Some(std::sync::Mutex::new(tx))
        });
        if let Some(tx) = tx
            && let Ok(tx) = tx.lock()
        {
            let _ = tx.send(request);
        }
    }

    fn serve(rx: std::sync::mpsc::Receiver<Request>) -> zbus::Result<()> {
        let conn = zbus::blocking::Connection::session()?;
        let proxy = proxy(&conn)?;
        let app = super::APP_NAME.get().cloned().unwrap_or_default();
        // The app's ids to the service's, to replace and close them.
        let mut ids: HashMap<i32, u32> = HashMap::new();
        for request in rx {
            match request {
                Request::Show(n) => {
                    let replaces = ids.get(&n.id).copied().unwrap_or(0);
                    let hints: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
                    let result: zbus::Result<u32> = proxy.call(
                        "Notify",
                        &(
                            app.as_str(),
                            replaces,
                            "",
                            n.title.as_str(),
                            n.body.as_str(),
                            Vec::<&str>::new(),
                            hints,
                            -1i32,
                        ),
                    );
                    match result {
                        Ok(id) => {
                            ids.insert(n.id, id);
                        }
                        Err(e) => tracing::warn!("notification not shown: {e}"),
                    }
                }
                Request::Close(id) => {
                    if let Some(server) = ids.remove(&id) {
                        let _: zbus::Result<()> = proxy.call("CloseNotification", &(server,));
                    }
                }
            }
        }
        Ok(())
    }
}

/// The browser's Notification API.
#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use wasm_bindgen::JsCast;
    use web_sys::{Notification as WebNotification, NotificationOptions, NotificationPermission};

    use super::Notification;

    thread_local! {
        /// Shown notifications by the app's id, to replace and close them.
        static SHOWN: RefCell<HashMap<i32, WebNotification>> = RefCell::default();
    }

    /// Whether the browser has notifications at all (not in every context, e.g. some webviews).
    fn supported() -> bool {
        js_sys::Reflect::has(&js_sys::global(), &"Notification".into()).unwrap_or(false)
    }

    pub(super) fn permission() -> NotificationPermission {
        if supported() {
            WebNotification::permission()
        } else {
            NotificationPermission::Denied
        }
    }

    pub(super) async fn request() -> bool {
        if !supported() {
            return false;
        }
        if permission() == NotificationPermission::Granted {
            return true;
        }
        let Ok(promise) = WebNotification::request_permission() else {
            return false;
        };
        match wasm_bindgen_futures::JsFuture::from(promise).await {
            Ok(v) => v.as_string().as_deref() == Some("granted"),
            Err(_) => false,
        }
    }

    pub(super) fn show(n: &Notification) -> Result<(), crate::Error> {
        let options = NotificationOptions::new();
        options.set_body(&n.body);
        // The same tag replaces the shown one.
        options.set_tag(&format!("deltaui-{}", n.id));
        let shown = WebNotification::new_with_options(&n.title, &options).map_err(|e| {
            crate::Error::Platform(
                e.dyn_ref::<js_sys::Error>()
                    .map(|e| String::from(e.message()))
                    .unwrap_or_else(|| "the notification was not shown".into()),
            )
        })?;
        // Clicking it brings the page back.
        let onclick = wasm_bindgen::closure::Closure::<dyn Fn()>::new(|| {
            if let Some(w) = web_sys::window() {
                let _ = w.focus();
            }
        });
        shown.set_onclick(Some(onclick.as_ref().unchecked_ref()));
        onclick.forget();
        SHOWN.with_borrow_mut(|m| {
            if let Some(old) = m.insert(n.id, shown) {
                old.set_onclick(None);
            }
        });
        Ok(())
    }

    pub(super) fn close(id: i32) {
        if let Some(n) = SHOWN.with_borrow_mut(|m| m.remove(&id)) {
            n.close();
        }
    }
}
