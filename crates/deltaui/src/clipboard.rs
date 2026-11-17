//! The system clipboard (text).
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn paste_into_document(text: String) {}
//! # fn main() { let _ = {
//! # let url = String::from("https://example.org");
//! let m = menu().item("Copy link", move || clipboard::write_text(url.clone()));
//!
//! spawn_local(async move {
//!     if let Some(text) = clipboard::read_text().await {
//!         paste_into_document(text);
//!     }
//! });
//! # }; }
//! ```
//!
//! On the web, reading needs the user's permission (browsers ask, or only allow it during
//! a paste shortcut).

use std::cell::RefCell;

thread_local! {
    /// Used when there's no system clipboard (tests, or no clipboard service).
    static MEMORY: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Puts `text` on the clipboard.
pub fn write_text(text: impl Into<String>) {
    let text = text.into();
    if !backend::write(&text) {
        MEMORY.with(|m| *m.borrow_mut() = Some(text));
    }
}

/// The text on the clipboard, if any.
pub async fn read_text() -> Option<String> {
    match backend::read().await {
        Some(result) => result,
        None => MEMORY.with(|m| m.borrow().clone()),
    }
}

/// Puts `text` on the primary selection: on Linux, selected text is pasted with the middle
/// button. Elsewhere this does nothing.
pub(crate) fn write_primary(text: &str) {
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    backend::write_primary(text);
    #[cfg(not(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    )))]
    let _ = text;
}

/// The text of the primary selection (Linux; `None` elsewhere).
pub(crate) async fn read_primary() -> Option<String> {
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    return backend::read_primary();
    #[cfg(not(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    )))]
    None
}

/// The system's `ClipboardManager` over JNI.
#[cfg(target_os = "android")]
pub(crate) mod backend {
    /// Nothing to connect: every call goes through JNI.
    pub(crate) fn init(_: &winit::window::Window) {}
    pub(crate) fn write(text: &str) -> bool {
        crate::android::app().is_some_and(|app| crate::android::clipboard_write(&app, text))
    }
    pub(crate) fn read_now() -> Option<Option<String>> {
        crate::android::app().map(|app| crate::android::clipboard_read(&app))
    }
    pub(crate) async fn read() -> Option<Option<String>> {
        read_now()
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub(crate) mod backend {
    use std::cell::RefCell;

    use copypasta::ClipboardProvider;

    thread_local! {
        static SYSTEM: RefCell<Option<Box<dyn ClipboardProvider>>> = const { RefCell::new(None) };
        /// The primary selection (Linux).
        static PRIMARY: RefCell<Option<Box<dyn ClipboardProvider>>> = const { RefCell::new(None) };
        /// What was last put on the primary selection, for when there is no system one.
        static PRIMARY_MEMORY: RefCell<Option<String>> = const { RefCell::new(None) };
        /// Whether `SYSTEM` talks to Wayland directly (then reading tries the data-control
        /// protocol first).
        static WAYLAND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Connects to the system clipboard; called by the desktop host once a window exists.
    pub(crate) fn init(window: &winit::window::Window) {
        if SYSTEM.with(|s| s.borrow().is_some()) {
            return;
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        {
            use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
            if let Ok(handle) = window.display_handle()
                && let RawDisplayHandle::Wayland(display) = handle.as_raw()
            {
                // SAFETY: the display belongs to winit and outlives the event loop.
                let (primary, clipboard) = unsafe {
                    copypasta::wayland_clipboard::create_clipboards_from_external(
                        display.display.as_ptr(),
                    )
                };
                SYSTEM.with(|s| *s.borrow_mut() = Some(Box::new(clipboard)));
                PRIMARY.with(|s| *s.borrow_mut() = Some(Box::new(primary)));
                WAYLAND.with(|w| w.set(true));
                return;
            }
        }
        let _ = window;
        if let Ok(context) = copypasta::ClipboardContext::new() {
            SYSTEM.with(|s| *s.borrow_mut() = Some(Box::new(context)));
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        if let Ok(primary) = copypasta::x11_clipboard::X11ClipboardContext::<
            copypasta::x11_clipboard::Primary,
        >::new()
        {
            PRIMARY.with(|s| *s.borrow_mut() = Some(Box::new(primary)));
        }
    }

    /// Lets go of the system clipboard at the end of the event loop. A Wayland clipboard talks on
    /// winit's connection: dropping it later, in the thread-local destructors that run when the
    /// process exits (after that connection is closed), crashed every exit. It is leaked on
    /// purpose; the process is ending.
    pub(crate) fn shutdown() {
        if let Some(clipboard) = SYSTEM.with(|s| s.borrow_mut().take()) {
            std::mem::forget(clipboard);
        }
        if let Some(primary) = PRIMARY.with(|s| s.borrow_mut().take()) {
            std::mem::forget(primary);
        }
    }

    pub(crate) fn write(text: &str) -> bool {
        SYSTEM.with(|s| {
            s.borrow_mut()
                .as_mut()
                .is_some_and(|c| c.set_contents(text.to_owned()).is_ok())
        })
    }

    /// `None`: no system clipboard.
    pub(crate) fn read_now() -> Option<Option<String>> {
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        if WAYLAND.with(|w| w.get())
            && let Some(text) = read_data_control()
        {
            return Some(Some(text).filter(|t| !t.is_empty()));
        }
        SYSTEM.with(|s| {
            s.borrow_mut()
                .as_mut()
                .map(|c| c.get_contents().ok().filter(|t| !t.is_empty()))
        })
    }

    /// Some compositors (Hyprland) hand the selection only to one of an app's data devices,
    /// so the focus-based path often sees nothing. The data-control protocol has no such
    /// limit; compositors without it (GNOME) fall back to the focus-based path.
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    fn read_data_control() -> Option<String> {
        read_data_control_of(wl_clipboard_rs::paste::ClipboardType::Regular)
    }

    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    fn read_data_control_of(which: wl_clipboard_rs::paste::ClipboardType) -> Option<String> {
        use std::io::Read;

        use wl_clipboard_rs::paste::{MimeType, Seat, get_contents};
        let (mut pipe, _) = get_contents(which, Seat::Unspecified, MimeType::Text).ok()?;
        let mut text = String::new();
        pipe.read_to_string(&mut text).ok()?;
        Some(text)
    }

    pub(crate) async fn read() -> Option<Option<String>> {
        read_now()
    }

    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    pub(crate) fn write_primary(text: &str) {
        let written = PRIMARY.with(|s| {
            s.borrow_mut()
                .as_mut()
                .is_some_and(|c| c.set_contents(text.to_owned()).is_ok())
        });
        if !written {
            PRIMARY_MEMORY.with(|m| *m.borrow_mut() = Some(text.to_owned()));
        }
    }

    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    pub(crate) fn read_primary() -> Option<String> {
        if WAYLAND.with(|w| w.get())
            && let Some(text) = read_data_control_of(wl_clipboard_rs::paste::ClipboardType::Primary)
        {
            return Some(text).filter(|t| !t.is_empty());
        }
        let system = PRIMARY.with(|s| {
            s.borrow_mut()
                .as_mut()
                .map(|c| c.get_contents().ok().filter(|t| !t.is_empty()))
        });
        match system {
            Some(text) => text,
            None => PRIMARY_MEMORY.with(|m| m.borrow().clone()),
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) mod backend {
    use wasm_bindgen_futures::JsFuture;

    pub(crate) fn write(text: &str) -> bool {
        let Some(window) = web_sys::window() else {
            return false;
        };
        let _ = window.navigator().clipboard().write_text(text);
        true
    }

    pub(crate) async fn read() -> Option<Option<String>> {
        let window = web_sys::window()?;
        let promise = window.navigator().clipboard().read_text();
        Some(
            JsFuture::from(promise)
                .await
                .ok()
                .and_then(|v| v.as_string()),
        )
    }
}
