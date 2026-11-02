# Forks and patches

deltaui builds on a few crates (deltaui no longer depends on Masonry: its layout and property value types, and the box and text painting helpers, are copied into `layout/`, `properties/` and `paint_util.rs`) that that need changes we can't wait for upstream
to make. Each is a fork (on `git.hibas.dev`) whose patched crates are **published on crates.io
under the `deltaui_` prefix**, so `deltaui` itself can be published: a crate on crates.io can't
depend on git repositories, and `[patch.crates-io]` isn't passed on to the people who depend
on it.

The published crates keep the original *library* name (`[lib] name = "masonry"`), and the
workspace renames the dependency (`package = "deltaui_winit"`), so the code says `winit::…`.

Every fork has a branch with our commits on top of the upstream release or commit, and a
`PATCHES.md` that lists each change and why it exists. The renames for crates.io are one more
commit on top (`publish` branches).

| Published as | Fork | Based on | Why |
|---|---|---|---|
| `deltaui_masonry`, `deltaui_masonry_core`, `deltaui_masonry_winit`, `deltaui_masonry_imaging`, `deltaui_masonry_testing` | `deltaui/xilem` | linebender/xilem `271a27a` | Per-corner radius, accent bars and corner marks, inherited properties (text color), the `hovered-within` class, the update-properties pass, stacked-shadow fallback, progress-bar label, `Portal::follow_end`, text-area scrolling to the caret. See `masonry/PATCHES.md`. |
| `deltaui_tree_arena`, `deltaui_include_doc_path` | `deltaui/xilem` | linebender/xilem `271a27a` | Unchanged, but the Masonry crates need the versions from that commit (not the released ones). |
| `deltaui_winit` | `deltaui/winit` | tag `v0.30.13` | Android soft-keyboard text input (`TextEvent` to IME events). |
| `deltaui_accesskit_android` | `DeltaUI/accesskit` | release `0.7.5` | A Java exception while raising events no longer aborts the app. |
| `deltaui_accesskit_winit` | `DeltaUI/accesskit` | release `0.32.2` | Unchanged, but it has to use `deltaui_winit` and `deltaui_accesskit_android`. Used on Windows, macOS and Android; on Linux we use `accesskit_unix` 0.22 directly (`access.rs`), because the adapter inside 0.32.2 waits for `ScreenReaderEnabled`, which at-spi2-core 2.60+ no longer has. |
| `deltaui_ui_events_winit` | fork of endoli/ui-events | tag `v0.3.0` | Unchanged, but it has to use `deltaui_winit`. |
| `deltaui_imaging_vello_hybrid` | `DeltaUI/imaging` | release `0.0.1` | Keeps the native scene (and the glyph caches in it) between frames; lazy clips; depends on the `deltaui_vello_*` forks. |
| `deltaui_vello_common`, `deltaui_vello_cpu`, `deltaui_vello_hybrid` | `deltaui/vello` | linebender/vello `6a8d981c` (sparse strips `0.0.7`) | `ClipContext` remembers the strips of clip paths (a seventh of the main thread on a phone). Only `vello_common` has a change; the other two follow it. Drop when it is upstream. See `PATCHES.md`. |

Every crate that depends on `winit` must be one of ours, otherwise the build gets two copies of
winit (and event types that don't match). The forks depend on the crates.io versions of their
other siblings (`accesskit`, `ui-events`, `dpi`, `wgpu`, …), so the dependency graph has no second
copies of those either.

## Publishing order

Each crate can only be published after the ones it depends on:

1. `deltaui_vello_common`, then `deltaui_vello_cpu` and `deltaui_vello_hybrid`
2. `deltaui_winit`, `deltaui_accesskit_android`, `deltaui_imaging_vello_hybrid`,
   `deltaui_tree_arena`, `deltaui_include_doc_path`
3. `deltaui_accesskit_winit`, `deltaui_ui_events_winit`, `deltaui_masonry_core`
4. `deltaui_masonry_testing`, `deltaui_masonry`, `deltaui_masonry_imaging`
5. `deltaui_masonry_winit`
6. `deltaui_reactive`, `deltaui_macros`, `deltaui`

Use `cargo publish --dry-run` first. A published version can't be changed, only yanked.

## Changing a fork

1. Commit to the fork and add the change to its `PATCHES.md`.
2. Raise the version of the crate (a published version can't be replaced), publish it and the
   crates that depend on it, and raise the version in the workspace `Cargo.toml`.
3. Run the tests: the headless harness exercises the Masonry patches (`crates/deltaui/tests`).

To try a change before publishing, pass the fork's directory in a config file:
`cargo --config local.toml test`, with `[patch.crates-io] deltaui_masonry = { path = "…" }`.

## Rebasing on upstream

Rebase the fork's branch on upstream's new release or commit, resolve conflicts (the
styling patches are in `masonry/src/properties` and the passes in `masonry_core/src/passes`),
and publish the result with new versions. The longer a rebase waits, the more there is to
resolve. Changes that aren't specific to deltaui (the update-properties order, the
`hovered-within` class, the progress-bar label, `follow_end`) are candidates to send upstream,
which would shrink the fork.

## Dropping a patch

`deltaui_winit`: once winit 0.31 or later handles Android IME itself, depend on the real
`winit` again (and on the upstream `accesskit_winit` and `ui-events-winit`, which then have
nothing to patch). The others: when upstream has the change, drop the commit and depend on the
upstream crate.
