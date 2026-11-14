package dev.hibas.deltaui;

/**
 * Turns events from Java threads (a {@code BroadcastReceiver}, a service) into a tick of a
 * signal on the Rust side: {@code DeltauiBridge.emit("packages")} bumps the signal that Rust got
 * from {@code deltaui::bridge::external_signal("packages")}.
 *
 * Safe to call before the Rust library is loaded or when no UI exists: the event is dropped
 * (the Rust side reads the current state when it starts).
 */
public final class DeltauiBridge {
    private DeltauiBridge() {}

    /** Implemented by the Rust side (registered when the app starts). */
    private static native void nativeEmit(String name);

    public static void emit(String name) {
        try {
            nativeEmit(name);
        } catch (UnsatisfiedLinkError e) {
            // The Rust library is not loaded yet, or the bridge is not set up: nothing listens.
        }
    }
}
