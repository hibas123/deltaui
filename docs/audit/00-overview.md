# deltaui audit: overview

Audited: deltaui 0.0.38 (commit `0cd0cf2`), on 2026-11-14. Library source was not modified;
everything the audit added is under `docs/audit/`.

## Summary

deltaui is in better shape than a four-week-old 0.0.x suggests. The architecture is small and
sound: signals write into single nodes, each node caches its drawing, handlers never run under
the tree borrow, and one tree serves desktop, Android, web and the headless test harness. The
workspace builds cleanly, 497 tests pass, clippy and rustfmt are clean. Measured on real targets
it is fast where it matters first: 0.05 ms for a signal write and its frame in a small tree, no
CPU use while idle on Linux, 117 fps while scrolling 100,000 virtual rows on a phone, a cold
start of about 260 ms there. Five real applications use it and reach into internals only four
times in total.

Against the goals, three things hold it back:

1. **It is only tested where it is easiest.** Everything automated is headless Linux. One manual
   run per platform in this audit found an Android event loop that can spin at 100% CPU, a
   Windows start-up panic under Wine, and reading found that `window()` silently does nothing on
   web and Android.
2. **Text input is not at application level yet.** No undo, the input method is never told where
   the caret is, no input types for mobile keyboards, no autofill on the web, and a text area
   whose cost grows with the whole text (656 ms per keystroke at 5,000 lines).
3. **The API makes users pay for its internals.** The five consumers contain 382 `.into_any()`
   calls; constructors, callbacks and reactive parameters follow several conventions; `.style()`
   removes builder methods on 45 of 51 widgets; context does not work inside event handlers.

None of these is structural. The roadmap orders the work as: quick wins, trust on the tier-1
platforms, one breaking API release (0.1.0), text input, then scale and the dependency stack,
then application features and motion.

85 findings: 0 critical, 8 high, 34 medium, 43 low.

## Scorecard

Scale: 1 = missing, 2 = weak, 3 = usable with clear gaps, 4 = good, 5 = excellent. Scores are
relative to the bar you set (a public 0.x for early adopters).

| Goal | Score | Why (evidence) |
|---|---|---|
| 1. Feature-complete, very good defaults | 3 | About 90 widgets including tables, trees, a node editor, charts, markdown, schema forms; layout defaults that let consumers delete `fill_width` calls. Gaps: window chrome (MIS-06), undo (MIS-01), transitions (MIS-09), parts of styling (MIS-08), `window()` on two platforms (INC-02). |
| 2. Cross-platform | 3 | Linux Wayland, Android and web run and were exercised (document 05). Windows runs under Wine with the CPU or Vulkan backend only (INC-08). X11 and macOS are unknown. Only headless Linux is in CI (PLAT-01). |
| 3. Built for applications | 2.5 | Windowing basics, clipboard, file dialogs, drag and drop, i18n, persistence, router, Android intents exist. Text editing, IME, accessibility values and system integration on desktop and web are thin (MIS-01 to MIS-07, MIS-10). |
| 4. Reactive | 4 | One write rebuilds one scene; equal writes do nothing; idle frames do not happen. But every frame and layout walks all nodes (PERF-02), hover rebuilds the ancestor chain (PERF-07), any change redraws every window (INC-16). |
| 5. Performant | 3 | Frame time, idle and start-up are good. Memory is high (3.3 KB per plain node, 111 MB RSS for the counter page, 234 MB PSS on the phone; PERF-03), binaries are large (7.8 MB wasm, two copies of the rasterizer; PERF-05), long text areas are slow (PERF-01), the Android loop can spin (INC-01). |
| 6. Beautiful | 3 | Coherent default themes and a good token model; consistent between web and headless renders. No motion at all (VIS-03), blur depends on the renderer (VIS-01), unhinted text on the logical grid (VIS-02), small polish issues. |
| 7. Easy to use | 3 | Small mental model, `ui!`, an excellent test harness, documented public items. Erasure and clone boilerplate (API-01, CON-02), inconsistent shapes (API-02 to API-05), traps (INC-04, API-03, API-06), examples that are never compiled and a README as the only guide (API-08). |

