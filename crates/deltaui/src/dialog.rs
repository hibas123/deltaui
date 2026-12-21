//! File dialogs: open, save, choose a folder.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! button("Open…").on_click(|| {
//!     spawn_local(async {
//!         if let Some(file) = FileDialog::new().filter("Text", &["txt", "md"]).open_file().await {
//!             let text = file.read_text().await.unwrap_or_default();
//!             // …
//!         }
//!     });
//! })
//! # }; }
//! ```
//!
//! Desktop: the system's dialogs (XDG portal on Linux, so GTK/KDE/Hyprland dialogs; native on
//! Windows), shown without blocking the UI. Web: the browser's file picker; saving becomes a
//! download and folders can't be chosen.
//!
//! **Built-in picker.** The system's dialog isn't always available: there may be no portal or
//! `zenity`, or the dialog may open on a display you can't see (waypipe, remote sessions). Then
//! deltaui shows its own picker inside the window. By default ([`FileDialogMode::Auto`]) that
//! happens when the system dialog can't be opened (it returns at once without a choice), and a
//! dialog that is still pending after a moment gets a "use built-in picker" button in a toast.
//! [`FileDialog::builtin`] always uses the built-in picker for one dialog,
//! [`set_file_dialog_mode`] or the `DELTAUI_FILE_DIALOG` variable (`native`, `builtin` or
//! `auto`) change the default.

use std::path::PathBuf;

use crate::files::DroppedFile;

/// Options for a file dialog; finish with one of the `async` methods.
#[derive(Clone, Debug, Default)]
pub struct FileDialog {
    pub(crate) title: Option<String>,
    pub(crate) filters: Vec<(String, Vec<String>)>,
    pub(crate) directory: Option<PathBuf>,
    pub(crate) file_name: Option<String>,
    pub(crate) builtin: bool,
}

/// Which file dialog to show on the desktop; see [`set_file_dialog_mode`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileDialogMode {
    /// The system's dialog, with the built-in picker as the fallback if it can't be shown.
    #[default]
    Auto,
    /// Only the system's dialog.
    Native,
    /// Only the built-in picker.
    Builtin,
}

thread_local! {
    static MODE: std::cell::Cell<Option<FileDialogMode>> = const { std::cell::Cell::new(None) };
}

