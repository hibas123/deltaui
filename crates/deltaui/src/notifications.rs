//! System notifications: Android, the Linux desktop (the freedesktop notification service),
//! Windows (toasts) and the web (the Notification API). macOS returns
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
//!
//! On Windows they are allowed unless the person turned them off in the system's settings.
//! Windows shows them only for apps it knows, so the first one adds the app to the person's
//! registry (`HKEY_CURRENT_USER\\Software\\Classes\\AppUserModelId`), under
//! [`App::app_id`](crate::App::app_id) or else the title, and with the title as its name. A click
//! on one brings the main window to the front, while the app runs.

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
        windows,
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
        windows,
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
    #[cfg(windows)]
    return toasts::allowed();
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
        windows,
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
    #[cfg(windows)]
    {
        if !notifications_allowed() {
            return Err(crate::Error::PermissionDenied);
        }
        toasts::send(toasts::Request::Show(notification))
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
        windows,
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
    #[cfg(windows)]
    let _ = toasts::send(toasts::Request::Close(id));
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
        windows,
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

/// What [`App::app_id`](crate::App::app_id) says, for the notifications of Windows.
#[cfg(windows)]
static APP_ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();

#[cfg(windows)]
pub(crate) fn set_app_id(id: &str) {
    let _ = APP_ID.set(id.to_string());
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

/// What goes into a Windows notification.
#[cfg(any(windows, test))]
mod toast {
    /// The id Windows knows the app by: `id`, or else `name`, without what an id can't have.
    pub(super) fn app_id(id: Option<&str>, name: &str) -> String {
        let clean = |s: &str| -> String {
            s.chars()
                .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
                .take(64)
                .collect()
        };
        id.into_iter()
            .chain([name])
            .map(clean)
            .find(|id| !id.is_empty())
            .unwrap_or_else(|| "DeltaUI.App".into())
    }

    pub(super) fn xml(title: &str, body: &str) -> String {
        let mut xml = String::from(r#"<toast><visual><binding template="ToastGeneric"><text>"#);
        escape(title, &mut xml);
        xml.push_str("</text>");
        if !body.is_empty() {
            xml.push_str("<text>");
            escape(body, &mut xml);
            xml.push_str("</text>");
        }
        xml.push_str("</binding></visual></toast>");
        xml
    }

    fn escape(text: &str, xml: &mut String) {
        for c in text.chars() {
            match c {
                '&' => xml.push_str("&amp;"),
                '<' => xml.push_str("&lt;"),
                '>' => xml.push_str("&gt;"),
                '\n' | '\t' => xml.push(c),
                // XML has no way to write these.
                '\u{fffe}' | '\u{ffff}' => {}
                c if c.is_control() => {}
                c => xml.push(c),
            }
        }
    }

    #[test]
    fn toasts_hold_any_text() {
        assert_eq!(
            xml("a < b & c", "x\u{0}y\nz"),
            "<toast><visual><binding template=\"ToastGeneric\"><text>a &lt; b &amp; c</text>\
             <text>xy\nz</text></binding></visual></toast>"
        );
        assert!(!xml("title", "").contains("<text></text>"));
    }

    #[test]
    fn an_app_id_has_no_spaces_or_separators() {
        assert_eq!(app_id(Some("org.example.App"), "App"), "org.example.App");
        assert_eq!(app_id(None, "My App \\ 2"), "MyApp2");
        assert_eq!(app_id(Some(" "), "Notes"), "Notes");
        assert_eq!(app_id(None, "!"), "DeltaUI.App");
    }
}

/// The toasts of Windows, on a thread of their own: the calls go to another process and never
/// wait on the UI thread.
#[cfg(windows)]
#[allow(unsafe_code)]
mod toasts {
    use std::collections::HashMap;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::sync::{Mutex, OnceLock};

    use deltaui_reactive::UiDispatcher;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{
        NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier,
    };
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    use windows::core::{HSTRING, Result};

    use super::{Notification, toast};

    pub(super) enum Request {
        Show(Notification),
        Close(i32),
    }

    /// Sets the app's toasts apart from others it may show.
    const GROUP: &str = "deltaui";

    /// The app's id, which Windows knows from here on.
    fn app() -> &'static HSTRING {
        static ID: OnceLock<HSTRING> = OnceLock::new();
        ID.get_or_init(|| {
            let name = super::APP_NAME.get().map_or("", String::as_str);
            let id = toast::app_id(super::APP_ID.get().map(String::as_str), name);
            let shown = if name.is_empty() { &id } else { name };
            let value: Vec<u16> = shown.encode_utf16().chain([0]).collect();
            let key = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{id}"));
            // SAFETY: the strings end with a zero and live longer than the call, and the size is
            // that of `value` in bytes.
            let known = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &key,
                    &HSTRING::from("DisplayName"),
                    REG_SZ.0,
                    Some(value.as_ptr().cast()),
                    size_of_val(value.as_slice()) as u32,
                )
            };
            if let Err(e) = known.ok() {
                tracing::warn!("notifications: Windows doesn't know the app: {e}");
            }
            HSTRING::from(id)
        })
    }

    fn notifier() -> Result<ToastNotifier> {
        ToastNotificationManager::CreateToastNotifierWithId(app())
    }

    pub(super) fn allowed() -> bool {
        match notifier() {
            // Windows has no setting for an app before its first notification.
            Ok(notifier) => notifier
                .Setting()
                .map_or(true, |s| s == NotificationSetting::Enabled),
            Err(e) => {
                tracing::warn!("notifications: {e}");
                false
            }
        }
    }

    /// Called on the UI thread.
    pub(super) fn send(request: Request) -> std::result::Result<(), crate::Error> {
        static TX: OnceLock<Option<Mutex<Sender<Request>>>> = OnceLock::new();
        let tx = TX.get_or_init(|| {
            let (tx, rx) = channel();
            let ui = UiDispatcher::current();
            std::thread::Builder::new()
                .name("deltaui-notify".into())
                .spawn(move || serve(rx, ui))
                .ok()?;
            Some(Mutex::new(tx))
        });
        tx.as_ref()
            .and_then(|tx| tx.lock().ok()?.send(request).ok())
            .ok_or_else(|| crate::Error::Platform("notifications have no thread".into()))
    }

    fn serve(rx: Receiver<Request>, ui: UiDispatcher) {
        // A toast tells about clicks only while it is kept.
        let mut shown: HashMap<i32, ToastNotification> = HashMap::new();
        for request in rx {
            match request {
                Request::Show(n) => match show(&n, &ui) {
                    Ok(toast) => {
                        shown.insert(n.id, toast);
                    }
                    Err(e) => tracing::warn!("notification not shown: {e}"),
                },
                Request::Close(id) => {
                    shown.remove(&id);
                    // One of an earlier run may still be there.
                    let closed = ToastNotificationManager::History().and_then(|history| {
                        history.RemoveGroupedTagWithId(
                            &HSTRING::from(id.to_string()),
                            &HSTRING::from(GROUP),
                            app(),
                        )
                    });
                    if let Err(e) = closed {
                        tracing::debug!("notification not removed: {e}");
                    }
                }
            }
        }
    }

    fn show(n: &Notification, ui: &UiDispatcher) -> Result<ToastNotification> {
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(toast::xml(&n.title, &n.body)))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        // The same tag replaces the shown one.
        toast.SetTag(&HSTRING::from(n.id.to_string()))?;
        toast.SetGroup(&HSTRING::from(GROUP))?;
        let ui = ui.clone();
        toast.Activated(&TypedEventHandler::new(move |_, _| {
            ui.dispatch(|| {
                if let Some(window) = crate::window::handle_of(crate::window::MAIN_WINDOW) {
                    window.focus();
                }
            });
            Ok(())
        }))?;
        notifier()?.Show(&toast)?;
        Ok(toast)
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
