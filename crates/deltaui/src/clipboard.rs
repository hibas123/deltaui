//! The system clipboard (text).
//!
//! ```ignore
//! menu().item("Copy link", move || clipboard::write_text(url.clone()))
//!
//! spawn_local(async move {
//!     if let Some(text) = clipboard::read_text().await {
//!         paste_into_document(text);
//!     }
//! });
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

/// The system's `ClipboardManager` over JNI.
#[cfg(target_os = "android")]
pub(crate) mod backend {
    /// Text fields copy through a hook (Masonry's own clipboard does nothing here).
    pub(crate) fn init(_: &masonry_winit::winit::window::Window) {
        masonry::core::set_clipboard_hook(|text| {
            write(text);
        });
    }
    /// There is no Ctrl+V binding in Masonry that works here: paste is ours.
    pub(crate) fn handles_paste() -> bool {
        true
    }
    pub(crate) fn forward_x11_to_wayland() {}
    pub(crate) fn forget_forwarded() {}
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
        /// Whether `SYSTEM` talks to Wayland directly (then we also handle paste in text fields).
        static WAYLAND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Connects to the system clipboard; called by the desktop host once a window exists.
    pub(crate) fn init(window: &masonry_winit::winit::window::Window) {
        if SYSTEM.with(|s| s.borrow().is_some()) {
            return;
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        {
            use masonry_winit::winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
            if let Ok(handle) = window.display_handle()
                && let RawDisplayHandle::Wayland(display) = handle.as_raw()
            {
                // SAFETY: the display belongs to winit and outlives the event loop.
                let (_, clipboard) = unsafe {
                    copypasta::wayland_clipboard::create_clipboards_from_external(
                        display.display.as_ptr(),
                    )
                };
                SYSTEM.with(|s| *s.borrow_mut() = Some(Box::new(clipboard)));
                WAYLAND.with(|w| w.set(true));
                return;
            }
        }
        let _ = window;
        if let Ok(context) = copypasta::ClipboardContext::new() {
            SYSTEM.with(|s| *s.borrow_mut() = Some(Box::new(context)));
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
    }

    /// Whether paste in text fields should read from us (Masonry's own clipboard is X11).
    pub(crate) fn handles_paste() -> bool {
        WAYLAND.with(|w| w.get())
    }

    thread_local! {
        static X11: RefCell<Option<copypasta::ClipboardContext>> = const { RefCell::new(None) };
        static FORWARDED: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    /// Copy and cut in Masonry's text fields only reach the X11 clipboard. After such a key
    /// press, take what they put there and publish it on the Wayland clipboard too.
    pub(crate) fn forward_x11_to_wayland() {
        if !WAYLAND.with(|w| w.get()) {
            return;
        }
        let text = X11.with(|x| {
            let mut x = x.borrow_mut();
            if x.is_none() {
                *x = copypasta::ClipboardContext::new().ok();
            }
            x.as_mut().and_then(|c| c.get_contents().ok())
        });
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            return;
        };
        if FORWARDED.with(|f| f.borrow().as_deref() == Some(text.as_str())) {
            return;
        }
        FORWARDED.with(|f| *f.borrow_mut() = Some(text.clone()));
        write(&text);
    }

    /// Other apps may have copied something since: the next copy is forwarded even if the
    /// text equals the last one.
    pub(crate) fn forget_forwarded() {
        FORWARDED.with(|f| *f.borrow_mut() = None);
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
        use std::io::Read;

        use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat, get_contents};
        let (mut pipe, _) =
            get_contents(ClipboardType::Regular, Seat::Unspecified, MimeType::Text).ok()?;
        let mut text = String::new();
        pipe.read_to_string(&mut text).ok()?;
        Some(text)
    }

    pub(crate) async fn read() -> Option<Option<String>> {
        read_now()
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
