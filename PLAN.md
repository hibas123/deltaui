# DeltaUI – Plan

> Arbeitsname `deltaui`. Stand: 2026-10-21.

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
| **4 – Android** | Lifecycle, Soft-Keyboard/IME, Insets | Android-Support (begonnen: läuft auf einem Gerät, siehe README) |

## Offene Punkte / Risiken

- Masonry ist 0.x und ändert sich schnell → Abhängigkeit auf festen Git-Commit pinnen. Umgesetzt: eigene Forks (`deltaui/xilem`, `winit`, `accesskit`, `imaging`, Branch `deltaui`, je mit `PATCHES.md`), per Rev gepinnt; siehe `docs/forks.md`. Allgemeine Fixes (Update-Props-Reihenfolge, `hovered-within`, Progress-Label, `follow_end`) sollten upstream gehen, damit der Fork schrumpft.
- `masonry_winit` kann kein Wasm → Web-Shell selbst bauen (Phase 0b).
- Bietet Masonrys Property-/Selector-System genug für unsere Style-API, oder brauchen wir eine eigene Schicht?
- Hat Masonrys Grid alles, was wir brauchen (Grid-Areas, auto-placement)? Sonst taffy integrieren.

## Stand (2026-10-21)

Phase 0a (Masonry-Spike) ist abgeschlossen: **Masonry passt**. Darauf aufbauend ist eine
funktionsfähige 0.1 entstanden:

| Bereich | Stand |
|---|---|
| Reaktivität | Signal, Memo, Effect, Owner/Cleanup/Context, Batch, `#[derive(Store)]` + `StoreVec` |
| Async | Executor in der Event-Loop, `spawn_local`, `Resource`, `Action`, `suspense`, `sleep`/`interval`/`timeout`, `debounced`, `tween`, `unblock`, `RemoteSetter` |
| Views | rund 100 Widgets: Text/Rich-Text/Markdown, Eingaben (Text, Passwort, Suche, Zahl, Tags, Datum/Zeit, Farbe, Slider/Range, Dropdown/Combobox, Segmented, …), Anzeige (Progress, Skeleton, Avatar, Badge, Banner, Bilder/SVG/Icons, Canvas), Navigation (Tabs inkl. dynamisch, Sidebar, Toolbar, Menüs, Breadcrumbs, Stepper, Tabelle, Baum), Overlays/Dialoge (`modal`, `drawer`, `popover`, `confirm`/`alert`/`prompt`, Toasts, Tooltips). Übersicht im README |
| Layout | Row/Column (Flex), Grid (Tracks/Spans), ZStack, Scroll, Split, Switcher (Tabs), Collapsible, Center/Align/Container |
| Kontrollfluss | `show`, `dynamic`, keyed `for_each`, `virtual_list`, `suspense`; in Zeilen/Spalten als Fragmente (keine Wrapper-Widgets) |
| Overlays | `modal`, `drawer`, `popover`, Fenster (`window`), Toasts, Tooltips (eigene Layer-Widgets) |
| Styles | typisiert, Varianten hover/pressed/focused/disabled, Farbvererbung (`ContentColor` wird in Masonry vererbt), Themes dunkel/hell/Cybercore, Laufzeit-Wechsel; Tokens: Farben, `radius`, `font_size` (+ abgeleitete Größen), `spacing`, `Shape` (Rahmen, Radien, Ecken einzeln), `Shadows`, `scrim`, `TerminalColors` und ein `Style` je Widget (`Components`, alles optional mit `Default`); Views mit eigenem Aussehen über `base_style`, damit `.style(..)` und Theme sich nicht in die Quere kommen (`tests/user_style.rs`); transparente Fenster mit optionalem Blur. Siehe `docs/theming.md` |
| Plattformen | Linux/Wayland ✅, Windows ✅ (MinGW + Wine geprüft), Web ✅ (Canvas, WebGPU/WebGL2 per Default mit `vello_cpu` als Fallback, IME, Paste, Seitenzoom), Android ✅ läuft auf echten Geräten (GameActivity, Soft-Keyboard, Insets, Gesten; Details im README) |
| Datei-Dialoge | System-Dialog (rfd/Portal) mit eingebautem Picker als Fallback (`FileDialogMode`, `.builtin()`): sofort schließender Dialog = nicht verfügbar, hängender Dialog bekommt nach 1,5 s einen Toast „Eingebaute Auswahl verwenden“ (waypipe) |
| Testen | `deltaui::testing::Harness` (headless, Input-Simulation, PNG, Cursor), Screenshot-Modus für jede App, 302 Tests (u. a. Themes, enge Fenster, `.style` + Theme-Wechsel je Widget), Perf-Tests der Galerie (`crates/gallery/tests/perf.rs`), `scripts/web-check.py` (Chromium, Zoom), Woodpecker-CI |
| Tastatur | `on_shortcut`/`on_key` (komponentengebunden, nur für unbehandelte Tasten) |
| Performance | Reaktiv-Graph linear (100k Effects: ~14 ms/Update), Web-Frame 4K ~11 ms (CPU); Theme-Wechsel ~5 ms (Release, Galerie), Mausbewegung im Theme-Editor ~0,1 ms; `DELTAUI_FRAME_STATS=1` zeigt pro Sekunde, wo die Event-Loop Zeit verbringt. Siehe unten |
| Doku | README (Widget-Übersicht, `ui!`, Themes, Performance), `docs/theming.md`, `docs/forks.md`, `docs/ci.md`, Rustdoc, Galerie-App (Desktop, Web, Android, jedes Widget; FPS-Anzeige in der Seitenleiste), `scripts/screenshots.sh` |

