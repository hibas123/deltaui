# Theme Studio

A small tool for making deltaui themes: an editor window, and an MCP server so an assistant
can set theme parameters and look at previews. It lives next to the gallery in
`crates/theme_studio` (not published to crates.io).

```sh
cargo run -p theme-studio -- my-theme.json        # the editor window
cargo run -p theme-studio -- mcp my-theme.json    # an MCP server on stdin/stdout
cargo run -p theme-studio -- render my-theme.json out.png forms 800x700   # a PNG, no window
```

On Arch Linux a tag build publishes it as the package `deltaui-theme-studio` (binary
`/usr/bin/theme-studio`; see [ci.md](ci.md#arch-packages)), so `theme-studio mcp` can be used
as the MCP command without a checkout.

Both modes work on one **theme file**: the JSON `Theme::from_json` reads (see
`theme_serde`), a base theme plus only the values that differ:

```json
{ "base": "dark", "colors": { "accent": "#10b981" }, "radius": 2 }
```

The file is the shared state. The window saves to it a moment after each change, and the MCP
server writes it after each call; each reads it again when the other changed it. So you can
sit in the window while an assistant works, and see its changes appear (and change a color
yourself, and the assistant sees it on its next call). Without a file the theme lives in
memory only.

## The window

- **Left:** the base theme, sliders for corner radius, font size, spacing, control height and
  border width, every color token (bold means the file sets it; muted means it follows the
  base) and a color picker for the selected one. "Follow the base theme" removes a color from
  the file again.
- **Right:** the preview in the theme being edited, in five scenes (overview, forms, data,
  overlays, palette), the file as JSON, and a contrast report. The preview is drawn inside
  `themed(..)`, so the window's own controls keep a fixed look however wild the theme gets.
- **Top:** undo and redo, open a theme (file or clipboard), save a copy, and copy the theme
  as a file, as Rust (`Theme::to_rust`) or as base64 for an environment variable.

Things a theme file can say that the window has no control for (shadows, motion, the
per-widget `components` styles) are edited in the file, or by the assistant; the window keeps
them and shows their effect.

## The MCP server

Add it to an MCP client, e.g. in Claude Code:

```sh
claude mcp add theme-studio -- cargo run -q -p theme-studio -- mcp my-theme.json
```

or in an `.mcp.json`:

```json
{ "mcpServers": { "theme-studio": {
    "command": "cargo",
    "args": ["run", "-q", "-p", "theme-studio", "--", "mcp", "my-theme.json"] } } }
```

The file argument is optional. Without one the theme lives in memory, and the assistant can
create a file with `save_theme` (given a path) or open an existing one with `import_theme`; the
server then works on that file like one it was started with.

(Build once with `cargo build -p theme-studio` and point `command` at
`target/debug/theme-studio` for a fast start.) The server speaks plain JSON-RPC over stdio
and renders previews headlessly with the CPU rasterizer: no window, no GPU.

| Tool | |
|---|---|
| `get_theme` | The theme file, or with `resolved: true` every value of the finished theme. |
| `set_theme` | A JSON merge patch: objects merge, `null` removes a key. A wrong key or value is refused with a message naming it, and nothing changes. |
| `generate_palette` | All colors from an accent color and a mode (and an optional tint for the greys). The quickest start. |
| `preview` | A PNG of a scene (`overview`, `forms`, `data`, `overlays`, `palette`). `hover` shows a widget hovered, `theme` tries a patch without keeping it, `save_to` also writes the file. |
| `check_contrast` | WCAG contrast of text on background, surface, controls and accent, the focus ring and input borders. |
| `describe_parameters` | Every key of a theme file and what each color is for. |
| `reset_theme`, `export_theme`, `import_theme`, `save_theme` | Start over from a base; get the theme as JSON, complete JSON, base64 or Rust; `import_theme` opens a file and `save_theme` creates one, and both make it the file being worked on. |

A good loop for an assistant: `generate_palette` for the look, `preview` to see it, `set_theme`
for what the palette cannot say (radius, shadows, component styles), `check_contrast` before
it is done.

## Tests

```sh
cargo test -p theme-studio
```

The tests drive the window with the headless `Harness`, run the real binary as an MCP server
over a pipe, and render every scene.
