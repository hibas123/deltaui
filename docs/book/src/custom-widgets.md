# Custom widgets

Most custom widgets are components: functions that combine existing widgets. When that isn't
enough, there are three levels below.

## Drawing: `canvas`

`canvas(|painter, size| ..)` draws whatever you like and draws again when a signal it read
changes. Add gestures (`on_drag`, `on_pinch`, `on_tap`) to make it interactive.

The painter is a [`deltaui::draw::Painter`](https://docs.rs/deltaui/latest/deltaui/draw/): it
fills and strokes kurbo shapes with colors, gradients and images, draws a line of text and soft
shadows, and nests transforms, clips and translucent layers.

```rust,no_run
# use deltaui::prelude::*;
use deltaui::kurbo::{Affine, Circle, Rect, Stroke};

# fn main() {
let dial = canvas(move |p, size| {
    let center = (size.width / 2.0, size.height / 2.0);
    p.fill(Circle::new(center, 40.0), theme().control).draw();
    p.stroke(Circle::new(center, 40.0), &Stroke::new(2.0), theme().accent).draw();
    p.with_transform(Affine::translate(center) * Affine::rotate(0.8), |p| {
        p.fill_rect(Rect::new(-2.0, -36.0, 2.0, 0.0), theme().accent);
    });
    p.text("42", (center.0 - 8.0, center.1 + 8.0), 14.0, theme().text);
});
# }
```

The drawing crate below it is in `deltaui::low_level` (`imaging`, `paint_sink`) for what the
painter doesn't offer; it changes when deltaui's renderer does.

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