### Performance-Notizen

Gefunden mit `perf` und `DELTAUI_FRAME_STATS=1` (Galerie, ca. 1 500 Widgets):

- **Masonry arbeitet pro Änderung am ganzen Baum.** `edit_widget`, `replace_property_stack` und
  `set_default_properties` laufen jeweils alle Rewrite-Passes (Layout des ganzen Fensters). Wir
  wenden Widget-Änderungen deshalb als Batch an (`bridge::apply_ops`) und fassen Style-Stacks und
  Theme-Wechsel zusammen. Die Patches stehen in `masonry/PATCHES.md` des Forks (Branch `deltaui`).
- **Hochfrequente Eingaben**: Mäuse senden ~200 Events/s, Frames kommen mit 60/s. Alles, was bei
  jeder Mausbewegung teuer ist (Zeilen einer Liste neu bauen), gehört auf Frame-Takt
  (`on_anim_frame`), wie beim Scrollbalken der Liste.
- **Stacks**: Styles mit Varianten (hover, …) leben in geteilten Property-Stacks; jede neue
  Kombination ist ein Stack. Reaktive Styles, die oft andere Werte liefern (Farben beim Ziehen),
  sollten ohne Varianten auskommen (lokale Properties, billig). Beim Entfernen eines Stacks muss die
  Änderung nach den Änderungen kommen, die die Widgets umhängen.
- **Task-Besitzer**: Eine Task gehört der Komponente, in deren Code sie gestartet wurde; wird die
  ersetzt (Button → Spinner), wird sie abgebrochen. Für so etwas `action` verwenden.

### Bekannte Lücken / nächste Schritte

