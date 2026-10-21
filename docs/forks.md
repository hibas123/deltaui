# Forks and patches

deltaui builds on Masonry and a few other crates that need changes we can't wait for upstream
to make. Each is a fork on `git.hibas.dev`, pinned by commit in the workspace `Cargo.toml`
(`rev = "…"`). Every fork has a branch named `deltaui` that carries our commits on top of the
upstream release or commit, and a `PATCHES.md` that lists each change and why it exists. There
is no `vendor/` directory.

| Crate | Fork | Based on | Why |
|---|---|---|---|
| `masonry`, `masonry_core`, `masonry_winit` | `deltaui/xilem` | linebender/xilem `271a27a` | Per-corner radius, accent bars and corner marks, inherited properties (text color), the `hovered-within` class, the update-properties pass, stacked-shadow fallback, progress-bar label, `Portal::follow_end`, text-area scrolling to the caret. See `masonry/PATCHES.md`. |
| `winit` | `deltaui/winit` | tag `v0.30.13` | Android soft-keyboard text input (`TextEvent` to IME events). |
| `accesskit_android` | `DeltaUI/accesskit` | release `0.7.5` | A Java exception while raising events no longer aborts the app. |
| `imaging_vello_hybrid` | `DeltaUI/imaging` | release `0.0.1` | Keeps the native scene (and the glyph caches in it) between frames. |

`masonry` and `masonry_winit` are git dependencies; the others replace their crates.io
versions through `[patch.crates-io]`. The forks depend on the crates.io versions of their
siblings, so the dependency graph has no second copies of `dpi`, `accesskit` or `wgpu`.

## Changing a fork

1. Commit to the fork's `deltaui` branch and add the change to its `PATCHES.md`.
2. Push, then put the new commit in `rev = "…"` in the workspace `Cargo.toml`.
3. `cargo update -p <crate>` if Cargo asks, and run the tests: the headless harness exercises
   the Masonry patches (`crates/deltaui/tests`).

## Rebasing on upstream

Rebase the `deltaui` branch on upstream's new release or commit, resolve conflicts (the
styling patches are in `masonry/src/properties` and the passes in `masonry_core/src/passes`),
and pin the result. The longer a rebase waits, the more there is to resolve. Changes that
aren't specific to deltaui (the update-properties order, the `hovered-within` class, the
progress-bar label, `follow_end`) are candidates to send upstream, which would shrink the
fork.

## Dropping a patch

`winit`: once 0.31 or later handles Android IME itself, remove the `[patch.crates-io]` entry.
The others: when upstream has the change, rebase, drop the commit, and update `PATCHES.md`.
