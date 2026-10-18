# Patches to winit

This is winit 0.30.13 (Apache-2.0, see `LICENSE`), used through `[patch.crates-io]` in the
workspace `Cargo.toml`. Everything marked `PATCH (deltaui)` is ours.

Why: with `android-game-activity`, winit 0.30 ignores the text the soft keyboard sends
(`InputEvent::TextEvent`, logged as "Unknown android_activity input event"), so nothing typed on
the on-screen keyboard reached the app (hardware key events still did).

- `src/platform_impl/android/mod.rs`: `InputEvent::TextEvent` becomes `WindowEvent::Ime`: the
  composing region is `Ime::Preedit`; text outside of it is committed, and we remember how much of
  it we already reported: growth is `Ime::Commit`, shrinking is synthetic Backspace key presses.
  Only what differs after the common start of the old and new text is rewritten (an autocorrected
  last word costs a few Backspaces and the new word). `platform::android::set_ime_context` gives the
  keyboard the text before the caret as context (it doesn't read the keyboard's state with
  `AndroidApp::text_input_state`: for an empty buffer android-activity 0.6 builds a slice from a
  null pointer, an abort in debug builds). Restarting the keyboard's input session after setting the
  context was tried and dropped: the keyboard then reported a stale buffer and overwrote the field. The keyboard's buffer is never rewritten while typing (rewriting races with the keyboard and
  drops characters); it is reset in `set_ime_allowed(true)`, when an input gains the keyboard.

To drop the patch: remove the `[patch.crates-io]` entry and `vendor/winit` once winit (0.31+)
handles Android IME itself.