1. ~~A11y im Web~~ ✅ ARIA-DOM-Spiegel des AccessKit-Baums (Rollen, Namen, Zustände, Screenreader-Klicks). Offen: Textauswahl/Caret für Screenreader, Live-Regions.
2. **GPU im Web**: Spike ✅ (Feature `web-gpu`, inzwischen Default für wasm: `vello_hybrid` über wgpu auf WebGPU oder WebGL2, `vello_cpu` als Fallback, zweiter Canvas unter dem 2D-Canvas). Gemessen in Chromium (RX 7900 XTX): 4K-Frame 18,2 ms (CPU) → 6,0 ms (WebGL2) / 6,2 ms (WebGPU) Hauptthread, bei 1280×800 nur 6,2 → 4,5 ms, weil `vello_hybrid` Pfad-Flattening und Strips weiter auf der CPU macht. Ausgabe pixelgleich mit der CPU-Variante, +1 MB gzip. Default für wasm ✅ (`default-features = false` schaltet es ab); Eingabe, Resize und Seitenzoom in Chrome, Firefox, Vivaldi und Safari von Hand bestätigt (auf einem 240-Hz-Display 30 FPS mit CPU, 140–170 FPS mit GPU). Kontextverlust ✅ (WebGL-Kontext oder WebGPU-Device weg: die CPU zeichnet sofort weiter, die GPU startet auf neuem Canvas nach 0,25/1/3/10/30 s neu, danach bleibt es bei der CPU). Offen: transparenter Canvas.
3. ~~Echte Fragmente für `show`/`for_each`~~ ✅ in Zeilen/Spalten (Kinder des Stacks, Gap des Stacks gilt, nichts bleibt zurück wenn `show` leer ist). Mit eigenem Container (`.horizontal()`, `.align()`, `.style()`) oder in anderen Eltern (container, grid, …) bleibt ein Wrapper.
4. ~~Globale Tastenkürzel~~ ✅. ~~Mehrfenster~~ ✅ (`window(open, WindowOptions, view)`, reaktive Titel, `close_window()`, Web: Panels). ~~Fenstergröße/-position, Fenster-Events als Signale~~ ✅ (`use_window()`: Größe, Scale, Fokus, Maximiert, Position + Setter). Position wird jetzt live über eigene winit-Event-Behandlung (`Moved`) aktualisiert.
7. Interaktiver Test des Desktop-Fensters (GPU-Pfad): automatisiert ist nur die Headless-Variante getestet. Das echte Fenster wurde bisher nur von Hand und mit `DELTAUI_FRAME_STATS=1`/`perf` untersucht (siehe Performance-Notizen), z. B. die Last beim Ziehen des Listen-Scrollbalkens. Unter Windows (Acrylic-Blur) und im Browser (`backdrop-filter`) ist der Blur nur kompiliert, nicht gesehen.
8. ~~Gesten, Drag & Drop~~ ✅ (`on_tap/on_long_press/on_drag/on_pinch`, `draggable/drop_target`, `on_file_drop` inkl. eigener Wayland-DnD-Implementierung). Wayland-Dateidrop manuell unter Hyprland bestätigt. Drag aus der App ins OS ✅ für Wayland (eigene `wl_data_source`, unter Hyprland manuell bestätigt) und Web (natives HTML5-Drag, `DownloadURL`). Offen: Drag-out auf Windows (OLE), macOS (NSDraggingSession), X11 (XDND).
9. ~~Fehlende Standard-Widgets~~ ✅ Tooltips, Kontextmenüs, Menü-Buttons, Menüleiste (Untermenüs, Check/Radio, Tastatur), Tabs, Toasts, Tabelle (Sortieren, Spaltenbreite, Auswahl, Zeilenmenü), Baum (lazy Kinder). Gemeinsame Basis: `FloatingLayer` (bleibt im Fenster, Klicks daneben gehen durch) und `InteractWidget` (Rolle/Zustand/Aktionen). `VirtualScroll` als eigene Kopie mit Fix (gestashte Zeilen wurden weiter gelayoutet → Panic bei Tastaturnavigation). Mehrfachauswahl in Tabelle/Baum ✅ (Strg/Umschalt-Klick, Umschalt+Pfeile, Strg+A), dynamische Tabs ✅ (schließen, hinzufügen, umsortieren), Resize-Cursor am Spaltengriff ✅ (`cursor_area`).
5. ~~`view!`-Makro~~ ✅ als `ui!` (Knoten, benannte Argumente, `style { … }`, Interpolation `"{x}"`, `if`/`for`/`match`, `Children`-Slots; alle Beispiele und Galerie-Seiten umgestellt). Theme-Token `font_size` ✅ (`TextSize`-Property in Masonry, abgeleitet `font_small/xsmall/large`). Theme-Token `spacing` ✅ (`space(px)`, Defaults der Controls, Dialoge/Menüs/Tabs/Toasts/Bars).
6. Android (Phase 4): läuft auf echten Geräten (siehe README). Offen: touch-spezifisches Styling, weitere ABIs als arm64, der Android-Workflow der CI ist noch nicht gelaufen.
