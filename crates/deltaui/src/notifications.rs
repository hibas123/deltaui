//! System notifications (Android; other platforms do nothing yet).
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
//! notification brings the app back.

/// A notification.
#[derive(Clone, Debug)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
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
pub fn notifications_allowed() -> bool {
    #[cfg(target_os = "android")]
    return crate::android::notifications_allowed().unwrap_or(false);
    #[cfg(not(target_os = "android"))]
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
    #[cfg(not(target_os = "android"))]
    false
}

/// Shows `notification`. Fails with [`Error::PermissionDenied`](crate::Error::PermissionDenied)
/// without the permission (see [`request_notification_permission`]) and with
/// [`Error::Unsupported`](crate::Error::Unsupported) where the platform has no notifications.
pub fn notify(notification: Notification) -> Result<(), crate::Error> {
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
    #[cfg(not(target_os = "android"))]
    {
        let _ = notification;
        Err(crate::Error::Unsupported)
    }
}

/// Removes the notification with `id`.
pub fn cancel_notification(id: i32) {
    #[cfg(target_os = "android")]
    crate::android::cancel_notification(id);
    #[cfg(not(target_os = "android"))]
    let _ = id;
}
