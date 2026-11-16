# 07 Visual quality and theming

State: deltaui 0.0.38 (`0cd0cf2`). Paths are relative to `crates/deltaui/src`.

## Basis

Visual judgments rest on renders made in this audit, all in `docs/audit/scratch/shots/`:

- headless CPU renders of the current gallery (980×680, dark): `inputs-dark.png`, `forms.png`,
  `table.png`, `more.png`, `overlays.png`, `visuals.png`, `menus.png`;
- headless Chromium, light theme, bundled Roboto: `web-off.png` (CPU), `web-webgpu.png`;
- the phone (1440×3216, GPU): `android-1.png` to `android-9.png`.

No render of a real Linux GPU window was looked at (the Hyprland workspace used for the runs is
not visible), and nothing was compared pixel by pixel between renderers. Statements about how
the GPU path *looks* are therefore from the code and the phone screenshots only.

## What is good

- The default dark and light themes are coherent and restrained: consistent radii, one accent,
  readable contrast, sensible spacing. Dialogs have a scrim, a border and a soft shadow
  (`overlays.png`); the sidebar, tabs, tables, date and tag inputs look like one family
  (`more.png`, `table.png`). The same page looks the same on the web and headless
  (`web-webgpu.png` vs `inputs-dark.png`), which is the point of a self-drawn toolkit.
- The token model is good (`theme.rs:31-105`, `docs/theming.md`): colours, one radius with derived
  small/large/pill, a spacing unit that scales control padding, a `Shape` for border widths and
  corner style, shadow tokens, per-component style overrides (`Components`), runtime switching,
  and `Theme::to_rust()` to export an edited theme. Cybercore shows the model can carry a very
  different look (cut corners, glows, corner marks).
- Styles are layered so a widget's own look and the user's `.style(..)` do not undo each other
  (`tree.rs:551-570`), text colour is inherited, and hover/pressed/focused/disabled variants are
  first-class (`style.rs:423-449`).
- Touch details are cared for: no focus ring after a tap (`input.rs:637-645`), selection handles
  and a toolbar in text fields, edge swipes, the system-bar icons follow the theme.

---

## VIS-01 Blur looks different depending on the renderer

- **Category:** visual consistency across platforms
- **Severity:** medium
- **Evidence (read):** Vello Hybrid cannot draw blurred shapes, so when a GPU backend is active
  `set_blurred_shapes_supported(false)` is set (`gpu.rs:484-488`) and box shadows are drawn as
  "an approximation of stacked rounded rectangles", while the CPU renderer "blurs for real"
  (`gpu.rs:490-491`). Text shadows and glows on the GPU path are the text drawn nine more times
  with a low alpha, with the blur radius capped at 3 px (`paint.rs:300-341`), against a real
  drop-shadow filter on the CPU path (`:342-355`). The flag is one process-wide value set when
  the last window's backend is created. The web starts on the CPU renderer and switches to the GPU
  once it is up (`web.rs:292-296`), so shadows change after the first frames.
- **Not measured:** how visible the difference is. To measure: render one page with
  `DELTAUI_RENDERER=cpu` and with the GPU on a visible Linux window and diff the screenshots; the
  Cybercore theme (glows) is the worst case.
- **Impact:** G6 ("consistent look across platforms"). The same app has soft shadows where the
  GPU is missing and banded ones where it is present; a glow larger than 3 px is not possible on
  the default renderer.
- **Proposed fix:** rasterize blurred shadows once per (size, radius, blur, colour) on the CPU
  into an image and draw it as a nine-patch on both paths: the fork already caches glyph images
  the same way (`deltaui-forks/imaging/imaging_vello_hybrid/PATCHES.md`). Text glows: blur the
  glyph coverage image. Then remove the flag.
- **Effort:** M
- **Breaking change:** no

## VIS-02 Text is drawn without hinting and laid out on the logical pixel grid

- **Category:** text rendering
- **Severity:** medium
- **Evidence (read):** every `render_text` call passes `hint = false` (`paint.rs:319-356`,
  `widgets/editor.rs:399-429`). Text is shaped once at scale 1 with Parley's advance quantization
  on (`text.rs:336-346`, `shape(text, style, 1.0)` → `ranged_builder(fcx, text, scale, true)`),
  and the finished window scene is scaled by the display's factor afterwards
  (`desktop.rs:511-517`). On a 1× display stems fall between pixels (softer text than GTK or Qt
  with hinting); at fractional scales (1.25, 1.5) advances that were rounded to whole logical
  pixels are multiplied, so glyph spacing is not on the device grid.
