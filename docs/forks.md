# Forks and patches

deltaui builds on a few crates that need changes we can't wait for upstream to make. Each is a fork (on `git.hibas.dev`) whose patched crates are **published on crates.io
under the `deltaui_` prefix**, so `deltaui` itself can be published: a crate on crates.io can't
depend on git repositories, and `[patch.crates-io]` isn't passed on to the people who depend
on it.

The published crates keep the original *library* name (`[lib] name = "winit"`), and the
workspace renames the dependency (`package = "deltaui_winit"`), so the code says `winit::…`.

Every fork has a branch with our commits on top of the upstream release or commit, and a
`PATCHES.md` that lists each change and why it exists. The renames for crates.io are one more
commit on top (`publish` branches).

| Published as | Fork | Based on | Why |
|---|---|---|---|
| `deltaui_winit` | `deltaui/winit` | tag `v0.30.13` | Android: soft-keyboard text input (`TextEvent` to IME events), the editor action as an Enter key, `Destroy` leaves the event loop, the time of a touch event. See `PATCHES.md`. |
| `deltaui_accesskit_winit` | `DeltaUI/accesskit` (branch `publish-0.25`) | release `0.34.2` | Unchanged, but it has to use `deltaui_winit`; the other accesskit crates (`accesskit_android` 0.9.1 among them) are upstream's. Used on Windows, macOS and Android; on Linux we use `accesskit_unix` directly (`access.rs`), because the adapter inside accesskit_winit waits for `ScreenReaderEnabled`, which at-spi2-core 2.60+ no longer has. See `adapters/winit/PATCHES.md`. |
| `deltaui_vello_common`, `deltaui_vello_cpu`, `deltaui_vello_gpu`, `deltaui_glifo` | `deltaui/vello` (branch `publish-0.4`) | tag `sparse-strips-v0.4.0` | `ClipContext` remembers the strips of clip paths (a seventh of the main thread on a phone), and the strip generator reuses the strips of paths drawn the same way in two frames in a row. Only `vello_common` has changes; the other three depend on it and follow. Drop when the caches are upstream. See `PATCHES.md`. |

Every crate that depends on `winit` must be one of ours, otherwise the build gets two copies of
winit (and event types that don't match). The forks depend on the crates.io versions of their
other siblings (`accesskit`, `ui-events`, `dpi`, `wgpu`, …), so the dependency graph has no second
copies of those either.

## Publishing order

Each crate can only be published after the ones it depends on:

1. `deltaui_vello_common`, then `deltaui_glifo`, then `deltaui_vello_cpu` and `deltaui_vello_gpu`
2. `deltaui_winit`
3. `deltaui_accesskit_winit`
4. `deltaui_reactive`, `deltaui_macros`, `deltaui`

`scripts/publish.py` does this: it lists every crate whose version isn't on crates.io yet and
what stands in the way (a fork not on its publish branch, uncommitted changes, deltaui still
asking for the old version), and `scripts/publish.py --publish` publishes them in this order.
The forks are expected in `../deltaui-forks` (`DELTAUI_FORKS` for another place). A published
version can't be changed, only yanked.

## Changing a fork

1. Commit to the fork and add the change to its `PATCHES.md`.
2. Raise the version of the crate (a published version can't be replaced) and of the fork
   crates that depend on it, raise the version in the workspace `Cargo.toml`, commit both and run
   `scripts/publish.py --publish`.
3. Run the tests (`crates/deltaui/tests`); the Android patches need a run on a device.

To try a change before publishing, pass the fork's directory in a config file:
`cargo --config local.toml test`, with `[patch.crates-io] deltaui_winit = { path = "…" }`.

## Rebasing on upstream

Rebase the fork's branch on upstream's new release or commit, resolve conflicts, and publish
the result with new versions. The longer a rebase waits, the more there is to resolve. Changes
that aren't specific to deltaui are candidates to send upstream, which shrinks the fork.

## Former forks

`imaging_vello_hybrid` (`DeltaUI/imaging`, published as `deltaui_imaging_vello_hybrid`) and
the upstream `imaging_vello_cpu` and `imaging_wgpu` are no longer dependencies: deltaui replays
its `imaging` scenes into Vello itself (`src/render/`), on the GPU and the CPU with the same
Vello fork. Scene reuse, the image registry, lazy clips and the atlas options moved there; the
glyph image cache is now Vello's own (`glifo`). The published versions stay on crates.io.

`deltaui_accesskit_android` is no longer needed: upstream `accesskit_android` checks that
accessibility is on before it raises events (0.8, accesskit #803), which is what the patch was
for (a screen reader or uiautomator disconnecting aborted the app).

Masonry (`deltaui/xilem`, published as `deltaui_masonry*`, `deltaui_tree_arena` and
`deltaui_include_doc_path`) is no longer a dependency: deltaui has its own core, and the layout
and property value types and the box and text painting helpers were copied into `layout/`,
`properties/` and `paint_util.rs`. The published versions stay on crates.io (old deltaui
versions resolve them); the fork gets no more changes.

`ui-events-winit` (`deltaui_ui_events_winit`, unchanged but for the `deltaui_winit` dependency)
was replaced in 0.0.40 by deltaui's own translation of winit events (`winit_input.rs`, with the
key tables taken from it); the published versions stay for older deltaui versions.

## Dropping a patch

`deltaui_winit`: once winit 0.31 or later handles Android IME itself, depend on the real
`winit` again (and on the upstream `accesskit_winit`, which then has nothing to patch). The others: when upstream has the change, drop the commit and depend on the
upstream crate.
