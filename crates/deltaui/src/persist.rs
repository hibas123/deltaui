//! State that survives the app being closed, or killed in the background (Android).
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! // A signal that starts with the value it had last time:
//! let name = persisted("name", String::from("Ada"));
//! let volume = persisted("volume", 0.4);
//!
//! // Or bind an existing signal:
//! let tab = signal(0usize);
//! persist("tab", tab);
//! # }; }
//! ```
//!
//! The values are kept in a small file in the app's private data directory (Android: the
//! app's internal storage; Linux: `$XDG_STATE_HOME`; Windows: `%APPDATA%`; macOS: Application
//! Support) and in `localStorage` on the web. The file is named after the app's title. Changes
//! are written shortly after they happen, and again when the app goes to the background or
//! exits, so a process killed by Android loses nothing.
//!
//! A saved value that can't be read back (the type changed) is ignored.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::time::Duration;

use deltaui_reactive::{Owner, Signal, effect, sleep, spawn_local};

/// How long after a change the values are written.
const SAVE_AFTER: Duration = Duration::from_millis(400);

/// A value that can be saved as text.
pub trait Persist: Sized {
    /// The text to save.
    fn encode(&self) -> String;
    /// The value for saved text, `None` if it doesn't fit.
    fn decode(text: &str) -> Option<Self>;
}

macro_rules! persist_parse {
    ($($t:ty),*) => {$(
        impl Persist for $t {
            fn encode(&self) -> String {
                self.to_string()
            }
            fn decode(text: &str) -> Option<Self> {
                text.parse().ok()
            }
        }
    )*};
}
persist_parse!(
    bool, i8, i16, i32, i64, isize, u8, u16, u32, u64, usize, f32, f64
);

impl Persist for String {
    fn encode(&self) -> String {
        self.clone()
    }
    fn decode(text: &str) -> Option<Self> {
        Some(text.to_owned())
    }
}

impl<T: Persist> Persist for Option<T> {
    fn encode(&self) -> String {
        match self {
            Some(v) => format!("some:{}", v.encode()),
            None => "none".into(),
        }
    }
    fn decode(text: &str) -> Option<Self> {
        match text.strip_prefix("some:") {
            Some(rest) => T::decode(rest).map(Some),
            None => (text == "none").then_some(None),
        }
    }
}

/// A signal that starts with the value saved under `key` (or `initial`), and saves every
/// change.
pub fn persisted<T: Persist + Clone + PartialEq + 'static>(
    key: impl Into<String>,
    initial: T,
) -> Signal<T> {
    let key = key.into();
    let value = get(&key)
        .and_then(|text| T::decode(&text))
        .unwrap_or(initial);
    let signal = Signal::new(value);
    persist(key, signal);
    signal
}

/// Saves every change of `signal` under `key` and restores the saved value now.
pub fn persist<T: Persist + Clone + PartialEq + 'static>(
    key: impl Into<String>,
    signal: Signal<T>,
) {
    let key = key.into();
    if let Some(value) = get(&key).and_then(|text| T::decode(&text)) {
        signal.set_if_changed(value);
    }
    effect(move || set(&key, signal.get().encode()));
}

/// Writes unsaved values now. Called when the app goes to the background and when it exits.
pub fn flush() {
    STORE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.dirty {
            return;
        }
        s.dirty = false;
        let text = serialize(&s.values);
        s.backend().save(&text);
    });
}

/// Names the app's storage (its title); called before the first value is read.
pub(crate) fn set_app_id(id: &str) {
    STORE.with(|s| s.borrow_mut().app_id = id.to_owned());
}

// --- MARK: Store

struct Store {
    app_id: String,
    values: BTreeMap<String, String>,
    loaded: bool,
    dirty: bool,
    backend: Option<Box<dyn Backend>>,
}

impl Store {
    fn backend(&mut self) -> &dyn Backend {
        if self.backend.is_none() {
            self.backend = Some(default_backend(&self.app_id));
        }
        self.backend.as_deref().unwrap()
    }

    fn load(&mut self) {
        if !self.loaded {
            self.loaded = true;
            if let Some(text) = self.backend().load() {
                self.values = parse(&text);
            }
        }
    }
}

