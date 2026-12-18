//! Dragging data out of the app into other apps (file manager, desktop, editors).
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! # let row_view = text("report.pdf");
//! # let path = std::path::PathBuf::from("report.pdf");
//! row_view
//!     .drag_out(move || DragData::file(path.clone()))
//!     .on_drag_out_end(|dropped| if dropped { toast("Exported") })
//! # }; }
//! ```
//!
//! Supported on Wayland, X11 and in the browser (text everywhere; files as downloads in
//! Chromium). On Windows and macOS the drag doesn't start yet.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use crate::view::{Element, View};
use crate::widgets::{DragPhase, Gestures};
use crate::window::{self, WindowKey};

/// What is dragged out of the app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragData {
    pub(crate) files: Vec<PathBuf>,
    pub(crate) text: Option<String>,
    /// Files that only exist in memory: (file name, mime type, bytes).
    pub(crate) contents: Vec<(String, String, Vec<u8>)>,
}

impl DragData {
    /// An existing file (or directory).
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::files([path])
    }

    /// Several existing files (or directories).
    pub fn files(paths: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        Self {
            files: paths.into_iter().map(Into::into).collect(),
            ..Self::default()
        }
    }

    /// Plain text (dropped into editors, browsers, terminals).
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            ..Self::default()
        }
    }

    /// A file created from bytes, e.g. an export. On desktop it is written to a temporary
    /// directory when the drag starts; in the browser it becomes a download.
    pub fn file_contents(
        name: impl Into<String>,
        mime: impl Into<String>,
        bytes: impl Into<Vec<u8>>,
    ) -> Self {
        Self {
            contents: vec![(name.into(), mime.into(), bytes.into())],
            ..Self::default()
        }
    }

    /// Adds a plain text representation (used by targets that don't take files).
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// The text, if any was given.
    pub fn text_value(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// The file paths (excluding in-memory contents).
    pub fn file_paths(&self) -> &[PathBuf] {
        &self.files
    }

    /// All files as paths, writing in-memory contents to a temporary directory.
    /// (Only used by backends that can start OS drags; Wayland and X11.)
    #[cfg_attr(
        not(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        )),
        allow(dead_code)
    )]
    pub(crate) fn materialize(&self) -> Vec<PathBuf> {
        let mut paths = self.files.clone();
        if !self.contents.is_empty() {
            let dir = std::env::temp_dir().join(format!(
                "deltaui-drag-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos())
            ));
            if std::fs::create_dir_all(&dir).is_ok() {
                for (name, _, bytes) in &self.contents {
                    // Never let a name escape the temp directory.
                    let name = std::path::Path::new(name)
                        .file_name()
                        .map_or_else(|| "file".into(), |n| n.to_owned());
                    let path = dir.join(name);
                    if std::fs::write(&path, bytes).is_ok() {
                        paths.push(path);
                    }
                }
            }
        }
        paths
    }
}

pub(crate) type EndHandler = Box<dyn FnOnce(bool)>;
type DataProvider = Rc<dyn Fn() -> DragData>;
type EndCallback = Rc<RefCell<dyn FnMut(bool)>>;

/// A drag that a view asked the platform to start.
#[cfg_attr(
    not(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    )),
    allow(dead_code)
)]
pub(crate) struct DragRequest {
    pub(crate) window: WindowKey,
    pub(crate) position: kurbo::Point,
    pub(crate) data: DragData,
}

thread_local! {
    static REQUESTS: RefCell<Vec<DragRequest>> = const { RefCell::new(Vec::new()) };
    static ON_END: RefCell<Option<EndHandler>> = const { RefCell::new(None) };
    /// Web: the data provider of the view that was just pressed (native drags start
    /// in the browser, which asks for the data in `dragstart`).
    static ARMED: RefCell<Option<(DataProvider, Option<EndCallback>)>> = const { RefCell::new(None) };
}

