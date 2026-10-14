# NativeGUI – Plan

> Arbeitsname `nativegui`. Stand: 2026-10-15.

## Ziel

Eine Rust-GUI-Library, die schnell ist, gut aussieht und sich ergonomisch anfühlt.
Zielplattformen in Reihenfolge: **Linux (Wayland)**, **Windows**, **Web (Wasm)**, später **Android**.
macOS/iOS optional. X11 wird nicht unterstützt.

Kern-Anforderungen:

1. Async-Support als Bürger erster Klasse
2. Komponenten nach SolidJS-Vorbild (laufen einmal, feingranulare Updates, kein VDOM)
3. Gute Layout-Primitiven (Flex, Grid)
4. Gutes Text-Rendering (Shaping, BiDi, IME)
5. Accessibility (Prio 2)
6. Maus-, Touch-, Pen-Input
7. Typisierte Styles (`.style(|s| …)`), kein CSS
8. Saubere Trennung von State/Logik (Signals, Stores) und UI

## Grundsatzentscheidungen

| Thema | Entscheidung | Begründung |
|---|---|---|
| Rendering | **Selbst gezeichnet** | Einheitliches Aussehen, volle Style-Kontrolle, ein Renderer statt N Backends |
| Widget-Kern | **Masonry** (Linebender) – Spike | Retained Widget-Tree, Text/IME, AccessKit, Flex/Grid, VirtualScroll, Property-System bereits vorhanden |
| Reaktivität | **Eigene Crate** `nativegui_reactive` | Unabhängig von Masonry → wiederverwendbar, falls der Masonry-Spike scheitert; ohne GUI testbar |
| Signale | `Copy`-Handles in Thread-lokaler Arena | Keine `.clone()`-Orgien vor Closures |
| Threading | UI-Thread besitzt den Reactive-Graph (`!Send`), Hintergrund-Threads kommunizieren über `RemoteSetter`/Channels | Einfach, schnell, Wasm-kompatibel |
| API | **Builder zuerst**, `view!`-Makro optional später | rust-analyzer/rustfmt-freundlich |
| Style | Typisierte Properties + Zustandsvarianten (hover/pressed/focus/disabled/dark) + Theme-Tokens via Context, keine Kaskade außer Text-Properties | Vorhersagbar |
| Renderer | vello (wgpu), vello_hybrid für WebGL2, vello_cpu als Fallback | Kommt mit Masonry (`masonry_imaging`) |

### Warum nicht …

- **Floem** – konzeptionell nah, aber praktisch inaktiv (4 Commits seit April 2026), Async schwach.
- **Dioxus/Blitz** – HTML/CSS-Engine + VDOM; nicht feingranular.
- **Freya** – schöne Builder-API, aber Hook-basiertes Re-Rendern statt feingranularer Updates; Skia.
- **Iced** – Elm-Architektur, viel Boilerplate.
- **egui** – Immediate Mode.
- **Xilem** – Elm-artiges Modell mit Diffing; wir nutzen nur den Unterbau (Masonry).

## Architektur

```
┌────────────────────────────────────────────────────────┐
│ App: Komponenten, Stores, async Logik                  │
├────────────────────────────────────────────────────────┤
│ nativegui: Views (Builder), Control-Flow (Show/For/…), │
│            Styles, Event-Handler, Async-Integration    │
├──────────────────────────┬─────────────────────────────┤
│ nativegui_reactive       │ Masonry (Widgets, Layout,   │
│ Signal/Memo/Effect/Owner │ Text, A11y, Events)         │
│ Executor/Resource/Action │                             │
├──────────────────────────┴─────────────────────────────┤
│ Plattform-Shell: masonry_winit (Desktop),              │
│                  eigene Web-Shell (später)             │
└────────────────────────────────────────────────────────┘
```

### Brücke Reaktivität ↔ Masonry

- Eine Komponente läuft **einmal** und erzeugt `NewWidget`s. Jede `NewWidget` hat schon vor dem Einfügen eine `WidgetId`.
- Dynamische Werte (`move || …`) werden zu **Effects**. Der erste Lauf liefert den Initialwert direkt in den Widget-Konstruktor (kein Flackern). Spätere Läufe legen eine **Widget-Op** (`FnOnce(&mut RenderRoot)`) in eine Queue.
- Der `AppDriver` leert die Queue nach jedem Ereignis (Widget-Action, Async-Wakeup) über `RenderRoot::edit_widget`.
- Event-Handler werden pro `WidgetId` registriert. `AppDriver::on_action` leitet die Action an sie weiter.
- Wird ein Owner (Komponente, `Show`-Zweig, `For`-Eintrag) entsorgt, werden seine Effects, Handler und **laufenden Futures** automatisch aufgeräumt.

