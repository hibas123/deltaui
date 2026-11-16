# Custom widgets

Most custom widgets are components: functions that combine existing widgets. When that isn't
enough, there are three levels below.

## Drawing: `canvas`

`canvas(|painter, size| ..)` draws whatever you like and draws again when a signal it read
changes. Add gestures (`on_drag`, `on_pinch`, `on_tap`) to make it interactive.

## Where a view is: `NodeRef`

`.node_ref(&r)` remembers the node a view built, and `r.rect()` tells where it is, in window
coordinates. `.clip()` cuts off what a view draws outside its box.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let anchor = NodeRef::new();
let b = button("Menu").node_ref(&anchor).on_click(move || {
    if let Some(rect) = anchor.rect() {
        println!("the button is at {rect:?}");
    }
});
# }
```

## The node tree: `deltaui::low_level`

A view is anything that builds an `Element`, a node of the tree. The tree is in
`deltaui::low_level`, which follows the internals and is less stable than the rest of the API:
`with_tree(|t| t.new_custom(Custom { measure, draw, inherit }))` makes a leaf that reports its
own size and draws itself, the tree's setters attach behavior, and `Element::new(node)` makes it a
view. The `custom_widget` example in the repository builds one with its size, drawing and clicks.
