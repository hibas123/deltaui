# CI (Woodpecker)

The pipelines are in `.woodpecker/`. Enable the repository in Woodpecker (it needs the forge
webhook, as for any repository); `ci.yaml` then runs on every push and pull request.

| Workflow | When | What |
|---|---|---|
| `ci.yaml` | push, pull request, manual | `cargo fmt --check`; `clippy -D warnings` on our crates, with the test features and with default features; the headless tests (Vello CPU, no GPU or display); `clippy -D warnings` for the web (wasm32) and Windows (MinGW) |
| `android.yaml` | manual, cron | `clippy -D warnings` for Android arm64 with the NDK (r27c, about 600 MB, downloaded each time) |

Run the same checks locally:

```sh
cargo fmt --all --check
cargo clippy --locked --no-deps -p deltaui -p deltaui_reactive -p deltaui_macros -p gallery \
    --all-targets --features deltaui/testing,deltaui/camera,deltaui/icons,deltaui/highlight -- -D warnings -A clippy::cargo_common_metadata
cargo clippy --locked --no-deps -p deltaui -p deltaui_reactive -p deltaui_macros -p gallery \
    --all-targets -- -D warnings -A clippy::cargo_common_metadata
for target in wasm32-unknown-unknown x86_64-pc-windows-gnu; do
    cargo clippy --locked --no-deps -p deltaui -p deltaui_reactive -p gallery --target $target \
        -- -D warnings -A clippy::cargo_common_metadata
done
cargo test --locked --no-fail-fast -p deltaui -p deltaui_reactive -p deltaui_macros -p gallery \
    --features deltaui/testing,deltaui/camera,deltaui/icons,deltaui/highlight
```

## What is linted

Only our crates (`--no-deps`). winit and the other forked crates are dependencies of ours, so
they are not linted (they have upstream's lints, not ours).

## Speed

A cold run compiles every dependency (with optimizations, `[profile.dev.package."*"]`). In a fresh
`rust:1` container on a development machine, compiling and running all tests took about a minute,
and each of the lint and check steps 15 to 20 seconds on top; a CI runner may be slower.
Woodpecker keeps nothing between runs by default. To keep the build, mount a volume for Cargo's
registry and the target directory in the steps of `ci.yaml` (an admin has to mark the repository
*trusted* with *volumes* allowed first):

```yaml
    environment:
      <<: *env
      CARGO_HOME: /cache/cargo
      CARGO_TARGET_DIR: /cache/target
    volumes:
      - deltaui-cache:/cache
```

Alternatives are an S3 cache plugin or `sccache`.

## How it was checked

Each step's commands were run in a clean `docker.io/library/rust:1` container with only the
packages listed in `ci.yaml` installed: 264 tests passed, and format, lint, web and Windows checks
succeeded. The Android workflow (NDK download) has not been run yet, and the pipeline files
themselves have not run on a Woodpecker server.

## Not covered

- The GPU renderer and the platform shells at run time: the tests are headless, and the other
  platforms are only compiled. The scripts in `scripts/` (`bench-desktop.py`, `web-check.py`,
  `android-fps.py`) check those by hand.
- The all-pages-by-theme-switch test (`crates/gallery/tests/theme_editor.rs`) takes about 40
  seconds in a debug build. It runs with the rest; give it its own step if it becomes a problem.
