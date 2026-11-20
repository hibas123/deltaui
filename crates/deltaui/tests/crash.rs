//! Crash reports: a child process crashes (a panic, a native signal) and the parent reads what
//! it wrote. The same test binary is the child: `DELTAUI_CRASH_CHILD` says how it dies.
#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::path::PathBuf;
use std::process::Command;

use deltaui::crash;

/// Runs as the child when the variable is set; otherwise it does nothing.
#[test]
fn child() {
    let Ok(how) = std::env::var("DELTAUI_CRASH_CHILD") else {
        return;
    };
    let dir = PathBuf::from(std::env::var("DELTAUI_CRASH_DIR").unwrap());
    assert!(crash::install(dir));
    crash::set_info("version", "9.9.9");
    crash::note("before the crash");
    tracing::info!(step = 3, "tracing is captured");
    tracing::debug!("debug is not");
    match how.as_str() {
        "panic" => panic!("the child panicked"),
        "segv" => unsafe {
            std::ptr::write_volatile(std::ptr::null_mut::<u8>(), 1);
        },
        "abort" => std::process::abort(),
        "overflow" => {
            #[allow(unconditional_recursion)]
            fn deeper(n: u64) -> u64 {
                let pad = [n as u8; 1024];
                std::hint::black_box(&pad);
                deeper(n + 1) + u64::from(pad[0])
            }
            std::process::exit(deeper(0) as i32);
        }
        _ => {}
    }
}

fn crash_with(how: &str) -> (std::process::ExitStatus, String) {
    let dir = std::env::temp_dir().join(format!("deltaui-crash-{how}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["child", "--exact", "--nocapture", "--test-threads=1"])
        .env("DELTAUI_CRASH_CHILD", how)
        .env("DELTAUI_CRASH_DIR", &dir)
        .env("RUST_BACKTRACE", "0")
        .output()
        .unwrap()
        .status;
    let mut text = String::new();
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        text.push_str(&std::fs::read_to_string(entry.path()).unwrap());
    }
    let _ = std::fs::remove_dir_all(&dir);
    (status, text)
}

fn assert_log(text: &str) {
    assert!(text.contains("=== deltaui crash report ==="), "{text}");
    assert!(text.contains("version: 9.9.9"), "{text}");
    assert!(text.contains("NOTE before the crash"), "{text}");
    assert!(text.contains("tracing is captured"), "{text}");
    assert!(text.contains("step=3"), "{text}");
    assert!(!text.contains("debug is not"), "{text}");
    assert!(text.contains("--- backtrace ---"), "{text}");
    // The backtrace itself (this thread installed, so the handler had room for it).
    assert!(
        text.split("--- backtrace ---")
            .nth(1)
            .unwrap()
            .contains("child"),
        "{text}"
    );
}

#[test]
fn a_panic_writes_a_report() {
    let (status, text) = crash_with("panic");
    assert!(!status.success());
    assert_log(&text);
    assert!(text.contains("the child panicked"), "{text}");
}

#[test]
fn a_segfault_writes_a_report() {
    let (status, text) = crash_with("segv");
    assert!(!status.success());
    assert_log(&text);
    assert!(text.contains("SIGSEGV"), "{text}");
    assert!(text.contains("address 0x0"), "{text}");
}

#[test]
fn an_abort_writes_a_report() {
    let (status, text) = crash_with("abort");
    assert!(!status.success());
    assert_log(&text);
    assert!(text.contains("SIGABRT"), "{text}");
}

#[test]
fn a_clean_run_writes_nothing() {
    let dir = std::env::temp_dir().join(format!("deltaui-crash-clean-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["child", "--exact", "--test-threads=1"])
        .env("DELTAUI_CRASH_CHILD", "none")
        .env("DELTAUI_CRASH_DIR", &dir)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_stack_overflow_writes_a_report() {
    let (status, text) = crash_with("overflow");
    assert!(!status.success());
    assert!(text.contains("NOTE before the crash"), "{text}");
    assert!(text.contains("SIGSEGV"), "{text}");
}