- **Hypothesis:** the visible effect. The headless renders at 1× (`inputs-dark.png`) look
  acceptable but soft; nothing was looked at on a 1.25× or 1.5× display. To verify: screenshots
  of body text at 1×, 1.25×, 1.5× next to a native app.
- **Impact:** G6 (typography), mostly on Linux and Windows desktops with ordinary-density
  monitors.
- **Proposed fix:** shape at the window's scale (the `scale` parameter exists) and snap
  baselines to device pixels; enable vertical hinting at integer scales (the glyph cache in the
  fork is keyed by device size already). Layout in logical units stays as it is.
- **Effort:** M
- **Breaking change:** no

## VIS-03 Nothing moves

- **Category:** animation
- **Severity:** medium
- **Evidence:** MIS-09 (only the spinner, the indeterminate progress bar and the skeleton
  animate; no transitions, no enter/exit animation). Motion on the phone was not observed
  directly: the screenshots are stills taken 1.5 s after each tap.
- **Impact:** G6 names animation. State changes that snap read as "web page from 2005" next to
  native toolkits, and motion is also how users track what changed (a row removed, a panel
  opened).
- **Proposed fix:** MIS-09, with defaults in the theme: 120 ms for colours, 180 to 220 ms for
  position/size, an ease-out curve; off under "reduce motion".
- **Effort:** L (shared with MIS-09)
- **Breaking change:** no

---

## Low-severity findings

| ID | Title | Category | Evidence | Impact | Proposed fix | Effort | Breaking |
|---|---|---|---|---|---|---|---|
| VIS-04 | Controls have different heights, so form rows have an uneven rhythm | defaults | `inputs-dark.png`: text field and select about 34 px, number input 34 px, switch 22 px, slider and radio about 20 px; rows of the same form are 44 px, 32 px and 30 px apart. Labels sit on the top line of their control rather than its centre | G6 | One `control_height` token; `field`/form rows centre the label on the first line of the control | S | no |
| VIS-05 | `wrap` centres items of different heights on the cross axis | defaults | `more.png`: the "Dates" and "Range and tags" cards start at different y; `widgets/extras.rs:240` sets `AlignItems::CENTER` | G6 | Default to start (top) alignment, keep centre as an option | S | yes (default changes) |
| VIS-06 | Scroll bars are not part of the theme and do not react | theming | Fixed colour `rgba(160,165,180,110)`, 4 px wide, 2 px radius, always visible while there is overflow, no hover or pressed state, 12 px grab zone (`paint.rs:213-241`, `input.rs:298`); the text area draws its own with a theme colour (`widgets/editor.rs:417-424`) | G6 | `Theme::scrollbar` (colour, width, auto-hide, hover width); one implementation | S | no |
| VIS-07 | A focus ring appears on the first item when the drawer is opened by touch | touch polish | `android-7.png`: "Zähler" has the blue ring after tapping the menu button. Focus that is moved by code does not get `focus_hidden` (`input.rs:1085-1104`), only focus from a touch press does (`:637-645`) | G6 | Carry "the last input was touch" into programmatic focus | S | no |
| VIS-08 | A small empty pill is left over on the phone after a text field was used | artifact (hypothesis) | `android-7.png`, at about (580, 750) px over the "Eingaben" entry, after typing in the To-dos field, pressing Back and opening the drawer. Hypothesis: the touch-selection toolbar or caret handle layer (`widgets/touch_selection.rs`) is not removed when the field loses focus through Back. To verify: repeat the steps with `adb` and dump the layers | G6 | Remove the selection layers on blur and on Back | S | no |
| VIS-09 | Composing text is not marked | IME feedback | See MIS-05 (`android-5.png`: "teh" while composing has no underline) | G6, G3 | Underline the preedit range | S | no |
| VIS-10 | The toolbar separator renders as a short block | artifact (hypothesis) | `more.png`: between the search icon and the check toggle there is a grey block of about 8×18 px instead of a 1 px line (`widgets/bars.rs:278-279` uses a divider; `widgets/controls.rs:965-977`). To verify: zoom a render of the toolbar | G6 | A 1 px line with the toolbar's height minus padding | S | no |
| VIS-11 | The theme has no tokens for motion, focus-ring geometry or control height, and no font-weight scale | theming | `Theme` fields (`theme.rs:31-105`): colours, radius, font size and family, spacing, shape, shadows, components. Focus ring width/offset, durations, easings and weights are constants in widgets | G6 | Add them with VIS-03/VIS-04 | S | no |
