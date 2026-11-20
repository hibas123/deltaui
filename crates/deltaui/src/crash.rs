//! Crash reports: the last log lines, kept in memory, written to a file when the app crashes.
//!
//! Nothing is written while the app runs. [`install`] (or [`App::crash_reports`](crate::App::crash_reports))
//! keeps the last ~256 KB of log lines in a ring buffer in memory and sets up what writes it
//! to `<dir>/crash-<time>-<pid>.txt` when the process dies:
//!
//! | | caught |
//! |---|---|
//! | a Rust panic (any thread) | yes: message, location, backtrace, recent log |
//! | a native crash: `SIGSEGV`, `SIGBUS`, `SIGILL`, `SIGFPE`, `SIGABRT` (Linux, Android, macOS) | yes: signal, fault address, recent log, then a backtrace on a best-effort basis. The previous handler is called afterwards (Rust's stack overflow message, Android's tombstone) |
//! | a native crash on Windows | not yet (panics only) |
//! | the web | not yet |
//! | being killed from outside (OOM killer, `SIGKILL`, Android reclaiming the app), a hang, power loss | no: nothing runs |
//!
//! What goes into the ring: `tracing` events of `INFO` and above (when [`install`] could set
//! the global subscriber; with a subscriber of your own, forward events with [`record`]), the
//! diagnostics deltaui prints itself, and [`note`]s from the app.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! use deltaui::crash;
//! // At startup: reports of the last run, then start collecting for this one.
//! # let dir = std::env::temp_dir();
//! crash::install(dir);
//! crash::set_info("version", "1.4.2");
//! for report in crash::pending() {
//!     let text = report.text().unwrap_or_default();
//!     // ... offer to send it, then:
//!     report.dismiss();
//! }
//! crash::note("opened the project");
//! ```
//!
//! A report is plain text. The signal path takes care to use only calls that are safe in a
//! signal handler for the log part (a preallocated buffer, `open` and `write`); the backtrace
//! after it allocates, which is not safe, and is skipped if the process is already damaged.

use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime};

/// How much log the ring keeps.
const RING_BYTES: usize = 256 * 1024;
/// One line is cut to this many bytes.
const MAX_LINE: usize = 2048;
/// Reports kept in the directory (the oldest are deleted when [`install`] runs).
const KEEP_REPORTS: usize = 10;

/// The ring: a preallocated buffer that is never freed, so a signal handler can read it.
struct Ring {
    buf: *mut u8,
    /// Bytes written so far, ever (the buffer position is this modulo its size).
    head: AtomicUsize,
    /// Only for the writers among each other; readers never take it.
    lock: Mutex<()>,
}

// The buffer is written under `lock` and read by copying (a read that races a write sees at
// worst a torn line).
unsafe impl Sync for Ring {}
unsafe impl Send for Ring {}

impl Ring {
    fn new() -> Ring {
        let buf = Box::leak(vec![0u8; RING_BYTES].into_boxed_slice()).as_mut_ptr();
        Ring {
            buf,
            head: AtomicUsize::new(0),
            lock: Mutex::new(()),
        }
    }

    /// Appends `line` and a newline.
    fn push(&self, line: &[u8]) {
        let line = &line[..line.len().min(MAX_LINE)];
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut head = self.head.load(Ordering::Relaxed);
        for mut rest in [line, b"\n"] {
            while !rest.is_empty() {
                let at = head % RING_BYTES;
                let n = rest.len().min(RING_BYTES - at);
                // SAFETY: `at + n <= RING_BYTES`, and writers are serialized by the lock.
                unsafe { std::ptr::copy_nonoverlapping(rest.as_ptr(), self.buf.add(at), n) };
                head += n;
                rest = &rest[n..];
            }
        }
        self.head.store(head, Ordering::Release);
    }

