//! Open a file with the system's default program, or share it.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! let bytes: Vec<u8> = Vec::new(); // an attachment the app received
//! spawn_local(async move {
//!     match open_with_default("report.pdf", None, bytes).await {
//!         Ok(()) => {}
//!         Err(OpenError::NoProgram) => println!("No app can open this file"),
//!         Err(e) => println!("{e}"),
//!     }
//! });
//! # }; }
//! ```
//!
//! | | what happens |
//! |---|---|
//! | Linux, Windows, macOS | the bytes go to a private folder (a new one per call, so two files with one name don't collide) and the system's opener (`xdg-open`, `ShellExecute`, `open`) starts, detached |
//! | Android | the file goes to `<cache>/deltaui-open/<unique>/` and an `ACTION_VIEW` intent with a content URI and a read grant starts; needs the provider in the manifest, see the book's Platforms chapter |
//! | Web | a `Blob` URL is opened in a new tab (the browser shows PDFs and images itself); if the browser blocks the tab, the file is downloaded instead. There is no default app, the result is `Ok` either way |
//!
//! Files of earlier runs (older than a day) are removed from the folder the next time one is
//! written.
//!
//! **Security.** (Opening only: [`share_file`] refuses no type.) Opening a file starts the program for its type, and on Windows and Linux an
//! executable or script may *run*. deltaui therefore refuses names with an extension from a
//! built-in list of programs and scripts ([`is_blocked_name`]: `exe`, `bat`, `cmd`, `msi`, `ps1`,
//! `vbs`, `lnk`, `sh`, `desktop`, `jar`, `AppImage`, `apk`, ...) with [`OpenError::Blocked`] on
//! every platform. This is a safety net, not a guarantee: the program for an ordinary type can
//! still have flaws, so show where a file came from. Only the last component of `name` is used;
//! an empty name, `.` and `..` are [`OpenError::InvalidName`].

use std::fmt;
use std::path::Path;

/// Why a file could not be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum OpenError {
    /// No program is set for this type (Android: `ActivityNotFoundException`; Linux: `xdg-open`
    /// missing or finding nothing). Show "no app can open this file".
    NoProgram,
    /// The type is a program or script that deltaui does not open (see the module docs).
    Blocked,
    /// The file name is empty, `.`, `..` or has a character no file name can have.
    InvalidName,
    /// This platform can't do it (opening a path on the web).
    Unsupported,
    /// Writing the file or starting the program failed.
    Io(String),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::NoProgram => f.write_str("no program can open this type of file"),
            OpenError::Blocked => f.write_str("this type of file is not opened for safety"),
            OpenError::InvalidName => f.write_str("invalid file name"),
            OpenError::Unsupported => f.write_str("not supported on this platform"),
            OpenError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for OpenError {}

/// Extensions (lowercase) of programs, scripts and installers that are never opened.
const BLOCKED: &[&str] = &[
    // Windows
    "exe",
    "com",
    "scr",
    "pif",
    "bat",
    "cmd",
    "msi",
    "msp",
    "mst",
    "ps1",
    "ps1xml",
    "psm1",
    "psd1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "wsc",
    "hta",
    "lnk",
    "url",
    "scf",
    "reg",
    "cpl",
    "dll",
    "gadget",
    "inf",
    "appx",
    "appxbundle",
    "msix",
    "msixbundle",
    "application",
    "library-ms",
    "settingcontent-ms",
    "mht",
    "chm",
    // Unix and macOS
    "sh",
    "bash",
    "zsh",
    "fish",
    "csh",
    "ksh",
    "run",
    "bin",
    "desktop",
    "appimage",
    "command",
    "app",
    "pkg",
    "dmg",
    "workflow",
    "terminal",
    "scpt",
    "scptd",
    "action",
    "tool",
    "out",
    // Java, Android, interpreters
    "jar",
    "apk",
    "xapk",
    "aab",
    "dex",
    "py",
    "pyw",
    "pl",
    "rb",
    "php",
];