thread_local! {
    static STORE: RefCell<Store> = const { RefCell::new(Store {
        app_id: String::new(),
        values: BTreeMap::new(),
        loaded: false,
        dirty: false,
        backend: None,
    }) };
    static SAVE_QUEUED: Cell<bool> = const { Cell::new(false) };
    static SAVE_OWNER: Owner = Owner::new_root();
}

fn get(key: &str) -> Option<String> {
    STORE.with(|s| {
        let mut s = s.borrow_mut();
        s.load();
        s.values.get(key).cloned()
    })
}

fn set(key: &str, value: String) {
    let changed = STORE.with(|s| {
        let mut s = s.borrow_mut();
        s.load();
        if s.values.get(key) == Some(&value) {
            return false;
        }
        s.values.insert(key.to_owned(), value);
        s.dirty = true;
        true
    });
    if changed && !SAVE_QUEUED.with(|q| q.replace(true)) {
        // Under an owner of its own: the task must outlive the effect that changed a value
        // (and the owner must stay alive, or the task is cancelled with it).
        SAVE_OWNER.with(|owner| {
            owner.with(|| {
                spawn_local(async {
                    sleep(SAVE_AFTER).await;
                    SAVE_QUEUED.with(|q| q.set(false));
                    flush();
                });
            });
        });
    }
}

// --- MARK: Crash loops

/// The key under which the start times of runs that haven't proven healthy yet are kept.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const STARTS_KEY: &str = "\u{1}starts";
/// A run that lives this long is healthy, and its start is forgotten.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const HEALTHY_AFTER: Duration = Duration::from_secs(10);
/// Starts older than this don't count towards a loop.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const LOOP_WINDOW: u64 = 60;
/// This many unhealthy starts in the window make the next start a "clean" one.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const LOOP_STARTS: usize = 2;

/// Whether `starts` (unix seconds of earlier runs that died young) look like a crash loop at `now`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn is_crash_loop(starts: &[u64], now: u64) -> bool {
    starts
        .iter()
        .filter(|&&t| now.saturating_sub(t) <= LOOP_WINDOW)
        .count()
        >= LOOP_STARTS
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Called when a run starts, before anything reads a saved value. If the last runs died within
/// seconds of starting, the saved values are dropped: an app that panics on its own saved state
/// (and that Android restarts again and again) starts from scratch instead. Returns `true` then.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn begin_run() -> bool {
    let now = unix_now();
    let looping = STORE.with(|s| {
        let mut s = s.borrow_mut();
        s.load();
        let mut starts: Vec<u64> = s
            .values
            .get(STARTS_KEY)
            .map(|v| v.split(',').filter_map(|t| t.parse().ok()).collect())
            .unwrap_or_default();
        let looping = is_crash_loop(&starts, now);
        if looping {
            s.values.clear();
            starts.clear();
        }
        starts.retain(|&t| now.saturating_sub(t) <= LOOP_WINDOW);
        starts.push(now);
        let text = starts
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        s.values.insert(STARTS_KEY.to_owned(), text);
        // Now, not shortly: the point is to survive a crash in the next moments.
        let text = serialize(&s.values);
        s.backend().save(&text);
        s.dirty = false;
        looping
    });
    if looping {
        crate::crash::diag_line(format_args!(
            "deltaui: the last runs crashed right after starting; starting without the saved state"
        ));
    }
    SAVE_OWNER.with(|owner| {
        owner.with(|| {
            spawn_local(async {
                sleep(HEALTHY_AFTER).await;
                STORE.with(|s| {
                    let mut s = s.borrow_mut();
                    if s.values.remove(STARTS_KEY).is_some() {
                        s.dirty = true;
                    }
                });
                flush();
            });
        });
    });
    looping
}

// --- MARK: Text format

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn serialize(values: &BTreeMap<String, String>) -> String {
    values
        .iter()
        .map(|(k, v)| format!("{}\t{}\n", escape(k), escape(v)))
        .collect()
}

fn parse(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(k, v)| (unescape(k), unescape(v)))
        .collect()
}

// --- MARK: Backends

trait Backend {
    fn load(&self) -> Option<String>;
    fn save(&self, text: &str);
}

/// Keeps everything in memory (tests).
#[cfg(feature = "testing")]
struct Memory(RefCell<Option<String>>);

#[cfg(feature = "testing")]
impl Backend for Memory {
    fn load(&self) -> Option<String> {
        self.0.borrow().clone()
    }
    fn save(&self, text: &str) {
        *self.0.borrow_mut() = Some(text.to_owned());
    }
}

