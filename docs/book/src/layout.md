# Layout

Layout is flexbox and grid, computed by Taffy.

| View | |
|---|---|
| `row`, `column` | Flex in one direction; `gap`, `align`, `justify` |
| `spacer()` | Takes the remaining space in a row or column |
| `wrap` | A row that wraps onto more lines |
| `grid`, `uniform_grid` | Tracks (`Px`, `Fr`, `Percent`, `Auto`) and spans / equal cells |
| `zstack` | Children on top of each other, placed with `.align_self(UnitPoint::..)` |
| `container`, `center`, `place` | One child: wrapped, centered, placed at a point |
| `scroll`, `split` | A scrolling viewport, two panes with a draggable divider |

A child of a row or column is only as large as its content. To take the remaining space, give it
`.flex(1.0)`: the page next to a sidebar needs it, or it gets only the width of its widest child.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let page = ui! {
    row {
        style { fill_height },
        column {
            style { width: 200.0, padding: 8.0, gap: 4.0 },
            text("Inbox"),
            text("Sent"),
        },
        scroll(flex: 1.0) {
            column {
                style { padding: 16.0 },
                text("Messages"),
            }
        },
    }
};
# }
```

<details>
<summary>Without the macro</summary>

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let page = row((
    column((text("Inbox"), text("Sent"))).style(|s| s.width(200.0).padding(8.0).gap(4.0)),
    scroll(column(text("Messages")).style(|s| s.padding(16.0))).flex(1.0),
))
.style(|s| s.fill_height());
# }
```

</details>

## Grids

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let form = grid([Track::Px(120.0), Track::Fr(1.0)], [Track::Auto; 3])
    .cell(0, 0, text("Name"))
    .cell(1, 0, text_input(signal(String::new())))
    .cell(0, 1, text("Notes"))
    .cell(1, 1, text_area(signal(String::new())))
    .span(0, 2, 2, 1, button("Save"))      // column, row, columns, rows
    .style(|s| s.gap(8.0));
# }
```

## Responsive layouts

`use_window()` tells the window's size, reactively. Choose a layout by it:

```rust,no_run
# use deltaui::prelude::*;
# fn wide() -> impl View { text("") }
# fn narrow() -> impl View { text("") }
# fn main() {
let win = use_window();
let page = show(move || win.width() >= 700.0, wide).fallback(narrow);
# }
```

The theme's `breakpoints` (`compact` 760 and `wide` 1200 px by default) name the classes:
`is_compact()` and `size_class()` are the window's. A view that sits in a sidebar layout, a split
pane or a dialog has less room than the window, so `responsive` asks for the class of its *own*
width instead, and builds again when it crosses a breakpoint, in the same frame:

```rust,no_run
# use deltaui::prelude::*;
# use deltaui::responsive;
# fn main() {
let form = responsive(|class| match class {
    SizeClass::Compact => column((text("Name"), text_input(signal(String::new())))).into_any(),
    _ => row((text("Name"), text_input(signal(String::new())))).into_any(),
});
# }
```

`.on_width(|w| ..)` calls a closure with any view's laid-out width when it changes, for your own
breakpoints. For a column that should be as wide as its room but not wider, no width has to be
computed at all: `s.fill_width().max_width(820.0)`.

`sidebar(..).collapse_below(700.0)` shows only icons in a narrow window, and `wrap` lets a row of
buttons break onto more lines on a phone.
