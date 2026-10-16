# DeltaUI – Plan

> Arbeitsname `deltaui`. Stand: 2026-10-15.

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
| Reaktivität | **Eigene Crate** `deltaui_reactive` | Unabhängig von Masonry → wiederverwendbar, falls der Masonry-Spike scheitert; ohne GUI testbar |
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
│ deltaui: Views (Builder), Control-Flow (Show/For/…), │
│            Styles, Event-Handler, Async-Integration    │
├──────────────────────────┬─────────────────────────────┤
│ deltaui_reactive       │ Masonry (Widgets, Layout,   │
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

- Lokaler Executor in `deltaui_reactive`. Ein Waker ruft einen plattformspezifischen Notify-Hook auf, der die Event-Loop weckt (Desktop: `MasonryUserEvent::AsyncAction`, Web: `queueMicrotask`/`requestAnimationFrame`).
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

## Stand (2026-10-15)

Phase 0a (Masonry-Spike) ist abgeschlossen: **Masonry passt**. Darauf aufbauend ist eine
funktionsfähige 0.1 entstanden:

| Bereich | Stand |
|---|---|
| Reaktivität | Signal, Memo, Effect, Owner/Cleanup/Context, Batch, `#[derive(Store)]` + `StoreVec` |
| Async | Executor in der Event-Loop, `spawn_local`, `Resource`, `Action`, `suspense`, `sleep`/`interval`/`timeout`, `debounced`, `tween`, `unblock`, `RemoteSetter` |
| Views | Text, Button, Checkbox, Switch, Radio, Select, Slider, TextInput, TextArea, NumberInput, Progress, Spinner, Badge, Divider, Image, Canvas, SelectableText |
| Layout | Row/Column (Flex), Grid (Tracks/Spans), ZStack, Scroll, Split, Switcher (Tabs), Collapsible, Center/Align/Container |
| Kontrollfluss | `show`, `dynamic`, keyed `for_each`, `virtual_list`, `suspense` |
| Overlays | `modal`, `popover` (eigene Layer-Widgets) |
| Styles | typisiert, Varianten hover/pressed/focused/disabled, Farbvererbung, Themes dunkel/hell, Laufzeit-Wechsel |
| Plattformen | Linux/Wayland ✅, Windows ✅ (MinGW + Wine geprüft), Web ✅ (Canvas + vello_cpu, IME, Paste) |
| Testen | `deltaui::testing::Harness` (headless, Input-Simulation, PNG), Screenshot-Modus für jede App, 42 Tests |
| Tastatur | `on_shortcut`/`on_key` (komponentengebunden, nur für unbehandelte Tasten) |
| Performance | Reaktiv-Graph linear (100k Effects: ~14 ms/Update), Web-Frame 4K ~11 ms (CPU) |
| Doku | README (inkl. `ui!`-Makro), Rustdoc für `ui!`, Galerie-App (Desktop + Web), `scripts/screenshots.sh` |

### Bekannte Lücken / nächste Schritte

1. ~~A11y im Web~~ ✅ ARIA-DOM-Spiegel des AccessKit-Baums (Rollen, Namen, Zustände, Screenreader-Klicks). Offen: Textauswahl/Caret für Screenreader, Live-Regions.
2. **GPU im Web** (vello_hybrid/WebGL2) als Option. vello_cpu schafft aktuell ca. 11 ms für einen 4K-Frame.
3. ~~Echte Fragmente für `show`/`for_each`~~ ✅ in Zeilen/Spalten (Kinder des Stacks, Gap des Stacks gilt, nichts bleibt zurück wenn `show` leer ist). Mit eigenem Container (`.horizontal()`, `.align()`, `.style()`) oder in anderen Eltern (container, grid, …) bleibt ein Wrapper.
4. ~~Globale Tastenkürzel~~ ✅. ~~Mehrfenster~~ ✅ (`window(open, WindowOptions, view)`, reaktive Titel, `close_window()`, Web: Panels). ~~Fenstergröße/-position, Fenster-Events als Signale~~ ✅ (`use_window()`: Größe, Scale, Fokus, Maximiert, Position + Setter). Position wird jetzt live über eigene winit-Event-Behandlung (`Moved`) aktualisiert.
7. Interaktiver Test des Desktop-Fensters (GPU-Pfad) von Hand. Automatisiert ist nur die Headless-Variante getestet.
8. ~~Gesten, Drag & Drop~~ ✅ (`on_tap/on_long_press/on_drag/on_pinch`, `draggable/drop_target`, `on_file_drop` inkl. eigener Wayland-DnD-Implementierung). Wayland-Dateidrop manuell unter Hyprland bestätigt. Drag aus der App ins OS ✅ für Wayland (eigene `wl_data_source`, unter Hyprland manuell bestätigt) und Web (natives HTML5-Drag, `DownloadURL`). Offen: Drag-out auf Windows (OLE), macOS (NSDraggingSession), X11 (XDND).
9. ~~Fehlende Standard-Widgets~~ ✅ Tooltips, Kontextmenüs, Menü-Buttons, Menüleiste (Untermenüs, Check/Radio, Tastatur), Tabs, Toasts, Tabelle (Sortieren, Spaltenbreite, Auswahl, Zeilenmenü), Baum (lazy Kinder). Gemeinsame Basis: `FloatingLayer` (bleibt im Fenster, Klicks daneben gehen durch) und `InteractWidget` (Rolle/Zustand/Aktionen). `VirtualScroll` als eigene Kopie mit Fix (gestashte Zeilen wurden weiter gelayoutet → Panic bei Tastaturnavigation). Mehrfachauswahl in Tabelle/Baum ✅ (Strg/Umschalt-Klick, Umschalt+Pfeile, Strg+A), dynamische Tabs ✅ (schließen, hinzufügen, umsortieren), Resize-Cursor am Spaltengriff ✅ (`cursor_area`).
5. ~~`view!`-Makro~~ ✅ als `ui!` (Knoten, benannte Argumente, `style { … }`, Interpolation `"{x}"`, `if`/`for`/`match`, `Children`-Slots; alle Beispiele und Galerie-Seiten umgestellt). Theme-Token `font_size` ✅ (`TextSize`-Property in Masonry, abgeleitet `font_small/xsmall/large`). Theme-Token `spacing` ✅ (`space(px)`, Defaults der Controls, Dialoge/Menüs/Tabs/Toasts/Bars).
6. Android (Phase 4).