/// Sets which file dialog the app uses. The default is [`FileDialogMode::Auto`], or what the
/// `DELTAUI_FILE_DIALOG` environment variable says (`native`, `builtin`, `auto`).
pub fn set_file_dialog_mode(mode: FileDialogMode) {
    MODE.with(|m| m.set(Some(mode)));
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn file_dialog_mode() -> FileDialogMode {
    MODE.with(|m| m.get()).unwrap_or_else(|| {
        match std::env::var("DELTAUI_FILE_DIALOG").as_deref() {
            Ok("native") => FileDialogMode::Native,
            Ok("builtin") => FileDialogMode::Builtin,
            _ => FileDialogMode::Auto,
        }
    })
}

impl FileDialog {
    /// A dialog with the system's defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// The window title.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Offers a filter, e.g. `filter("Images", &["png", "jpg"])` (extensions without dot).
    pub fn filter(mut self, name: impl Into<String>, extensions: &[&str]) -> Self {
        self.filters.push((
            name.into(),
            extensions.iter().map(|e| e.to_string()).collect(),
        ));
        self
    }

    /// The folder the dialog starts in (desktop).
    pub fn directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.directory = Some(directory.into());
        self
    }

    /// The suggested file name when saving.
    pub fn file_name(mut self, name: impl Into<String>) -> Self {
        self.file_name = Some(name.into());
        self
    }

    /// Uses deltaui's own picker, inside the window, instead of the system's dialog (desktop;
    /// the web always uses the browser's).
    pub fn builtin(mut self) -> Self {
        self.builtin = true;
        self
    }

    /// Lets the user choose one file; `None` if cancelled.
    ///
    /// On Android this is the system's document picker (any app's storage); the result has no
    /// [`path`](DroppedFile::path), read it with [`read`](DroppedFile::read).
    pub async fn open_file(self) -> Option<DroppedFile> {
        self.open(false).await.into_iter().next()
    }

    /// Lets the user choose files; empty if cancelled.
    pub async fn open_files(self) -> Vec<DroppedFile> {
        self.open(true).await
    }

    /// Lets the user choose a folder; `None` if cancelled (and always on the web). On Android
    /// this is the built-in picker, which only sees the app's own folders.
    pub async fn pick_folder(self) -> Option<PathBuf> {
        backend::pick_folder(self).await
    }

    /// Asks where to save; `None` if cancelled (and always on the web: use [`save`](Self::save)).
    /// On Android this is the built-in picker (app folders): use [`save`](Self::save) for the
    /// system's picker.
    pub async fn save_file(self) -> Option<PathBuf> {
        backend::save_file(self).await
    }

    /// Saves `bytes`: asks for a location and writes the file (desktop), or downloads it as
    /// [`file_name`](Self::file_name) (web). Returns `false` if cancelled or writing failed.
    pub async fn save(self, bytes: impl Into<Vec<u8>>) -> bool {
        backend::save(self, bytes.into()).await
    }

    async fn open(self, multiple: bool) -> Vec<DroppedFile> {
        backend::open(self, multiple).await
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    use std::cell::RefCell;
    use std::future::Future;
    use std::pin::Pin;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};
    use std::time::{Duration, Instant};

    use super::*;
    use crate::file_picker::{self, Kind};

    /// A system dialog that closes this fast without a choice didn't open (a person can't
    /// cancel that quickly).
    const FAILED_WITHIN: Duration = Duration::from_millis(400);
    /// After this long without an answer, the toast offers the built-in picker.
    const OFFER_AFTER: Duration = Duration::from_millis(1500);

    #[cfg(not(target_os = "android"))]
    fn dialog(options: &FileDialog) -> rfd::FileDialog {
        let mut dialog = rfd::FileDialog::new();
        if let Some(title) = &options.title {
            dialog = dialog.set_title(title);
        }
        for (name, extensions) in &options.filters {
            dialog = dialog.add_filter(name, extensions);
        }
        if let Some(directory) = &options.directory {
            dialog = dialog.set_directory(directory);
        }
        if let Some(name) = &options.file_name {
            dialog = dialog.set_file_name(name);
        }
        dialog
    }

    /// Android has no system dialog we can call yet: always the built-in picker.
    #[cfg(target_os = "android")]
    async fn native(_: FileDialog, _: Kind) -> Vec<PathBuf> {
        Vec::new()
    }

    /// The system's dialog, on a thread so the UI keeps running.
    #[cfg(not(target_os = "android"))]
    async fn native(options: FileDialog, kind: Kind) -> Vec<PathBuf> {
        deltaui_reactive::try_unblock(move || {
            let dialog = dialog(&options);
            match kind {
                Kind::Open { multiple: true } => dialog.pick_files().unwrap_or_default(),
                Kind::Open { multiple: false } => dialog.pick_file().into_iter().collect(),
                Kind::Folder => dialog.pick_folder().into_iter().collect(),
                Kind::Save => dialog.save_file().into_iter().collect(),
            }
        })
        .await
        .unwrap_or_default()
    }

    /// A value that arrives once (the first one wins).
    struct Once<T>(Rc<RefCell<(Option<T>, Option<Waker>)>>);

    impl<T> Clone for Once<T> {
        fn clone(&self) -> Self {
            Self(self.0.clone())
        }
    }

    impl<T> Once<T> {
        fn new() -> Self {
            Self(Rc::new(RefCell::new((None, None))))
        }

        fn send(&self, value: T) {
            let mut state = self.0.borrow_mut();
            if state.0.is_none() {
                state.0 = Some(value);
                if let Some(waker) = state.1.take() {
                    waker.wake();
                }
            }
        }

        fn is_done(&self) -> bool {
            self.0.borrow().0.is_some()
        }
    }

    impl<T> Future for Once<T> {
        type Output = T;

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
            let mut state = self.0.borrow_mut();
            match state.0.take() {
                Some(value) => Poll::Ready(value),
                None => {
                    state.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        }
    }

    enum Outcome {
        Native(Vec<PathBuf>, Duration),
        UseBuiltin,
    }

    /// Asks for paths with the dialog the mode calls for; empty if cancelled.
    async fn run(options: FileDialog, kind: Kind) -> Vec<PathBuf> {
        let mode = if options.builtin || cfg!(target_os = "android") {
            FileDialogMode::Builtin
        } else {
            file_dialog_mode()
        };
        match mode {
            FileDialogMode::Builtin => return file_picker::pick(options, kind).await,
            FileDialogMode::Native => return native(options, kind).await,
            FileDialogMode::Auto => {}
        }

        let outcome = Once::new();
        let started = Instant::now();
        {
            let (outcome, options) = (outcome.clone(), options.clone());
            deltaui_reactive::spawn_local(async move {
                let paths = native(options, kind).await;
                outcome.send(Outcome::Native(paths, started.elapsed()));
            });
        }
        // If the dialog is slow to answer, it may be somewhere we can't see it.
        let hint: Rc<RefCell<Option<crate::ToastHandle>>> = Rc::default();
        {
            let (outcome, hint) = (outcome.clone(), hint.clone());
            let in_window = crate::window::capture_window_context();
            deltaui_reactive::spawn_local(async move {
                deltaui_reactive::sleep(OFFER_AFTER).await;
                if outcome.is_done() {
                    return;
                }
                let owner = deltaui_reactive::Owner::new_root();
                let handle = owner.with(|| {
                    in_window();
                    crate::show_toast(
                        crate::Toast::new(crate::i18n::ui("file_dialog_waiting").get())
                            .action(crate::i18n::ui("use_builtin_picker").get(), {
                                let outcome = outcome.clone();
                                move || outcome.send(Outcome::UseBuiltin)
                            })
                            .sticky(),
                    )
                });
                *hint.borrow_mut() = Some(handle);
            });
        }
        let result = outcome.await;
        if let Some(handle) = hint.borrow_mut().take() {
            handle.dismiss();
        }
        match decide(&result) {
            Decision::Paths => match result {
                Outcome::Native(paths, _) => paths,
                Outcome::UseBuiltin => Vec::new(),
            },
            Decision::Cancelled => Vec::new(),
            Decision::Builtin => file_picker::pick(options, kind).await,
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Decision {
        /// The system's dialog returned a choice.
        Paths,
        /// The person closed the system's dialog.
        Cancelled,
        /// Show the built-in picker.
        Builtin,
    }

    /// A system dialog that returns without a choice after a person had time to look at it
    /// was cancelled. One that closes at once didn't open (no portal, no zenity, …), and the
    /// person may also have asked for the built-in picker.
    fn decide(outcome: &Outcome) -> Decision {
        match outcome {
            Outcome::Native(paths, _) if !paths.is_empty() => Decision::Paths,
            Outcome::Native(_, took) if *took >= FAILED_WITHIN => Decision::Cancelled,
            Outcome::Native(..) | Outcome::UseBuiltin => Decision::Builtin,
        }
    }

    /// Whether the system's picker is wanted (Android: the built-in one only if asked for).
    #[cfg(target_os = "android")]
    fn wants_system_picker(options: &FileDialog) -> bool {
        !options.builtin && !matches!(file_dialog_mode(), FileDialogMode::Builtin)
    }

    /// The file extensions of all filters (for the system's picker, which takes one list).
    #[cfg(target_os = "android")]
    fn all_extensions(options: &FileDialog) -> Vec<String> {
        options.filters.iter().flat_map(|f| f.1.clone()).collect()
    }

    pub(super) async fn open(options: FileDialog, multiple: bool) -> Vec<DroppedFile> {
        // Android: the Storage Access Framework picks documents the app may read, wherever they
        // are (the built-in picker only sees the app's own folders).
        #[cfg(target_os = "android")]
        if wants_system_picker(&options) {
            let request = crate::android::DocumentRequest::Open {
                multiple,
                extensions: all_extensions(&options),
            };
            if let Ok(uris) = crate::android::pick_documents(request).await {
                return uris.into_iter().map(DroppedFile::from_uri).collect();
            }
            // The activity can't show it: the built-in picker below.
        }
        run(options, Kind::Open { multiple })
            .await
            .into_iter()
            .map(DroppedFile::from_path)
            .collect()
    }

    pub(super) async fn pick_folder(options: FileDialog) -> Option<PathBuf> {
        run(options, Kind::Folder).await.into_iter().next()
    }

    pub(super) async fn save_file(options: FileDialog) -> Option<PathBuf> {
        run(options, Kind::Save).await.into_iter().next()
    }

    pub(super) async fn save(options: FileDialog, bytes: Vec<u8>) -> bool {
        // Android: the system's picker asks where to create the document, and we write to it.
        #[cfg(target_os = "android")]
        if wants_system_picker(&options) {
            let request = crate::android::DocumentRequest::Create {
                name: options.file_name.clone().unwrap_or_default(),
                extensions: all_extensions(&options),
            };
            if let Ok(uris) = crate::android::pick_documents(request).await {
                return match uris.into_iter().next() {
                    Some(uri) => deltaui_reactive::try_unblock(move || {
                        crate::android::uri_write(&uri, &bytes)
                    })
                    .await
                    .unwrap_or(false),
                    None => false,
                };
            }
        }
        match run(options, Kind::Save).await.into_iter().next() {
            Some(path) => {
                deltaui_reactive::try_unblock(move || std::fs::write(path, bytes).is_ok())
                    .await
                    .unwrap_or(false)
            }
            None => false,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_dialog_that_closes_at_once_is_replaced_by_the_built_in_picker() {
            let ms = Duration::from_millis;
            assert_eq!(
                decide(&Outcome::Native(vec![PathBuf::from("a")], ms(5))),
                Decision::Paths,
                "a choice is a choice, however fast"
            );
            assert_eq!(
                decide(&Outcome::Native(Vec::new(), ms(20))),
                Decision::Builtin
            );
            assert_eq!(
                decide(&Outcome::Native(Vec::new(), ms(399))),
                Decision::Builtin
            );
            assert_eq!(
                decide(&Outcome::Native(Vec::new(), ms(2500))),
                Decision::Cancelled,
                "a person closed it"
            );
            assert_eq!(decide(&Outcome::UseBuiltin), Decision::Builtin);
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod backend {
    use wasm_bindgen::JsCast;

    use super::*;

    pub(super) async fn open(options: FileDialog, multiple: bool) -> Vec<DroppedFile> {
        let mut dialog = rfd::AsyncFileDialog::new();
        for (name, extensions) in &options.filters {
            dialog = dialog.add_filter(name, extensions);
        }
        let files = if multiple {
            dialog.pick_files().await.unwrap_or_default()
        } else {
            dialog.pick_file().await.into_iter().collect()
        };
        files
            .into_iter()
            .map(|f| DroppedFile::from_web(f.inner().clone()))
            .collect()
    }

    pub(super) async fn pick_folder(_: FileDialog) -> Option<PathBuf> {
        None
    }

    pub(super) async fn save_file(_: FileDialog) -> Option<PathBuf> {
        None
    }

    /// Downloads `bytes` through a temporary link.
    pub(super) async fn save(options: FileDialog, bytes: Vec<u8>) -> bool {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return false;
        };
        let array = js_sys::Uint8Array::from(bytes.as_slice());
        let parts = js_sys::Array::of1(&array);
        let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence(&parts) else {
            return false;
        };
        let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else {
            return false;
        };
        let Ok(link) = document.create_element("a") else {
            return false;
        };
        let link: web_sys::HtmlElement = link.unchecked_into();
        let _ = link.set_attribute("href", &url);
        let _ = link.set_attribute(
            "download",
            options.file_name.as_deref().unwrap_or("download"),
        );
        link.click();
        let _ = web_sys::Url::revoke_object_url(&url);
        true
    }
}