    /// Hands the kept bytes, oldest first, to `out` (in pieces). Takes no lock and allocates
    /// nothing: it is called from signal handlers.
    fn read(&self, out: &mut dyn FnMut(&[u8])) {
        let head = self.head.load(Ordering::Acquire);
        let (mut at, mut left) = if head <= RING_BYTES {
            (0, head)
        } else {
            // Full: the oldest byte is where the next one goes. It is probably in the middle
            // of a line, so start after the next newline.
            let start = head % RING_BYTES;
            let skip = self.first_newline(start, RING_BYTES).map_or(0, |n| n + 1);
            ((start + skip) % RING_BYTES, RING_BYTES - skip)
        };
        let mut chunk = [0u8; 512];
        while left > 0 {
            let n = left.min(chunk.len()).min(RING_BYTES - at);
            // SAFETY: `at + n <= RING_BYTES`. A copy, so a writer running meanwhile does no harm
            // beyond a torn line.
            unsafe { std::ptr::copy_nonoverlapping(self.buf.add(at), chunk.as_mut_ptr(), n) };
            out(&chunk[..n]);
            at = (at + n) % RING_BYTES;
            left -= n;
        }
    }

    /// Distance from `start` to the first newline within `len` bytes (wrapping).
    fn first_newline(&self, start: usize, len: usize) -> Option<usize> {
        (0..len).find(|i| {
            // SAFETY: the index is below `RING_BYTES`.
            unsafe { *self.buf.add((start + i) % RING_BYTES) == b'\n' }
        })
    }
}

struct State {
    ring: Ring,
    dir: PathBuf,
    path: PathBuf,
    #[cfg(unix)]
    path_c: std::ffi::CString,
    start: Instant,
    /// The report's header, rendered; replaced (and the old one leaked) by [`set_info`].
    header: AtomicPtr<String>,
    info: Mutex<Vec<(String, String)>>,
    /// Set while a report is being written (a crash inside the dump must not start another).
    dumping: AtomicBool,
}

static STATE: OnceLock<&'static State> = OnceLock::new();

fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Starts collecting. Reports are written to `dir` (created; at most ten are kept, the oldest
/// go). Returns `false` where there is nothing to do (the web) and `true` otherwise, also when
/// it is already installed. Call it once, early; [`App::crash_reports`](crate::App::crash_reports)
/// does it with the app's data directory.
pub fn install(dir: impl Into<PathBuf>) -> bool {
    if cfg!(target_arch = "wasm32") {
        return false;
    }
    if STATE.get().is_some() {
        return true;
    }
    let dir = dir.into();
    let _ = std::fs::create_dir_all(&dir);
    prune(&dir);
    let path = dir.join(format!("crash-{}-{}.txt", unix_secs(), std::process::id()));
    let state: &'static State = Box::leak(Box::new(State {
        ring: Ring::new(),
        #[cfg(unix)]
        path_c: {
            use std::os::unix::ffi::OsStrExt;
            std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap_or_default()
        },
        dir,
        path,
        start: Instant::now(),
        header: AtomicPtr::new(std::ptr::null_mut()),
        info: Mutex::new(Vec::new()),
        dumping: AtomicBool::new(false),
    }));
    if STATE.set(state).is_err() {
        return true;
    }
    render_header(state);
    install_panic_hook();
    // An app with a subscriber of its own keeps it; it forwards with `record`.
    let _ = tracing::subscriber::set_global_default(Capture);
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
    signals::install();
    true
}

/// Adds a line to the header of reports (the app's version, the renderer, ...). A later call
/// with the same key replaces the value.
pub fn set_info(key: &str, value: &str) {
    let Some(state) = STATE.get() else { return };
    // One line each.
    let value = value.replace(['\n', '\r'], " ");
    {
        let mut info = state.info.lock().unwrap_or_else(|e| e.into_inner());
        match info.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = value,
            None => info.push((key.to_string(), value)),
        }
    }
    render_header(state);
}

