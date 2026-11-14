# gallery

The showcase app for [deltaui](https://git.hibas.dev/hibas123/deltaui). It has a page for every
widget and feature, a theme editor, and a "Benchmark" page for finding performance problems. It runs
on the desktop, in the browser and on Android. This crate is not published to crates.io.

## Run it

```sh
# Desktop (set DELTAUI_FRAME_STATS=1 to print where each second went)
cargo run -p gallery

# Browser
cd crates/gallery && trunk serve --open

# Web build for deployment
cd crates/gallery && trunk build --release --cargo-profile web

# With the benchmark page (or start on it with DELTAUI_PAGE=bench)
cargo run -p gallery --features bench
```

Dependencies are compiled with optimizations even in dev builds (see the workspace `Cargo.toml`).
Without that, Vello and Parley make debug builds very slow.

## Tests

The gallery's tests use the headless harness and need no window or GPU:

```sh
cargo test -p gallery --features deltaui/testing
```

## Android

The Android app (`libgallery.so`, loaded by the activity) is built with
`cargo rustc --lib --crate-type cdylib`; see `android/` at the repository root.

## Features

| Feature | |
|---|---|
| `node-editor` | The node editor page. |
| `bench` | The "Benchmark" page, a dense dashboard with a lot of live data. |
| `testing` | Enables deltaui's test harness. |

Licensed under either of MIT or Apache-2.0, at your option.
