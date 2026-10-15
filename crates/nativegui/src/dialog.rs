//! File dialogs: open, save, choose a folder.
//!
//! ```ignore
//! button("Open…").on_click(|| {
//!     spawn_local(async {
//!         if let Some(file) = FileDialog::new().filter("Text", &["txt", "md"]).open_file().await {
//!             let text = file.read_text().await.unwrap_or_default();
//!             // …
//!         }
//!     });
//! })
//! ```
//!
//! Desktop: the system's dialogs (XDG portal on Linux, so GTK/KDE/Hyprland dialogs; native on
//! Windows), shown without blocking the UI. Web: the browser's file picker; saving becomes a
//! download and folders can't be chosen.

use std::path::PathBuf;

use crate::files::DroppedFile;

/// Options for a file dialog; finish with one of the `async` methods.
#[derive(Clone, Debug, Default)]
pub struct FileDialog {
    title: Option<String>,
    filters: Vec<(String, Vec<String>)>,
    directory: Option<PathBuf>,
    file_name: Option<String>,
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

    /// Lets the user choose one file; `None` if cancelled.
    pub async fn open_file(self) -> Option<DroppedFile> {
        self.open(false).await.into_iter().next()
    }

    /// Lets the user choose files; empty if cancelled.
    pub async fn open_files(self) -> Vec<DroppedFile> {
        self.open(true).await
    }

    /// Lets the user choose a folder; `None` if cancelled (and always on the web).
    pub async fn pick_folder(self) -> Option<PathBuf> {
        backend::pick_folder(self).await
    }

    /// Asks where to save; `None` if cancelled (and always on the web: use [`save`](Self::save)).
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
    use super::*;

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

    pub(super) async fn open(options: FileDialog, multiple: bool) -> Vec<DroppedFile> {
        let paths = nativegui_reactive::unblock(move || {
            let dialog = dialog(&options);
            if multiple {
                dialog.pick_files().unwrap_or_default()
            } else {
                dialog.pick_file().into_iter().collect()
            }
        })
        .await;
        paths.into_iter().map(DroppedFile::from_path).collect()
    }

    pub(super) async fn pick_folder(options: FileDialog) -> Option<PathBuf> {
        nativegui_reactive::unblock(move || dialog(&options).pick_folder()).await
    }

    pub(super) async fn save_file(options: FileDialog) -> Option<PathBuf> {
        nativegui_reactive::unblock(move || dialog(&options).save_file()).await
    }

    pub(super) async fn save(options: FileDialog, bytes: Vec<u8>) -> bool {
        nativegui_reactive::unblock(move || {
            dialog(&options)
                .save_file()
                .is_some_and(|path| std::fs::write(path, bytes).is_ok())
        })
        .await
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