### Async

- Lokaler Executor in `nativegui_reactive`. Ein Waker ruft einen plattformspezifischen Notify-Hook auf, der die Event-Loop weckt (Desktop: `MasonryUserEvent::AsyncAction`, Web: `queueMicrotask`/`requestAnimationFrame`).
- `spawn_local` bindet Tasks an den aktuellen Owner und bricht sie beim Dispose ab.
- `Resource` (Quelle → async Fetch, bricht veraltete Fetches ab), `Action` (async Mutation mit `pending`/`value`), `RemoteSetter` (Signal aus fremdem Thread setzen).

## Roadmap

| Phase | Inhalt | Ergebnis |
|---|---|---|
| **0a – Spike Masonry** | Reactive-Kern, Brücke zu Masonry, Counter, Todo, Async-Fetch | Entscheidung: Masonry ja/nein |
| **0b – Spike Web** | Eigene Web-Shell um `masonry_core::RenderRoot` (Canvas, WebGPU/WebGL2, verstecktes `<input>` für IME) | Wasm-Machbarkeit |
| **1 – Kern** | Stores (Derive), Control-Flow (`Show`, `Switch`, `For`, `Dynamic`, `Suspense`, `ErrorBoundary`), Context, Style-API | Kleine echte Apps auf Desktop + Web |
| **2 – Widgets** | Vollständiges Widget-Set, Overlays/Dialoge, VirtualList, Gesten, Transitions | Dogfooding |
| **3 – Polish** | Themes, A11y-Review, Devtools (Tree-Inspector, Signal-Graph), Doku | 0.1-Release |
| **4 – Android** | Lifecycle, Soft-Keyboard/IME, Insets | Android-Support |

## Offene Punkte / Risiken

- Masonry ist 0.x und ändert sich schnell → Abhängigkeit auf festen Git-Commit pinnen.
- `masonry_winit` kann kein Wasm → Web-Shell selbst bauen (Phase 0b).
- Bietet Masonrys Property-/Selector-System genug für unsere Style-API, oder brauchen wir eine eigene Schicht?
- Hat Masonrys Grid alles, was wir brauchen (Grid-Areas, auto-placement)? Sonst taffy integrieren.

## Stand Phase 0a (2026-10-15)

Umgesetzt:

- `crates/reactive` (`nativegui_reactive`): Signal, Memo, Effect, StoredValue, Owner/Cleanup/Context,
  Batch/Untrack, lokaler Executor mit Wake-Hook, `spawn_local` (an Owner gebunden), `Resource`,
  `Action`, `RemoteSetter`, `unblock`. 14 Unit-Tests.
- `crates/nativegui`: Brücke zu Masonry (Widget-Op-Queue, Action-Routing per `WidgetId`, `bind`),
  Views `text`, `button`, `checkbox`, `text_input`, `row`/`column`, `spacer`, Modifier
  `.style()`, `.flex()`, `.disabled()`, Kontrollfluss `show`, `dynamic`, keyed `for_each`,
  `App::run` auf `masonry_winit`. 4 headless End-to-End-Tests mit Masonrys `TestHarness`.
- Beispiele: `cargo run -p nativegui --example counter|todo|async_fetch`

Erkenntnisse:

- Masonrys `WidgetMut`-API passt gut zu feingranularen Updates; kein Diffing nötig.
- `NewWidget::id()` ist vor dem Einfügen bekannt → Handler/Effekte lassen sich beim Bauen registrieren.
- Actions kommen teils von inneren Widgets (z. B. `TextArea` in `TextInput`) → pro Widget wissen, wo man lauscht.
- `Show`/`Dynamic` brauchen einen Container (`Passthrough`), `For` einen eigenen `Flex`. Echte
  Fragmente (Kinder direkt im Eltern-Container) wären schöner → Phase 1.

Nächste Schritte:

1. Hover/Pressed/Focus-Varianten im Style (Masonry-Selektoren / Property-Stacks prüfen)
2. Stores mit Derive-Makro (feingranulare Felder)
3. `Suspense`, `ErrorBoundary`, Fragmente
4. Phase 0b: Web-Shell um `RenderRoot`
