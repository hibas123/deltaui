# deltaui_reactive

Fine-grained reactivity for [deltaui](https://crates.io/crates/deltaui): signals, memos and
effects in the style of SolidJS, plus a single-threaded async executor that works on the desktop
and in the browser. `Signal` is `Copy`, so it moves into closures freely, and everything created
inside an `Owner` is cleaned up when the owner is disposed.

Most people use it through `deltaui`, which re-exports it.

Licensed under either of MIT or Apache-2.0, at your option.
