//! A small builder over the current tree. Defaults follow deltaui: `col` aligns children to the
//! start, `row` centers them, both with an 8 px gap; `boxed` stretches its child.

use std::rc::Rc;

use deltaui_reactive::effect;
use masonry::peniko::Color;
use taffy::prelude::*;
use taffy::Style;

use crate::tree::with_tree;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct N(pub NodeId);

fn flex(dir: FlexDirection, align: AlignItems, gap: f32) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: dir,
        align_items: align,
        gap: Size { width: length(gap), height: length(gap) },
        ..Default::default()
    }
}
fn kids(items: impl IntoIterator<Item = N>) -> Vec<NodeId> {
    items.into_iter().map(|n| n.0).collect()
}

pub fn col(items: impl IntoIterator<Item = N>) -> N {
    let k = kids(items);
    N(with_tree(|t| t.container(flex(FlexDirection::Column, AlignItems::FLEX_START, 8.0), &k)))
}
pub fn row(items: impl IntoIterator<Item = N>) -> N {
    let k = kids(items);
    N(with_tree(|t| t.container(flex(FlexDirection::Row, AlignItems::CENTER, 8.0), &k)))
}
/// A container around one child, which it stretches (deltaui's `container`).
pub fn boxed(child: N) -> N {
    N(with_tree(|t| t.container(flex(FlexDirection::Column, AlignItems::STRETCH, 0.0), &[child.0])))
}
pub fn label(s: impl Into<String>) -> N {
    N(with_tree(|t| t.text(s.into(), false)))
}
pub fn paragraph(s: impl Into<String>) -> N {
    N(with_tree(|t| t.text(s.into(), true)))
}
pub fn spacer(w: f32, h: f32) -> N {
    N(with_tree(|t| t.fixed(w, h)))
}
/// Children in one grid cell on top of each other, aligned by `(justify, align)` each.
pub fn zstack(items: impl IntoIterator<Item = (N, AlignItems, AlignItems)>) -> N {
    let items: Vec<_> = items.into_iter().collect();
    let k: Vec<_> = items.iter().map(|i| i.0.0).collect();
    with_tree(|t| {
        let style = Style {
            display: Display::Grid,
            grid_template_columns: vec![auto()],
            grid_template_rows: vec![auto()],
            flex_grow: 1.0,
            align_self: Some(AlignItems::STRETCH),
            ..Default::default()
        };
        let id = t.container(style, &k);
        for (n, j, a) in &items {
            t.style_mut(n.0, |s| {
                s.justify_self = Some(*j);
                s.align_self = Some(*a);
                s.grid_row = Line { start: line(1), end: taffy::style_helpers::span(1) };
                s.grid_column = Line { start: line(1), end: taffy::style_helpers::span(1) };
            });
        }
        N(id)
    })
}
/// A grid of `columns` equal columns; each item is `(column, row, column_span, row_span, node)`.
pub fn grid(columns: usize, items: impl IntoIterator<Item = (u16, u16, u16, u16, N)>) -> N {
    let items: Vec<_> = items.into_iter().collect();
    let k: Vec<_> = items.iter().map(|i| i.4.0).collect();
    with_tree(|t| {
        let style = Style {
            display: Display::Grid,
            grid_template_columns: (0..columns).map(|_| fr(1.0)).collect(),
            gap: Size { width: length(8.0), height: length(8.0) },
            align_self: Some(AlignItems::STRETCH),
            ..Default::default()
        };
        let id = t.container(style, &k);
        for (c, r, cs, rs, n) in &items {
            t.style_mut(n.0, |s| {
                s.grid_column = Line { start: line(*c as i16 + 1), end: taffy::style_helpers::span(*cs) };
                s.grid_row = Line { start: line(*r as i16 + 1), end: taffy::style_helpers::span(*rs) };
            });
        }
        N(id)
    })
}
/// A vertical scroll area around `child`, as large as it is offered.
pub fn scroll(child: N) -> N {
    let s = Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::STRETCH,
        flex_grow: 1.0,
        min_size: Size { width: auto(), height: length(0.0) },
        ..Default::default()
    };
    let id = with_tree(|t| {
        let id = t.container(s, &[child.0]);
        t.style_mut(child.0, |s| s.flex_shrink = 0.0);
        t.set_clip(id, true);
        id
    });
    N(id)
}