fn render_header(state: &State) {
    let mut text = String::new();
    let _ = writeln!(text, "deltaui: {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        text,
        "system: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let _ = writeln!(text, "process: {}", std::process::id());
    let _ = writeln!(text, "started: {} (unix seconds)", unix_secs());
    for (key, value) in state.info.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        let _ = writeln!(text, "{key}: {value}");
    }
    // The old header is leaked: a signal handler may be reading it, and it is a few hundred bytes.
    state
        .header
        .store(Box::into_raw(Box::new(text)), Ordering::Release);
}

/// Adds a line of the app's own to the ring ("opened the project").
pub fn note(message: impl fmt::Display) {
    record_line(format_args!("NOTE {message}"));
}

/// Adds a `tracing` event to the ring. For an app that has its own `tracing` subscriber and
/// forwards events from a layer; with deltaui's own subscriber this happens by itself.
pub fn record(level: tracing::Level, target: &str, message: &str) {
    record_line(format_args!("{level:<5} {target}: {message}"));
}

/// The diagnostics deltaui prints itself: to stderr and into the ring.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn diag_line(args: fmt::Arguments) {
    // stderr goes nowhere on Android: logcat, which also puts the line into the ring.
    #[cfg(target_os = "android")]
    crate::android::log(&args.to_string());
    #[cfg(not(target_os = "android"))]
    {
        eprintln!("{args}");
        record_line(format_args!("DIAG  {args}"));
    }
}

#[cfg_attr(target_arch = "wasm32", allow(unused_macros))]
macro_rules! diag {
    ($($arg:tt)*) => { $crate::crash::diag_line(format_args!($($arg)*)) };
}
#[cfg_attr(target_arch = "wasm32", allow(unused_imports))]
pub(crate) use diag;

fn record_line(args: fmt::Arguments) {
    let Some(state) = STATE.get() else { return };
    let mut line = String::with_capacity(128);
    let _ = write!(line, "+{:>9.3}s ", state.start.elapsed().as_secs_f64());
    let _ = line.write_fmt(args);
    state.ring.push(line.as_bytes());
}

// ---- what the reports hold ------------------------------------------------------------------

/// Writes a whole report through `sink`: header, why, the log. The backtrace follows through
/// `backtrace` (called last).
fn write_report(
    state: &State,
    reason: &dyn Fn(&mut dyn FnMut(&[u8])),
    sink: &mut dyn FnMut(&[u8]),
    backtrace: &dyn Fn() -> String,
) {
    sink(b"=== deltaui crash report ===\n");
    let header = state.header.load(Ordering::Acquire);
    if !header.is_null() {
        // SAFETY: headers are leaked, never freed.
        sink(unsafe { &*header }.as_bytes());
    }
    let mut uptime = StackBuf::<48>::new();
    let _ = writeln!(
        uptime,
        "uptime: {:.3}s",
        state.start.elapsed().as_secs_f64()
    );
    sink(uptime.as_bytes());
    reason(sink);
    sink(b"\n--- the last log lines (oldest first) ---\n");
    state.ring.read(sink);
    sink(b"\n--- backtrace ---\n");
    sink(backtrace().as_bytes());
    sink(b"\n");
}

/// A fixed-size text buffer on the stack, for formatting inside a signal handler.
struct StackBuf<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }
    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl<const N: usize> fmt::Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let n = s.len().min(N - self.len);
        self.bytes[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(state) = STATE.get()
            && !state.dumping.swap(true, Ordering::SeqCst)
        {
            let thread = std::thread::current();
            let name = thread.name().unwrap_or("<unnamed>").to_string();
            let text = info.to_string();
            let reason = move |sink: &mut dyn FnMut(&[u8])| {
                sink(format!("reason: panic on thread '{name}'\n{text}\n").as_bytes());
            };
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&state.path)
            {
                use std::io::Write;
                write_report(
                    state,
                    &reason,
                    &mut |bytes| {
                        let _ = file.write_all(bytes);
                    },
                    &|| std::backtrace::Backtrace::force_capture().to_string(),
                );
                let _ = file.flush();
            }
            // A panic that the app catches is not the end: the next one is written too.
            state.dumping.store(false, Ordering::SeqCst);
        }
        previous(info);
    }));
}

