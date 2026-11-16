//! Events from other threads, or from Java, as a signal: `external_signal("packages")` gives a
//! `Signal<u32>` that ticks whenever `emit("packages")` is called, on any thread.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn reload_app_list() {}
//! # fn main() { let _ = {
//! let packages_changed = deltaui::bridge::external_signal("packages");
//! effect(move || {
//!     packages_changed.get();
//!     reload_app_list();
//! });
//!
//! // anywhere, on any thread:
//! deltaui::bridge::emit("packages");
//! # }; }
//! ```
//!
//! From Java call `dev.hibas.deltaui.DeltauiBridge.emit("packages")`, from a `BroadcastReceiver`
//! or a service, for instance. That works before the Rust library is loaded and when no UI
//! exists (the event is dropped; read the current state when the UI starts), so the app needs no
//! `native` method and no JNI symbol of its own.
//!
//! Several UIs in one process (the test harness creates many) each get their own signal for a
//! name; `emit` ticks all that are alive. A tick signal is an effect's trigger, not a value:
//! read it with `get()` to subscribe and ignore the number.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use deltaui_reactive::{RemoteSetter, Signal, on_cleanup, signal};

struct Listener {
    id: u64,
    setter: RemoteSetter<u32>,
}

#[derive(Default)]
struct Channel {
    count: u32,
    listeners: Vec<Listener>,
}

static CHANNELS: Mutex<Option<HashMap<String, Channel>>> = Mutex::new(None);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn with_channels<R>(f: impl FnOnce(&mut HashMap<String, Channel>) -> R) -> R {
    let mut guard = CHANNELS.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(HashMap::new))
}

/// A signal that ticks on every [`emit`] of `name`. Call it on the UI thread; the signal
/// belongs to the current component and stops listening when that is removed.
pub fn external_signal(name: &str) -> Signal<u32> {
    let tick = signal(0u32);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let setter = tick.remote_setter();
    with_channels(|c| {
        c.entry(name.to_owned())
            .or_default()
            .listeners
            .push(Listener { id, setter });
    });
    let name = name.to_owned();
    on_cleanup(move || {
        with_channels(|c| {
            if let Some(channel) = c.get_mut(&name) {
                channel.listeners.retain(|l| l.id != id);
            }
        })
    });
    tick
}

/// Ticks the signals of `name`. Safe to call from any thread, at any time: without a listener
/// it does nothing.
pub fn emit(name: &str) {
    let (count, setters): (u32, Vec<RemoteSetter<u32>>) = with_channels(|c| {
        let channel = c.entry(name.to_owned()).or_default();
        channel.count = channel.count.wrapping_add(1);
        (
            channel.count,
            channel.listeners.iter().map(|l| l.setter.clone()).collect(),
        )
    });
    for setter in setters {
        // A signal that no longer exists is ignored.
        setter.set(count);
    }
}

/// Registers the native half of `DeltauiBridge.emit` (Android).
#[cfg(target_os = "android")]
pub(crate) fn register_native() {
    use jni::NativeMethod;
    use jni::objects::{JClass, JString};

    extern "system" fn native_emit(mut env: jni::JNIEnv<'_>, _: JClass<'_>, name: JString<'_>) {
        if let Ok(name) = env.get_string(&name) {
            emit(&String::from(name));
        }
    }

    crate::android::with_activity(|env, activity| {
        let class =
            crate::android::calls::find_class(env, activity, "dev.hibas.deltaui.DeltauiBridge")?;
        env.register_native_methods(
            &class,
            &[NativeMethod {
                name: "nativeEmit".into(),
                sig: "(Ljava/lang/String;)V".into(),
                fn_ptr: native_emit as *mut std::ffi::c_void,
            }],
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltaui_reactive::Owner;

    #[test]
    fn emit_ticks_the_signals_of_that_name_only() {
        let owner = Owner::new_root();
        let (a, b) = owner.with(|| {
            (
                external_signal("bridge-test-a"),
                external_signal("bridge-test-b"),
            )
        });
        emit("bridge-test-a");
        deltaui_reactive::run_tasks();
        assert_eq!((a.get_untracked(), b.get_untracked()), (1, 0));
        emit("bridge-test-a");
        deltaui_reactive::run_tasks();
        assert_eq!(a.get_untracked(), 2);
    }

    #[test]
    fn emit_without_listeners_and_after_cleanup_is_harmless() {
        emit("bridge-test-nobody");
        let owner = Owner::new_root();
        let tick = owner.with(|| external_signal("bridge-test-gone"));
        owner.dispose();
        emit("bridge-test-gone");
        deltaui_reactive::run_tasks();
        let _ = tick;
    }
}
