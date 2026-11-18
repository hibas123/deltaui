# 11 An own Android host (decision D-1, option b)

Written after phase 3 (2026-11-17). Status: **taken up 2026-11-18** (roadmap, "Own Android host"), without the cheaper step below: the goal is to drop the winit fork. The native Android app stays on the
winit fork for now; this note records what option (b) of D-1 would involve, so the decision can
be taken later without redoing the research.

## Where Android stands after phase 3

The native app runs on the `deltaui_winit` 0.30 fork with the `android-game-activity` feature
(GameActivity with GameTextInput), plus our Java `DeltauiActivity` for document pickers.

Already outside winit, in `crates/deltaui/src/android.rs` (about 1,200 lines):

- window insets and the keyboard's height;
- showing and hiding the soft keyboard;
- the keyboard kind per field (MIS-03): `set_ime_editor_info` with input type, action and
  flags, followed by a hide and show of the keyboard so it picks the new kind up;
- clipboard (JNI), intents, the display refresh rate.

Still owned by winit:

- the event loop and the window lifecycle;
- translating touch and key events;
- keyboard text: winit reports the field's new text and deltaui diffs it against the old one.
  The keyboard never learns the field's selection or composing region.

## Known gaps on the current host

| Gap | Cause | Fixable without a new host? |
|---|---|---|
| The keyboard doesn't see the selection or composing region (no "select all", cursor keys in the keyboard act on stale state, suggestions after a tap in the middle of a word are wrong) | text only flows from the keyboard to deltaui, never back | Partly: GameActivity's `set_text_input_state` through the existing text bridge (see below) |
| Switching between fields of different kinds flickers the keyboard once | the editor info only applies after a restart of the input, done as hide and show | No: needs `InputMethodManager.restartInput` on our own view |
| No caret position for floating keyboards and handwriting | no `CursorAnchorInfo` | No |
| A field covered by the keyboard isn't scrolled into view | deltaui doesn't scroll the focused field above the keyboard inset | **Yes**, independent of the host: the insets are already known |

## What the own host would involve

A thin host directly on `android-activity` (GameActivity), winit only on the desktop.

1. **Event loop and lifecycle.** Handle the activity's events: window created and destroyed,
   pause and resume, configuration changes (rotation, dark mode, font scale), insets, low
   memory. Drop the wgpu surface when the native window goes away and recreate it when it
   returns. Most of the crash risk is here.
2. **Input.** Turn `MotionEvent`s into deltaui pointer events (several pointers, cancel,
   stylus, mouse and trackpad on ChromeOS and DeX) and `KeyEvent`s into `ui_events`; handle the
   back gesture (predictive back on Android 14+).
3. **Real text input**, the reason for the whole change. The keyboard gets the field's text,
   selection and composing region, and its changes come back as edits, not as a diff. Two ways:
   - **GameTextInput** (already part of GameActivity): keeps text, selection and composing
     region; deltaui would feed it from the text bridge the web mirror uses (`TextBridge`,
     `mirror_input`). Little Java, but limited to what GameTextInput exposes.
   - **An own `InputConnection`** in `DeltauiActivity`, talking to Rust over JNI: full control
     over `commitText`, `setComposingText`, `deleteSurroundingText`, `setSelection`,
     `performContextMenuAction` (select all, cut, copy, paste), `restartInput` per field (no
     flicker) and `CursorAnchorInfo`.
4. **Frame pacing.** Drive frames from `Choreographer` instead of winit's redraw requests.
5. **Accessibility.** Today `accesskit_android` is wired through the `accesskit_winit` fork;
   the host would wire the adapter directly, as already done on Linux, which also ends the
   Android part of FORK-05.
6. **Cleanup and testing.** Remove the Android patches from the winit fork (FORK-01 in `09-forks.md`)
   and test on real devices: rotation, split screen, foldables, the back gesture, external
   keyboards, Gboard, SwiftKey, Samsung Keyboard.

**Size:** XL. Roughly 1,500 to 2,500 lines of Rust and a few hundred lines of Java, plus a lot
of time on the phone.

## The cheaper step first

The fork already hands deltaui the `AndroidApp` (that is how keyboard kinds are set). GameActivity
can also be given the text state, so the keyboard could learn the selection and composing region
from the existing text bridge with a small change to the fork. Size: **M** (a few evenings). It
shows whether winit is really what stands in the way.

## When to take it up

Take option (b) when one of these holds:

- the cheaper step can't give the keyboard a correct selection;
- the keyboard flicker or the missing caret position becomes a real complaint;
- FORK-05 (direct AccessKit wiring) is taken up for Android;
- maintaining the winit fork's Android patches costs more than the host would (for example on a
  move to winit 0.31).