// ---- tracing --------------------------------------------------------------------------------

/// The subscriber [`install`] sets when there is none yet: INFO and above go into the ring.
struct Capture;

impl tracing::Subscriber for Capture {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() <= tracing::Level::INFO
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        tracing::span::Id::from_u64(NEXT.fetch_add(1, Ordering::Relaxed) as u64)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        struct Fields(String);
        impl tracing::field::Visit for Fields {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
                if field.name() == "message" {
                    let _ = write!(self.0, "{value:?}");
                } else {
                    let _ = write!(self.0, " {}={value:?}", field.name());
                }
            }
        }
        let mut fields = Fields(String::new());
        event.record(&mut fields);
        let meta = event.metadata();
        record(*meta.level(), meta.target(), fields.0.trim_start());
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

// ---- native crashes -------------------------------------------------------------------------

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
mod signals {
    use super::*;
    use std::cell::UnsafeCell;
    use std::ffi::{c_int, c_void};

    const SIGNALS: [c_int; 5] = [
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGFPE,
        libc::SIGABRT,
    ];

    /// The handlers that were there before ours, to be called after it.
    struct Olds(UnsafeCell<[libc::sigaction; SIGNALS.len()]>);
    // Written once, before the handlers are installed.
    unsafe impl Sync for Olds {}
    static OLDS: Olds = Olds(UnsafeCell::new(unsafe { std::mem::zeroed() }));

    pub(super) fn install() {
        unsafe {
            // A stack of its own for this thread, big enough for the backtrace (std's is a few
            // KB): a stack overflow can still run the handler. Other threads keep theirs, so
            // on them a crash gets the log but may lose the backtrace.
            let size = 512 * 1024;
            let stack = Box::leak(vec![0u8; size].into_boxed_slice());
            let alt = libc::stack_t {
                ss_sp: stack.as_mut_ptr().cast(),
                ss_flags: 0,
                ss_size: size,
            };
            libc::sigaltstack(&alt, std::ptr::null_mut());
            let olds = &mut *OLDS.0.get();
            for (i, &sig) in SIGNALS.iter().enumerate() {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = on_signal as *const () as usize;
                action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
                libc::sigemptyset(&mut action.sa_mask);
                libc::sigaction(sig, &action, &mut olds[i]);
            }
        }
    }

    fn name(sig: c_int) -> &'static str {
        match sig {
            libc::SIGSEGV => "SIGSEGV (invalid memory access)",
            libc::SIGBUS => "SIGBUS (bus error)",
            libc::SIGILL => "SIGILL (illegal instruction)",
            libc::SIGFPE => "SIGFPE (arithmetic error)",
            libc::SIGABRT => "SIGABRT (abort)",
            _ => "signal",
        }
    }

    extern "C" fn on_signal(sig: c_int, info: *mut libc::siginfo_t, context: *mut c_void) {
        if let Some(state) = STATE.get()
            && !state.dumping.swap(true, Ordering::SeqCst)
        {
            dump(state, sig, info);
        }
        // Whoever was there before gets it too (Rust's stack overflow message, Android's
        // tombstone); with none, the default action runs when we return.
        let Some(i) = SIGNALS.iter().position(|s| *s == sig) else {
            return;
        };
        unsafe {
            let old = &(*OLDS.0.get())[i];
            match old.sa_sigaction {
                libc::SIG_DFL | libc::SIG_IGN => {
                    libc::signal(sig, libc::SIG_DFL);
                }
                handler if old.sa_flags & libc::SA_SIGINFO != 0 => {
                    let handler: extern "C" fn(c_int, *mut libc::siginfo_t, *mut c_void) =
                        std::mem::transmute(handler);
                    handler(sig, info, context);
                }
                handler => {
                    let handler: extern "C" fn(c_int) = std::mem::transmute(handler);
                    handler(sig);
                }
            }
        }
    }

    fn dump(state: &State, sig: c_int, info: *mut libc::siginfo_t) {
        unsafe {
            let fd = libc::open(
                state.path_c.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND,
                0o600 as libc::c_uint,
            );
            if fd < 0 {
                return;
            }
            let mut sink = |bytes: &[u8]| {
                let mut rest = bytes;
                while !rest.is_empty() {
                    let n = libc::write(fd, rest.as_ptr().cast(), rest.len());
                    if n <= 0 {
                        break;
                    }
                    rest = &rest[n as usize..];
                }
            };
            let reason = |sink: &mut dyn FnMut(&[u8])| {
                let mut text = StackBuf::<160>::new();
                let _ = write!(text, "reason: {}", name(sig));
                if !info.is_null() && matches!(sig, libc::SIGSEGV | libc::SIGBUS) {
                    let _ = write!(text, ", address {:#x}", (*info).si_addr() as usize);
                }
                let _ = text.write_str("\n");
                sink(text.as_bytes());
            };
            // The log is written before the backtrace is attempted: that allocates, which
            // may fail if the crash was the allocator's.
            write_report(state, &reason, &mut sink, &|| {
                std::backtrace::Backtrace::force_capture().to_string()
            });
            libc::close(fd);
        }
    }
}

