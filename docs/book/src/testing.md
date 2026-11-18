# Testing

The `testing` feature has a headless harness: it builds your view without a window or a GPU,
clicks and types into it, and renders it to a picture.

```toml
[dev-dependencies]
deltaui = { version = "0.5", features = ["testing"] }
```

```rust,no_run
# #[cfg(feature = "testing")]
# mod example {
# use deltaui::prelude::*;
use deltaui::testing::Harness;

fn counter() -> impl View {
    let count = signal(0);
    column((
        text(move || format!("Count: {}", count.get())),
        button("+").on_click(move || count.update(|c| *c += 1)),
    ))
}

#[test]
fn counts() {
    let mut h = Harness::new(counter);
    h.click_text("+");
    assert!(h.find_text("Count: 1").is_some());
    h.render().save("counter.png").unwrap();   // the CPU rasterizer, no GPU needed
}
# }
# fn main() {}
```

The harness can also type (`type_text`, `press_key`), drag, scroll, pinch, drop files, resize the
window, switch the system's dark mode and read the accessibility tree. `pump_until(..)` runs
timers and tasks until a condition holds.

`accessibility_tree()` is the tree a screen reader gets and `accessibility_action(..)` sends what
it would send, so a widget's screen reader support is tested like its looks:

```rust,no_run
# use deltaui::prelude::*;
# use deltaui::testing::Harness;
# use deltaui::accesskit::{Action, ActionRequest, Role, TreeId};
# fn main() {
let volume = signal(0.5);
let mut h = Harness::new(move || row(labelled(text("Volume"), slider(volume, 0.0..=1.0).step(0.1))));
let tree = h.accessibility_tree();
let (id, node) = tree.nodes.iter().find(|(_, n)| n.role() == Role::Slider).unwrap();
assert_eq!(node.label(), Some("Volume"));
assert_eq!(node.numeric_value(), Some(0.5));
h.accessibility_action(ActionRequest {
    action: Action::Increment,
    target_tree: TreeId::ROOT,
    target_node: *id,
    data: None,
});
assert!((volume.get_untracked() - 0.6).abs() < 1e-9);
# }
```

## Screenshots of a running app

Any app renders a screenshot headlessly when it is built with `testing`. A script of steps
drives it first:

```sh
DELTAUI_SCREENSHOT=out.png DELTAUI_SCRIPT="click:Inputs;input:0;type:Hi;enter" \
  cargo run -p gallery --features testing
```

`scripts/screenshots.sh` in the repository makes the README's pictures this way.
