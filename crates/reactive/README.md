# deltaui_reactive

Fine-grained reactivity for [deltaui](https://crates.io/crates/deltaui): signals, memos and
effects in the style of SolidJS, plus a single-threaded async executor that works on the desktop
and in the browser. It has no GUI dependency and can be used on its own.

- `Signal` is `Copy`, so it moves into closures freely.
- Everything created inside an `Owner` is cleaned up when the owner is disposed.
- Dependencies are tracked automatically: reading a signal inside a `memo` or `effect` subscribes to it.
- The reactive graph is thread-local and meant to live on one (the UI) thread.

```rust
use deltaui_reactive::*;

let (_, owner) = create_root(|| {
    let count = signal(1);
    let double = memo(move || count.get() * 2);

    effect(move || println!("double is {}", double.get()));   // prints 2

    count.set(5);                                              // prints 10
    batch(|| {
        count.set(6);
        count.set(7);
    });                                                        // prints 14, once
});
owner.dispose();
```

## What is in it

| | |
|---|---|
| `signal`, `memo`, `effect`, `batch`, `untrack` | The reactive primitives. |
| `create_root`, `Owner`, `on_cleanup` | Scopes and cleanup. |
| `provide_context`, `use_context` | Dependency injection down the owner tree. |
| `store`, `Store`, `StoreVec` | One signal per struct field (with `#[derive(Store)]` from `deltaui_macros`). |
| `spawn_local`, `run_tasks`, `unblock` | A local async executor. Tasks belong to their owner and are cancelled with it. |
| `resource`, `action`, `SuspenseContext` | Async data loading and mutations with loading and error state. |
| `sleep`, `interval`, `timeout`, `debounced`, `tween` | Timers and animation. |
| `RemoteSetter` | Write a signal from another thread. |

The executor does nothing by itself: the host calls `run_tasks()` from its event loop and registers a
wake-up with `set_wake_handler`. `deltaui` does this for you.

## Benchmarks

`cargo run --release -p deltaui_reactive --example bench` runs rough scaling checks for the graph.

Licensed under either of MIT or Apache-2.0, at your option.
