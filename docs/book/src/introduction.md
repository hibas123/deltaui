# deltaui

deltaui is a GUI library for Rust with fine-grained reactivity in the style of SolidJS. It
draws everything itself: [Taffy](https://github.com/DioxusLabs/taffy) lays out its node tree,
[Parley](https://github.com/linebender/parley) shapes and edits the text and
[Vello](https://github.com/linebender/vello) draws it, on the GPU or with a CPU rasterizer.

- **Components run once.** There is no virtual DOM and no diffing. A component builds its
  widgets once; a signal that changes writes straight into the widgets that read it.
- **Async is built in.** Resources, actions, timers and tasks are cancelled with the
  component that started them.
- **Typed styles, no CSS.** Styles are Rust closures over a `Style` value, themes restyle
  every widget and can be switched at run time.
- **One code base** for Linux (Wayland), Android and the web, with Windows next and X11 and
  macOS following.
- **Testable.** A headless harness clicks, types and renders pictures without a window or a
  GPU.

This book explains the concepts and shows the API in use. The [API
reference](https://docs.rs/deltaui) has every function, and the gallery (`cargo run -p
gallery`) shows every widget running.

Examples in this book are written with the [`ui!` macro](ui-macro.md), which is the shorter way
to write a view tree. Every example has the same code written with the builder functions in a
collapsed block below it; both styles produce the same widgets and can be mixed freely.
