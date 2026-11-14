//! Where an app keeps its files: data, configuration, cache.
//!
//! One answer on every platform, so apps don't branch on `cfg(target_os)` or ask Java for
//! `getFilesDir()`:
//!
//! | | data | config | cache |
//! |---|---|---|---|
//! | Linux | `$XDG_DATA_HOME` or `~/.local/share` | `$XDG_CONFIG_HOME` or `~/.config` | `$XDG_CACHE_HOME` or `~/.cache` |
//! | macOS | `~/Library/Application Support` | same | `~/Library/Caches` |
//! | Windows | `%APPDATA%` | `%APPDATA%` | `%LOCALAPPDATA%` |
//! | Android | the app's private `files` directory | `files/config` | `files/cache` |
//! | Web | none | none | none |
//!
//! Each function appends `app`, so `data_dir("notes")` is `~/.local/share/notes` on Linux (not on
//! Android, where the directory already belongs to the app). The directory is not created. On
//! Android call [`android::init`](crate::android::init) first.

use std::path::PathBuf;

/// The directory for the app's own data (databases, downloads, anything the user would miss).
pub fn data_dir(app: &str) -> Option<PathBuf> {
    base(Kind::Data).map(|dir| per_app(dir, app))
}

/// The directory for the app's configuration.
pub fn config_dir(app: &str) -> Option<PathBuf> {
    base(Kind::Config).map(|dir| per_app(dir, app))
}

/// The directory for files that can be fetched or computed again.
pub fn cache_dir(app: &str) -> Option<PathBuf> {
    base(Kind::Cache).map(|dir| per_app(dir, app))
}

#[cfg(target_os = "android")]
fn per_app(dir: PathBuf, _app: &str) -> PathBuf {
    dir
}

#[cfg(not(target_os = "android"))]
fn per_app(dir: PathBuf, app: &str) -> PathBuf {
    dir.join(app)
}

#[derive(Clone, Copy)]
enum Kind {
    Data,
    Config,
    Cache,
}

#[cfg(target_arch = "wasm32")]
fn base(_: Kind) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "android")]
fn base(kind: Kind) -> Option<PathBuf> {
    let files = crate::android::app()?.internal_data_path()?;
    Some(match kind {
        Kind::Data => files,
        Kind::Config => files.join("config"),
        Kind::Cache => files.join("cache"),
    })
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn base(kind: Kind) -> Option<PathBuf> {
    let env = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let home = || env("HOME");
    if cfg!(windows) {
        match kind {
            Kind::Cache => env("LOCALAPPDATA").or_else(|| env("APPDATA")),
            _ => env("APPDATA"),
        }
    } else if cfg!(target_os = "macos") {
        let library = home()?.join("Library");
        Some(match kind {
            Kind::Cache => library.join("Caches"),
            _ => library.join("Application Support"),
        })
    } else {
        match kind {
            Kind::Data => env("XDG_DATA_HOME").or_else(|| home().map(|h| h.join(".local/share"))),
            Kind::Config => env("XDG_CONFIG_HOME").or_else(|| home().map(|h| h.join(".config"))),
            Kind::Cache => env("XDG_CACHE_HOME").or_else(|| home().map(|h| h.join(".cache"))),
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_app_name_is_appended() {
        // Only reads the environment: whatever it is, the last component is the app.
        if let Some(dir) = data_dir("notes") {
            assert!(dir.ends_with("notes"));
        }
        if let (Some(a), Some(b)) = (config_dir("x"), cache_dir("x")) {
            assert_ne!(a, b);
        }
    }
}