impl N {
    pub fn style(self, f: impl FnOnce(&mut Style)) -> Self {
        with_tree(|t| t.style_mut(self.0, f));
        self
    }
    pub fn pad(self, p: f32) -> Self {
        self.style(|s| s.padding = taffy::Rect { left: length(p), right: length(p), top: length(p), bottom: length(p) })
    }
    pub fn pad_xy(self, x: f32, y: f32) -> Self {
        self.style(|s| s.padding = taffy::Rect { left: length(x), right: length(x), top: length(y), bottom: length(y) })
    }
    pub fn gap(self, g: f32) -> Self {
        self.style(|s| s.gap = Size { width: length(g), height: length(g) })
    }
    pub fn grow(self, g: f32) -> Self {
        // `flex(1.0)` of deltaui: share the free space, start from the content size.
        self.style(|s| {
            s.flex_grow = g;
            s.min_size.width = length(0.0);
        })
    }
    pub fn size(self, w: f32, h: f32) -> Self {
        self.style(|s| s.size = Size { width: length(w), height: length(h) })
    }
    pub fn width(self, w: f32) -> Self {
        self.style(|s| s.size.width = length(w))
    }
    pub fn fill_width(self) -> Self {
        self.style(|s| s.size.width = percent(1.0))
    }
    pub fn align(self, a: AlignItems) -> Self {
        self.style(|s| s.align_items = a)
    }
    pub fn align_self(self, a: AlignItems) -> Self {
        self.style(|s| s.align_self = Some(a))
    }
    pub fn bg(self, c: Color) -> Self {
        with_tree(|t| t.visual_mut(self.0, |v| v.bg = Some(c)));
        self
    }
    pub fn hover_bg(self, c: Color) -> Self {
        with_tree(|t| t.visual_mut(self.0, |v| v.hover_bg = Some(c)));
        self
    }
    pub fn border(self, w: f64, c: Color) -> Self {
        with_tree(|t| t.visual_mut(self.0, |v| v.border = Some((w, c))));
        self
    }
    pub fn radius(self, r: f64) -> Self {
        with_tree(|t| t.visual_mut(self.0, |v| v.radius = r));
        self
    }
    pub fn color(self, c: Color) -> Self {
        with_tree(|t| t.set_text_color(self.0, c));
        self
    }
    pub fn on_click(self, f: impl Fn() + 'static) -> Self {
        with_tree(|t| t.set_on_click(self.0, Rc::new(f)));
        self
    }

    // ---- Signal bindings: each effect writes straight into this node.

    pub fn text_fn(self, f: impl Fn() -> String + 'static) -> Self {
        let id = self.0;
        effect(move || {
            let s = f();
            with_tree(|t| t.set_text(id, s));
        });
        self
    }
    pub fn show_if(self, f: impl Fn() -> bool + 'static) -> Self {
        let id = self.0;
        effect(move || {
            let on = f();
            with_tree(|t| t.set_displayed(id, on));
        });
        self
    }
    pub fn bg_fn(self, f: impl Fn() -> Color + 'static) -> Self {
        let id = self.0;
        effect(move || {
            let c = f();
            with_tree(|t| t.visual_mut(id, |v| v.bg = Some(c)));
        });
        self
    }
}

/// A button the way the theme draws one: padded, rounded, filled, with a hover color.
pub fn button(text: impl Into<String>, on_click: impl Fn() + 'static) -> N {
    let l = label(text);
    let b = boxed(l)
        .pad_xy(14.0, 8.0)
        .radius(6.0)
        .bg(Color::from_rgb8(52, 58, 72))
        .hover_bg(Color::from_rgb8(70, 78, 98))
        .on_click(on_click);
    b
}

/// A card: padded surface with border and rounded corners.
pub fn card(child: N) -> N {
    boxed(child).pad(14.0).radius(8.0).bg(Color::from_rgb8(33, 37, 46)).border(1.0, Color::from_rgb8(58, 64, 80))
}

// ---- More primitives (for the benchmark page)

/// A canvas: `draw` paints it, `track` reads the signals it depends on; whenever those change the
/// canvas is redrawn (paint only, no layout).
pub fn canvas(w: f32, h: f32, draw: impl Fn(&mut masonry::imaging::Painter<'_>, masonry::kurbo::Size) + 'static, track: impl Fn() + 'static) -> N {
    let id = with_tree(|t| t.canvas(w, h, Rc::new(draw)));
    effect(move || {
        track();
        with_tree(|t| t.invalidate(id));
    });
    N(id)
}

/// A progress bar: a track with a fill whose fraction follows `value` (paint only).
pub fn progress(w: f32, value: impl Fn() -> Option<f64> + 'static) -> N {
    let bar = spacer(w, 8.0).radius(4.0).bg(Color::from_rgb8(58, 64, 80));
    let id = bar.0;
    effect(move || {
        let v = value().unwrap_or(0.0) as f32;
        with_tree(|t| t.set_fill(id, v, Color::from_rgb8(59, 130, 246)));
    });
    bar
}

/// Children in a row that wraps onto the next line.
pub fn wrap(items: impl IntoIterator<Item = N>, gap: f32) -> N {
    let k = kids(items);
    let mut s = flex(FlexDirection::Row, AlignItems::CENTER, gap);
    s.flex_wrap = FlexWrap::Wrap;
    N(with_tree(|t| t.container(s, &k)))
}

/// A small pill with text (a tag).
pub fn chip(text: impl Into<String>) -> N {
    boxed(label(text).size_text(12.0)).pad_xy(6.0, 2.0).radius(8.0).bg(Color::from_rgb8(52, 58, 72))
}

pub fn circle(d: f32, c: Color) -> N {
    spacer(d, d).radius(d as f64 / 2.0).bg(c)
}

impl N {
    /// Clips what lies outside the box (a fixed-width label with a long text).
    pub fn clip(self) -> Self {
        with_tree(|t| t.set_clip(self.0, false));
        self
    }
    pub fn size_text(self, size: f32) -> Self {
        with_tree(|t| t.set_text_size(self.0, size));
        self
    }
    pub fn color_fn(self, f: impl Fn() -> Color + 'static) -> Self {
        let id = self.0;
        effect(move || {
            let c = f();
            with_tree(|t| t.set_text_color(id, c));
        });
        self
    }
    pub fn position_abs(self, top: f32, height: f32) -> Self {
        self.style(|s| {
            s.position = Position::Absolute;
            s.inset = taffy::Rect { left: length(0.0), right: length(0.0), top: length(top), bottom: auto() };
            s.size.height = length(height);
        })
    }
}