/// Queues a drag for the platform backend (desktop).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn take_requests() -> Vec<DragRequest> {
    REQUESTS.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

/// Detach the callback while a native selection is still being served.
pub(crate) fn take_end() -> Option<EndHandler> {
    ON_END.with(|e| e.borrow_mut().take())
}

/// Called by the backend when the OS drag ended (`dropped`: a target accepted it).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn finished(dropped: bool) {
    if let Some(on_end) = take_end() {
        deltaui_reactive::batch(|| on_end(dropped));
    }
}

/// Web: whether the last press was on a `drag_out` view.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn is_armed() -> bool {
    ARMED.with(|a| a.borrow().is_some())
}

/// Web: the provider armed by the last press, if any.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn armed() -> Option<DragData> {
    ARMED.with(|a| a.borrow().as_ref().map(|(provider, _)| provider()))
}

/// Web: the drag ended (or never started); forget the armed provider.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn disarm(dropped: Option<bool>) {
    let armed = ARMED.with(|a| a.borrow_mut().take());
    if let (Some((_, Some(on_end))), Some(dropped)) = (armed, dropped) {
        deltaui_reactive::batch(|| (on_end.borrow_mut())(dropped));
    }
}

/// A view that can be dragged out to other apps; see [`ViewExt::drag_out`](crate::ViewExt::drag_out).
pub struct DragOut<V> {
    inner: V,
    data: DataProvider,
    on_end: Option<EndCallback>,
    mods: crate::view::Mods,
}

impl<V> DragOut<V> {
    /// Called when the drag ends; `true` if another app accepted the drop.
    pub fn on_drag_out_end(mut self, f: impl FnMut(bool) + 'static) -> Self {
        self.on_end = Some(Rc::new(RefCell::new(f)));
        self
    }
}

pub(crate) fn drag_out<V>(inner: V, data: impl Fn() -> DragData + 'static) -> DragOut<V> {
    DragOut {
        mods: Default::default(),
        inner,
        data: Rc::new(data),
        on_end: None,
    }
}

impl<V: View> crate::view::Widget for DragOut<V> {
    fn build_node(self) -> Element {
        let (data, on_end) = (self.data, self.on_end);
        let (press_data, press_end) = (data.clone(), on_end.clone());
        Gestures::new(self.inner)
            // The browser decides on its own when a native drag starts, so the data must
            // be ready as soon as the view is pressed.
            .on_press(move |_| {
                ARMED.with(|a| *a.borrow_mut() = Some((press_data.clone(), press_end.clone())));
            })
            .on_drag(move |d| {
                if d.phase != DragPhase::Start || cfg!(target_arch = "wasm32") {
                    return;
                }
                let window = window::current_window_key().unwrap_or(window::MAIN_WINDOW);
                if let Some(on_end) = on_end.clone() {
                    let end: EndHandler = Box::new(move |dropped| (on_end.borrow_mut())(dropped));
                    ON_END.with(|e| *e.borrow_mut() = Some(end));
                }
                REQUESTS.with(|r| {
                    r.borrow_mut().push(DragRequest {
                        window,
                        position: d.window_position,
                        data: data(),
                    })
                });
            })
            .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[V: View] DragOut<V>);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn materialize_writes_contents_without_escaping_the_temp_dir() {
        let data = DragData::file_contents("../../escape.txt", "text/plain", b"content".to_vec())
            .with_text("t");
        let paths = data.materialize();
        assert_eq!(paths.len(), 1);
        let path = &paths[0];
        assert_eq!(path.file_name().unwrap(), "escape.txt");
        assert!(path.starts_with(std::env::temp_dir()));
        assert_eq!(std::fs::read(path).unwrap(), b"content");
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn existing_files_are_passed_through() {
        let data = DragData::files(["/tmp/a", "/tmp/b"]);
        assert_eq!(
            data.materialize(),
            [PathBuf::from("/tmp/a"), PathBuf::from("/tmp/b")]
        );
    }
}