/// Whether a file name's extension is on the list of programs and scripts that
/// [`open_with_default`] refuses (case-insensitive; the name may be a path).
pub fn is_blocked_name(name: &str) -> bool {
    let name = last_component(name);
    // Windows ignores trailing dots and spaces ("a.exe. " is "a.exe").
    let trimmed = name.trim_end_matches(['.', ' ']);
    match trimmed.rsplit_once('.') {
        Some((_, ext)) => BLOCKED.contains(&ext.trim().to_ascii_lowercase().as_str()),
        None => false,
    }
}

fn last_component(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or("")
}

/// The name reduced to its last path component, checked.
fn clean_name(name: &str, check_type: bool) -> Result<String, OpenError> {
    let last = last_component(name);
    if last.is_empty()
        || last == "."
        || last == ".."
        || last.chars().any(|c| c.is_control() || c == ':')
        || last.len() > 200
    {
        return Err(OpenError::InvalidName);
    }
    if check_type && is_blocked_name(last) {
        return Err(OpenError::Blocked);
    }
    Ok(last.to_owned())
}

/// The MIME type of a file name's extension, for the common types (a small table, used where the
/// system has none to ask). `None` if unknown.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn mime_for(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "txt" | "log" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "xml" => "application/xml",
        "zip" => "application/zip",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "odp" => "application/vnd.oasis.opendocument.presentation",
        _ => return None,
    })
}

/// Opens `bytes` with the system's default program for `name`'s type.
///
/// `name` keeps its extension (the type comes from it, or from `mime` if given); only its last
/// path component is used. See the docs of this file's module (the top of `open_file.rs`) for what happens on each platform and for
/// the programs and scripts that are refused ([`OpenError::Blocked`]).
pub async fn open_with_default(
    name: &str,
    mime: Option<&str>,
    bytes: Vec<u8>,
) -> Result<(), OpenError> {
    let name = clean_name(name, true)?;
    #[cfg(feature = "testing")]
    if capture::record(&name, mime, Some(bytes.clone())) {
        return Ok(());
    }
    backend::open(name, mime.map(str::to_owned), bytes, false).await
}

/// The same for a file that already exists on disk.
///
/// The file's name is checked like [`open_with_default`]'s. On the desktop the path is opened in
/// place; on Android the file is copied to the cache first (only the app can read its own
/// files). Not supported on the web ([`OpenError::Unsupported`]).
pub async fn open_path_with_default(path: &Path, mime: Option<&str>) -> Result<(), OpenError> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(OpenError::InvalidName)?;
    let name = clean_name(name, true)?;
    #[cfg(feature = "testing")]
    if capture::record(&name, mime, None) {
        return Ok(());
    }
    backend::open_path(path.to_owned(), name, mime.map(str::to_owned)).await
}

/// Shares `bytes` as a file with other apps: the system's share sheet (Android: `ACTION_SEND`
/// with a content URI; web: `navigator.share` where the browser can share files). Sharing only
/// hands the file to the app the user picks and never starts it, so, unlike
/// [`open_with_default`], no type is refused; the name is still reduced to its last component and
/// checked ([`OpenError::InvalidName`]).
///
/// Where there is no share sheet (the desktop, browsers without file sharing) it falls back to
/// [`FileDialog::save`](crate::FileDialog::save): the user chooses where to save the file (a
/// download on the web). Closing the sheet or the save dialog is `Ok`, as is a failed write
/// (`save` can't tell it from cancelling). Never returns [`OpenError::Unsupported`].
pub async fn share_file(name: &str, mime: Option<&str>, bytes: Vec<u8>) -> Result<(), OpenError> {
    let name = clean_name(name, false)?;
    #[cfg(feature = "testing")]
    if capture::record(&name, mime, Some(bytes.clone())) {
        return Ok(());
    }
    match backend::open(name.clone(), mime.map(str::to_owned), bytes.clone(), true).await {
        // No share sheet here: let the user save the file instead. Cancelling is not an error.
        Err(OpenError::Unsupported) => {
            crate::FileDialog::new().file_name(name).save(bytes).await;
            Ok(())
        }
        result => result,
    }
}

