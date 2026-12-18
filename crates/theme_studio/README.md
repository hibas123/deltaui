# theme-studio

A theme editor for [deltaui](https://github.com/hibas123/deltaui), with an MCP server that sets
theme parameters and renders previews, so an assistant can make themes too. Not published to
crates.io.

```sh
cargo run -p theme-studio -- my-theme.json        # the editor window
cargo run -p theme-studio -- mcp my-theme.json    # the MCP server (stdin/stdout)
cargo run -p theme-studio -- render my-theme.json out.png overview
```

See [`docs/theme-studio.md`](../../docs/theme-studio.md).