/// For the test harness: nothing is written to disk. The saved text survives a
/// [`simulate_restart`].
#[cfg(feature = "testing")]
pub(crate) fn use_memory_backend() {
    STORE.with(|s| {
        let mut s = s.borrow_mut();
        if s.backend.is_none() {
            s.backend = Some(Box::new(Memory(RefCell::new(None))));
        }
    });
}

/// The text in the backend right now (what a new process would find). (Tests.)
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn saved_text() -> Option<String> {
    STORE.with(|s| s.borrow_mut().backend().load())
}

/// Forgets the values in memory, as a new process would start without them: they are read
/// from the backend again. (Tests.)
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn simulate_restart() {
    flush();
    STORE.with(|s| {
        let mut s = s.borrow_mut();
        s.values.clear();
        s.loaded = false;
    });
}

#[cfg(not(target_arch = "wasm32"))]
struct File(Option<std::path::PathBuf>);

#[cfg(not(target_arch = "wasm32"))]
impl Backend for File {
    fn load(&self) -> Option<String> {
        std::fs::read_to_string(self.0.as_ref()?).ok()
    }

    fn save(&self, text: &str) {
        let Some(path) = &self.0 else {
            return;
        };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // Write beside it and rename, so a kill in between leaves the old file intact.
            let temp = path.with_extension("tmp");
            std::fs::write(&temp, text)?;
            std::fs::rename(&temp, path)
        };
        if let Err(error) = write() {
            tracing::warn!(%error, ?path, "saving app state failed");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn default_backend(app_id: &str) -> Box<dyn Backend> {
    Box::new(File(state_file(app_id)))
}

#[cfg(not(target_arch = "wasm32"))]
fn state_file(app_id: &str) -> Option<std::path::PathBuf> {
    use std::path::PathBuf;

    let name: String = app_id
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let name = if name.is_empty() {
        "app".to_owned()
    } else {
        name
    };

    #[cfg(target_os = "android")]
    let base: Option<PathBuf> = crate::android::app()
        .and_then(|app| app.internal_data_path())
        .map(|dir| dir.join("state"));
    #[cfg(not(target_os = "android"))]
    let base: Option<PathBuf> = {
        let env = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        if cfg!(windows) {
            env("APPDATA")
        } else if cfg!(target_os = "macos") {
            env("HOME").map(|h| h.join("Library/Application Support"))
        } else {
            env("XDG_STATE_HOME").or_else(|| env("HOME").map(|h| h.join(".local/state")))
        }
    };
    Some(base?.join(name).join("state.txt"))
}

#[cfg(target_arch = "wasm32")]
struct LocalStorage(String);

#[cfg(target_arch = "wasm32")]
impl Backend for LocalStorage {
    fn load(&self) -> Option<String> {
        web_sys::window()?
            .local_storage()
            .ok()??
            .get_item(&self.0)
            .ok()?
    }

    fn save(&self, text: &str) {
        if let Some(Ok(Some(storage))) = web_sys::window().map(|w| w.local_storage()) {
            let _ = storage.set_item(&self.0, text);
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn default_backend(app_id: &str) -> Box<dyn Backend> {
    Box::new(LocalStorage(format!("deltaui:{app_id}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_survives_escaping() {
        let mut values = BTreeMap::new();
        values.insert("a\tb".to_owned(), "line1\nline2\\end".to_owned());
        values.insert("plain".to_owned(), String::new());
        assert_eq!(parse(&serialize(&values)), values);
    }

    #[test]
    fn quick_deaths_in_a_row_are_a_crash_loop() {
        assert!(!is_crash_loop(&[], 1000));
        assert!(!is_crash_loop(&[990], 1000));
        assert!(is_crash_loop(&[990, 995], 1000));
        // Old starts don't count.
        assert!(!is_crash_loop(&[100, 995], 1000));
    }

    #[test]
    fn values_round_trip() {
        assert_eq!(f64::decode(&0.25f64.encode()), Some(0.25));
        assert_eq!(bool::decode("true"), Some(true));
        assert_eq!(Option::<i32>::decode(&Some(3).encode()), Some(Some(3)));
        assert_eq!(Option::<i32>::decode(&None::<i32>.encode()), Some(None));
        assert_eq!(i32::decode("not a number"), None);
    }
}