#[cfg(feature = "testing")]
pub(crate) mod capture {
    use std::cell::RefCell;

    /// A file the app asked to open: (name, mime, bytes; `None` for a path).
    pub type Opened = (String, Option<String>, Option<Vec<u8>>);

    thread_local! {
        static OPENED: RefCell<Option<Vec<Opened>>> = const { RefCell::new(None) };
    }

    /// From now on nothing is opened; the files are recorded (the harness).
    pub(crate) fn start() {
        OPENED.with_borrow_mut(|o| {
            o.get_or_insert_with(Vec::new);
        });
    }

    pub(super) fn record(name: &str, mime: Option<&str>, bytes: Option<Vec<u8>>) -> bool {
        OPENED
            .with_borrow_mut(|o| {
                o.as_mut()
                    .map(|o| o.push((name.to_owned(), mime.map(str::to_owned), bytes)))
            })
            .is_some()
    }

    pub(crate) fn opened() -> Vec<Opened> {
        OPENED.with_borrow(|o| o.clone().unwrap_or_default())
    }
}

/// A folder name no other call (or process) uses.
#[cfg(not(target_arch = "wasm32"))]
fn unique() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!(
        "{}-{nanos:x}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// Writes `bytes` to `<base>/<unique>/<name>` (the folder private to the user) and returns the
/// path. Removes what is older than a day in `base` the first time.
#[cfg(not(target_arch = "wasm32"))]
fn write_file(base: &Path, name: &str, bytes: &[u8]) -> std::io::Result<std::path::PathBuf> {
    use std::sync::Once;
    static CLEANED: Once = Once::new();
    let (dir, file) = prepare(base, name)?;
    CLEANED.call_once(|| clean_old(base, &dir));
    std::fs::write(&file, bytes)?;
    Ok(file)
}

/// Creates `<base>/<unique>` (private) and returns it with the file path inside.
#[cfg(not(target_arch = "wasm32"))]
fn prepare(base: &Path, name: &str) -> std::io::Result<(std::path::PathBuf, std::path::PathBuf)> {
    let dir = base.join(unique());
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    let file = dir.join(name);
    Ok((dir, file))
}

/// Removes the entries of `base` that are older than a day (not `keep`).
#[cfg(not(target_arch = "wasm32"))]
fn clean_old(base: &Path, keep: &Path) {
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > day);
        if old {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod backend {
    use super::*;

    fn base() -> std::path::PathBuf {
        crate::dirs::cache_dir("deltaui-open")
            .unwrap_or_else(|| std::env::temp_dir().join("deltaui-open"))
    }

    pub(super) async fn open(
        name: String,
        _mime: Option<String>,
        bytes: Vec<u8>,
        share: bool,
    ) -> Result<(), OpenError> {
        if share {
            return Err(OpenError::Unsupported);
        }
        let path = deltaui_reactive::try_unblock(move || write_file(&base(), &name, &bytes))
            .await
            .flatten()
            .map_err(|e| OpenError::Io(e.to_string()))?;
        start(&path)
    }

    pub(super) async fn open_path(
        path: std::path::PathBuf,
        _name: String,
        _mime: Option<String>,
    ) -> Result<(), OpenError> {
        let path = deltaui_reactive::try_unblock(move || std::fs::canonicalize(&path))
            .await
            .flatten()
            .map_err(|e| OpenError::Io(e.to_string()))?;
        // A link may point at something else than its name says.
        if let Some(real) = path.file_name().and_then(|n| n.to_str())
            && is_blocked_name(real)
        {
            return Err(OpenError::Blocked);
        }
        if !path.is_file() {
            return Err(OpenError::Io(format!("{} is not a file", path.display())));
        }
        start(&path)
    }

    fn start(path: &Path) -> Result<(), OpenError> {
        open::that_detached(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => OpenError::NoProgram,
            _ => OpenError::Io(e.to_string()),
        })
    }
}

#[cfg(target_os = "android")]
mod backend {
    use super::*;
    use crate::android::calls::class;

    const FILES: &str = "dev.hibas.deltaui.DeltauiFiles";

    pub(super) async fn open(
        name: String,
        mime: Option<String>,
        bytes: Vec<u8>,
        share: bool,
    ) -> Result<(), OpenError> {
        deltaui_reactive::try_unblock(move || {
            let base = base()?;
            let file =
                write_file(&base, &name, &bytes).map_err(|e| OpenError::Io(e.to_string()))?;
            start(&file, mime.as_deref(), share)
        })
        .await
        .map_err(|e| OpenError::Io(e.to_string()))?
    }

    pub(super) async fn open_path(
        path: std::path::PathBuf,
        name: String,
        mime: Option<String>,
    ) -> Result<(), OpenError> {
        deltaui_reactive::try_unblock(move || {
            let base = base()?;
            let (_, file) = prepare(&base, &name).map_err(|e| OpenError::Io(e.to_string()))?;
            std::fs::copy(&path, &file).map_err(|e| OpenError::Io(e.to_string()))?;
            start(&file, mime.as_deref(), false)
        })
        .await
        .map_err(|e| OpenError::Io(e.to_string()))?
    }

    /// The folder `DeltauiFiles` serves.
    fn base() -> Result<std::path::PathBuf, OpenError> {
        class(FILES)
            .call_string("directory", ())
            .filter(|d| !d.is_empty())
            .map(std::path::PathBuf::from)
            .ok_or_else(|| {
                OpenError::Io("deltaui's Java part (DeltauiFiles) is not available".into())
            })
    }

    fn start(file: &Path, mime: Option<&str>, share: bool) -> Result<(), OpenError> {
        let result = class(FILES).call_string(
            "open",
            (
                file.to_string_lossy().into_owned(),
                mime.unwrap_or(""),
                share,
            ),
        );
        match result.as_deref() {
            Some("ok") => Ok(()),
            Some("none") => Err(OpenError::NoProgram),
            Some("denied") => Err(OpenError::Io(
                "the file is outside the shared folder".into(),
            )),
            Some(e) => Err(OpenError::Io(e.trim_start_matches("error: ").to_owned())),
            None => Err(OpenError::Io("the call into Java failed".into())),
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod backend {
    use wasm_bindgen::JsCast;

    use super::*;

    pub(super) async fn open(
        name: String,
        mime: Option<String>,
        bytes: Vec<u8>,
        share: bool,
    ) -> Result<(), OpenError> {
        let window = web_sys::window().ok_or(OpenError::Unsupported)?;
        let type_ = mime
            .as_deref()
            .or_else(|| mime_for(&name))
            .unwrap_or("application/octet-stream");
        if share {
            return share_web(&window, &name, type_, &bytes).await;
        }
        let document = window.document().ok_or(OpenError::Unsupported)?;
        let array = js_sys::Uint8Array::from(bytes.as_slice());
        let parts = js_sys::Array::of1(&array);
        let options = web_sys::BlobPropertyBag::new();
        options.set_type(type_);
        let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
            .map_err(|e| OpenError::Io(format!("{e:?}")))?;
        let url = web_sys::Url::create_object_url_with_blob(&blob)
            .map_err(|e| OpenError::Io(format!("{e:?}")))?;
        let shown = matches!(window.open_with_url_and_target(&url, "_blank"), Ok(Some(_)));
        if !shown {
            // The browser blocked the tab (outside a click, say): download it instead.
            if let Ok(link) = document.create_element("a") {
                let link: web_sys::HtmlElement = link.unchecked_into();
                let _ = link.set_attribute("href", &url);
                let _ = link.set_attribute("download", &name);
                link.click();
            }
        }
        // The new tab needs the URL for a while; free it later.
        let revoke = url.clone();
        let cleanup = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = web_sys::Url::revoke_object_url(&revoke);
        });
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            cleanup.unchecked_ref(),
            120_000,
        );
        Ok(())
    }

    /// `navigator.share({ files })`; `Unsupported` where the browser can't share files.
    async fn share_web(
        window: &web_sys::Window,
        name: &str,
        type_: &str,
        bytes: &[u8],
    ) -> Result<(), OpenError> {
        let array = js_sys::Uint8Array::from(bytes);
        let parts = js_sys::Array::of1(&array);
        let options = web_sys::FilePropertyBag::new();
        options.set_type(type_);
        let file = web_sys::File::new_with_u8_array_sequence_and_options(&parts, name, &options)
            .map_err(|e| OpenError::Io(format!("{e:?}")))?;
        let navigator = window.navigator();
        let supported = js_sys::Reflect::has(&navigator, &"share".into()).unwrap_or(false)
            && js_sys::Reflect::has(&navigator, &"canShare".into()).unwrap_or(false);
        if !supported {
            return Err(OpenError::Unsupported);
        }
        let data = web_sys::ShareData::new();
        data.set_files(&js_sys::Array::of1(&file));
        if !navigator.can_share_with_data(&data) {
            return Err(OpenError::Unsupported);
        }
        match wasm_bindgen_futures::JsFuture::from(navigator.share_with_data(&data)).await {
            Ok(_) => Ok(()),
            Err(e) => {
                let name = js_sys::Reflect::get(&e, &"name".into())
                    .ok()
                    .and_then(|n| n.as_string());
                match name.as_deref() {
                    // The user closed the sheet.
                    Some("AbortError") => Ok(()),
                    Some("NotAllowedError") => Err(OpenError::Io(
                        "the browser only shares after a click or tap".into(),
                    )),
                    _ => Err(OpenError::Io(format!("{e:?}"))),
                }
            }
        }
    }

    pub(super) async fn open_path(
        _path: std::path::PathBuf,
        _name: String,
        _mime: Option<String>,
    ) -> Result<(), OpenError> {
        Err(OpenError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_programs_and_scripts() {
        for name in [
            "a.exe",
            "A.EXE",
            "run.sh",
            "x.AppImage",
            "evil.exe.",
            "evil.exe ",
            "m.msi",
            "t.ps1",
            "d.desktop",
            "x.JAR",
            "dir/sub/a.bat",
            "dir\\a.cmd",
            "x.lnk",
            "x.apk",
        ] {
            assert!(is_blocked_name(name), "{name}");
        }
        for name in [
            "a.pdf",
            "photo.jpg",
            "notes",
            "exe",
            "a.exe.txt",
            ".bashrc",
            "x.docx",
        ] {
            assert!(!is_blocked_name(name), "{name}");
        }
    }

    #[test]
    fn names_are_reduced_and_checked() {
        assert_eq!(
            clean_name("../../etc/passwd.txt", true).unwrap(),
            "passwd.txt"
        );
        assert_eq!(clean_name("C:\\x\\y.pdf", true).unwrap(), "y.pdf");
        assert_eq!(clean_name("", true), Err(OpenError::InvalidName));
        assert_eq!(clean_name(".", true), Err(OpenError::InvalidName));
        assert_eq!(clean_name("..", true), Err(OpenError::InvalidName));
        assert_eq!(clean_name("a/..", true), Err(OpenError::InvalidName));
        assert_eq!(clean_name("a/", true), Err(OpenError::InvalidName));
        assert_eq!(clean_name("a\0b.pdf", true), Err(OpenError::InvalidName));
        assert_eq!(clean_name("x/setup.exe", true), Err(OpenError::Blocked));
        assert_eq!(clean_name("x/setup.exe", false).unwrap(), "setup.exe");
    }

    #[test]
    fn same_name_does_not_collide() {
        let base = std::env::temp_dir().join(format!("deltaui-open-test-{}", unique()));
        let a = write_file(&base, "a.txt", b"one").unwrap();
        let b = write_file(&base, "a.txt", b"two").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read(&a).unwrap(), b"one");
        assert_eq!(std::fs::read(&b).unwrap(), b"two");
        let _ = std::fs::remove_dir_all(base);
    }
}