// ---- finding the reports --------------------------------------------------------------------

/// A report of an earlier run, found by [`pending`].
#[derive(Clone, Debug)]
pub struct CrashReport {
    /// The file.
    pub path: PathBuf,
    /// When it was written.
    pub time: SystemTime,
}

impl CrashReport {
    /// The text of the report.
    pub fn text(&self) -> std::io::Result<String> {
        std::fs::read(&self.path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Deletes the report (after it was sent, or the user said no).
    pub fn dismiss(&self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn reports_in(dir: &Path) -> Vec<CrashReport> {
    let mut reports: Vec<CrashReport> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("crash-") && name.ends_with(".txt")
        })
        .filter_map(|entry| {
            let time = entry.metadata().ok()?.modified().ok()?;
            Some(CrashReport {
                path: entry.path(),
                time,
            })
        })
        .collect();
    reports.sort_by_key(|r| std::cmp::Reverse(r.time));
    reports
}

/// The reports of earlier runs, newest first. Empty before [`install`].
pub fn pending() -> Vec<CrashReport> {
    STATE.get().map_or_else(Vec::new, |s| reports_in(&s.dir))
}

fn prune(dir: &Path) {
    for old in reports_in(dir).into_iter().skip(KEEP_REPORTS - 1) {
        old.dismiss();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(ring: &Ring) -> String {
        let mut out = Vec::new();
        ring.read(&mut |bytes| out.extend_from_slice(bytes));
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn the_ring_keeps_lines_in_order() {
        let ring = Ring::new();
        ring.push(b"one");
        ring.push(b"two");
        assert_eq!(text_of(&ring), "one\ntwo\n");
    }

    #[test]
    fn a_full_ring_drops_the_oldest_lines_and_starts_on_a_line() {
        let ring = Ring::new();
        let line = "x".repeat(99);
        let total = RING_BYTES / 100 * 3;
        for i in 0..total {
            ring.push(format!("{i:05} {line}").as_bytes());
        }
        let text = text_of(&ring);
        assert!(text.len() <= RING_BYTES);
        assert!(text.len() > RING_BYTES - 200, "nearly all of it is kept");
        // The newest line is there, and every line is whole.
        assert!(text.ends_with(&format!("{:05} {line}\n", total - 1)));
        for l in text.lines() {
            assert_eq!(l.len(), 105, "a torn line: {l:?}");
        }
    }

    #[test]
    fn a_long_line_is_cut() {
        let ring = Ring::new();
        ring.push(&vec![b'a'; MAX_LINE * 3]);
        assert_eq!(text_of(&ring).len(), MAX_LINE + 1);
    }

    #[test]
    fn the_stack_buffer_cuts_instead_of_failing() {
        let mut buf = StackBuf::<4>::new();
        let _ = write!(buf, "abcdef");
        assert_eq!(buf.as_bytes(), b"abcd");
    }
}
