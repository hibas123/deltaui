//! Files dropped onto a window from the OS (file manager, desktop, browser).
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! let win = use_window();
//! on_file_drop(move |files| {
//!     for file in files {
//!         spawn_local(async move {
//!             let bytes = file.read().await.unwrap_or_default();
//!             println!("{}: {} bytes", file.name(), bytes.len());
//!         });
//!     }
//! });
//! container(text("Drop files here"))
//!     .style(move |s| s.when(win.is_file_hovering(), |s| s.border(2.0, theme().accent)))
//! # }; }
//! ```

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use deltaui_reactive::{Owner, batch, on_cleanup};

use crate::window::{self, WindowKey};

/// A file the user gave the app: dropped onto a window or chosen in a [`FileDialog`](crate::FileDialog).
#[derive(Clone, Debug)]
pub struct DroppedFile {
    name: String,
    source: Source,
}

#[derive(Clone, Debug)]
enum Source {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Path(PathBuf),
    #[cfg(target_arch = "wasm32")]
    Web(web_sys::File),
    /// A `content://` document chosen in the system's picker (Android).
    #[cfg(target_os = "android")]
    Uri(String),
}

impl DroppedFile {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn from_path(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        Self {
            name,
            source: Source::Path(path),
        }
    }

    #[cfg(target_os = "android")]
    pub(crate) fn from_uri(uri: String) -> Self {
        Self {
            name: crate::android::uri_name(&uri).unwrap_or_else(|| "file".to_owned()),
            source: Source::Uri(uri),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn from_web(file: web_sys::File) -> Self {
        Self {
            name: file.name(),
            source: Source::Web(file),
        }
    }

    /// The file name (without directories).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The full path on desktop platforms; `None` on the web and for documents chosen in
    /// Android's system picker (read those with [`read`](Self::read)).
    pub fn path(&self) -> Option<&std::path::Path> {
        match &self.source {
            Source::Path(path) => Some(path),
            #[cfg(target_arch = "wasm32")]
            Source::Web(_) => None,
            #[cfg(target_os = "android")]
            Source::Uri(_) => None,
        }
    }

    /// Reads the file's contents (on a background thread on desktop).
    pub async fn read(&self) -> Result<Vec<u8>, String> {
        match &self.source {
            #[cfg(not(target_arch = "wasm32"))]
            Source::Path(path) => {
                let path = path.clone();
                deltaui_reactive::try_unblock(move || std::fs::read(path))
                    .await
                    .flatten()
                    .map_err(|e| e.to_string())
            }
            #[cfg(target_arch = "wasm32")]
            Source::Path(path) => Err(format!("cannot read {} on the web", path.display())),
            #[cfg(target_os = "android")]
            Source::Uri(uri) => {
                let uri = uri.clone();
                deltaui_reactive::try_unblock(move || crate::android::uri_read(&uri))
                    .await
                    .map_err(|e| e.to_string())?
            }
            #[cfg(target_arch = "wasm32")]
            Source::Web(file) => {
                let buffer = wasm_bindgen_futures::JsFuture::from(file.array_buffer())
                    .await
                    .map_err(|e| format!("{e:?}"))?;
                Ok(js_sys::Uint8Array::new(&buffer).to_vec())
            }
        }
    }

    /// Reads the file as UTF-8 text.
    pub async fn read_text(&self) -> Result<String, String> {
        String::from_utf8(self.read().await?).map_err(|e| e.to_string())
    }
}

type FileHandler = Rc<RefCell<dyn FnMut(Vec<DroppedFile>)>>;

thread_local! {
    static HANDLERS: RefCell<Vec<(WindowKey, FileHandler)>> = const { RefCell::new(Vec::new()) };
}

/// Calls `f` with the files dropped onto the window the current component lives in.
/// The handler is removed together with the component.
pub fn on_file_drop(f: impl FnMut(Vec<DroppedFile>) + 'static) {
    let key = window::current_window_key().unwrap_or(window::MAIN_WINDOW);
    let owner = Owner::current();
    let mut f = f;
    let handler: FileHandler = Rc::new(RefCell::new(move |files: Vec<DroppedFile>| match owner {
        Some(owner) if !owner.is_disposed() => deltaui_reactive::run_handler(owner, || f(files)),
        Some(_) => (),
        None => f(files),
    }));
    let registered = handler.clone();
    HANDLERS.with(|h| h.borrow_mut().push((key, handler)));
    on_cleanup(move || {
        HANDLERS.with(|h| h.borrow_mut().retain(|(_, x)| !Rc::ptr_eq(x, &registered)))
    });
}

/// Delivers dropped files to the handlers of window `key` (called by the backends).
// Android has no file drops (only the tests use it there).
#[cfg_attr(all(target_os = "android", not(feature = "testing")), allow(dead_code))]
pub(crate) fn deliver(key: WindowKey, files: Vec<DroppedFile>) {
    if let Some(handle) = window::handle_of(key) {
        handle.report_file_hover(false);
    }
    if files.is_empty() {
        return;
    }
    let handlers: Vec<FileHandler> = HANDLERS.with(|h| {
        h.borrow()
            .iter()
            .filter(|(k, _)| *k == key)
            .map(|(_, f)| f.clone())
            .collect()
    });
    batch(|| {
        for handler in handlers {
            (handler.borrow_mut())(files.clone());
        }
    });
}

/// Reports that files are being dragged over (or left) window `key`.
// Android has no file drops (only the tests use it there).
#[cfg_attr(all(target_os = "android", not(feature = "testing")), allow(dead_code))]
pub(crate) fn hover(key: WindowKey, hovering: bool) {
    if let Some(handle) = window::handle_of(key) {
        handle.report_file_hover(hovering);
    }
}
