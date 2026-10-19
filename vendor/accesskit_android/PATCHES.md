# Patches to accesskit_android 0.7.5

- `src/event.rs`: `QueuedEvents::raise` catches panics and clears the pending Java exception. The
  events are posted to the UI thread; when a screen reader (or uiautomator) disconnects before
  they run, `AccessibilityManager` throws "Accessibility off", an `unwrap` panicked and the
  panic aborted the whole app.
- `src/event.rs`: `send_completed_event` first asks `AccessibilityManager.isEnabled()` and skips the event
  when no accessibility service is connected (it would throw "Accessibility off" every time).