## Top 10 issues

| # | ID | Issue | Severity | Why it is here |
|---|---|---|---|---|
| 1 | INC-01 | Android event loop can spin at 100% CPU; insets read through JNI on every loop iteration | high | Verified on the phone; battery and heat on a tier-1 platform; small fix |
| 2 | PLAT-01 | Only headless Linux is tested; other targets are compiled at most | high | The reason #1, INC-02 and INC-08 exist unnoticed |
| 3 | PERF-01 | Text area cost grows with the whole text: 139 ms per caret blink and 656 ms per key at 5,000 lines | high | Measured; ordinary application content |
| 4 | MIS-01 | No undo/redo in text fields | high | Verified; a baseline expectation |
| 5 | MIS-02 | IME never gets the caret position, on desktop and web | high | Blocks CJK input |
| 6 | API-01 | 382 `.into_any()` in five apps | high | The most frequent friction in real code; you ranked ease of use first |
| 7 | PERF-02 | Frames and layout walk every node: 4.6 ms for an unchanged frame at 40,000 nodes | high | Measured; contradicts "no work without a cause" at scale |
| 8 | MIS-06 | No fullscreen, frameless, icon, always-on-top, modal windows | high | Table stakes for desktop applications |
| 9 | INC-04 | Event handlers run without owner and context: `use_window()` panics in `on_click` | medium | Verified; root of much capture-and-clone code |
| 10 | API-02 to API-05 | Constructors, `.style()`, callbacks and bindings follow different conventions | medium | One breaking release fixes them together |

## The documents

| File | Content |
|---|---|
| `01-architecture.md` | How the library works today, with diagrams |
| `02-inconsistencies-and-bad-implementations.md` | INC-01 to INC-18: bugs, fragile designs, leftovers |
| `03-missing-features.md` | MIS-01 to MIS-17, with the text/IME deep dive |
| `04-performance-and-reactivity.md` | Measurements and PERF-01 to PERF-10 |
| `05-platform-support.md` | What was run, the platform × feature matrix, PLAT-01 to PLAT-03 |
| `06-api-ergonomics-and-docs.md` | API-01 to API-13 |
| `07-visual-quality-and-theming.md` | VIS-01 to VIS-11 |
| `08-consumer-project-insights.md` | The five consumers; CON-01 to CON-05 and the mapping to other findings |
| `09-forks.md` | Per fork: purpose, patches, recommendation; FORK-01 to FORK-08 |
| `10-ROADMAP.md` | Phases, dependencies, breaking changes, quick wins, decisions |
| `11-android-host.md` | What an own Android host (D-1 option b) would involve; deferred |
| `scratch/` | The benchmark and verification programs, logs and screenshots behind the findings |

## Method and limits

- **Run:** build, tests, clippy, rustfmt, rustdoc; a benchmark and a verification program against
  the headless harness; the release gallery on Linux (Hyprland workspace 7), on a OnePlus 9 Pro
  (Android 14), in headless Chromium, and under Wine.
- **Read:** the core of the library in full (tree, paint, input, text, the editor, the three
  hosts, the reactive runtime, views and control flow, style and theme, accessibility), the rest
  by search; five consumer projects; seven fork repositories.
- **Not done, and stated where it matters:** no screen reader, no CJK input method, no mobile
  browser, no real Windows, X11 or macOS; widgets other than the ones named in a finding were
  not reviewed line by line (`node_editor`, `chart`, `terminal`, `schema_form`, `camera`,
  `router`, `persist`, `i18n` were only skimmed). The existing `docs/consumer-survey.md`,
  `docs/forks.md` and `docs/performance.md` were not used as sources, as agreed; `docs/forks.md`
  turned out to be stale (FORK-06).
- **Labels:** each finding says whether its evidence was verified (reproduced or measured here),
  read (from the source), or is a hypothesis with a way to check it.
