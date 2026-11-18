//! Every page of the gallery, at a phone's and a desktop's width:
//! - nothing shows outside the box of a parent it lies in (unless the parent cuts it off),
//! - every picture and canvas has a size,
//! - every scroll area with more content than room scrolls under the wheel,
//! - moving the mouse over the page (no button held) changes no value.

use deltaui::kurbo::{Point, Rect};
use deltaui::persist::persisted;
use deltaui::testing::{Harness, WidgetInfo};

const PAGES: &[&str] = &[
    "counter",
    "inputs",
    "forms",
    "layout",
    "todos",
    "lists",
    "async",
    "reactivity",
    "overlays",
    "menus",
    "table",
    "more",
    "visuals",
    "icons",
    "canvas",
    "charts",
    "nodes",
    "gestures",
    "motion",
    "accessibility",
    "windows",
    "theme",
    "languages",
    #[cfg(feature = "bench")]
    "bench",
];

const WIDTHS: [u32; 2] = [360, 1100];
const HEIGHT: u32 = 900;

fn open(page: &str, width: u32) -> Harness {
    persisted("page", String::new()).set(page.to_string());
    let mut h = Harness::with_size(width, HEIGHT, gallery::app);
    h.animate(200);
    h.render();
    h
}

fn rect(w: &WidgetInfo) -> Rect {
    w.window_transform().transform_rect_bbox(w.border_box())
}

/// The shown nodes with the parent each lies in.
fn shown(h: &Harness) -> Vec<(WidgetInfo, Option<WidgetInfo>)> {
    fn walk(
        w: &WidgetInfo,
        parent: Option<&WidgetInfo>,
        out: &mut Vec<(WidgetInfo, Option<WidgetInfo>)>,
    ) {
        if w.is_stashed() {
            return;
        }
        out.push((w.clone(), parent.cloned()));
        for c in w.children() {
            walk(&c, Some(w), out);
        }
    }
    let mut out = Vec::new();
    walk(&h.widget(h.layer_roots()[0]), None, &mut out);
    out
}

fn label(h: &Harness, w: &WidgetInfo) -> String {
    h.texts(w.id()).join(" | ").chars().take(40).collect()
}

#[test]
fn nothing_sticks_out_of_its_parent() {
    let mut problems = Vec::new();
    for width in WIDTHS {
        for page in PAGES {
            let h = open(page, width);
            for (w, parent) in shown(&h) {
                let Some(p) = parent else { continue };
                if p.clips() {
                    continue;
                }
                let (c, pr) = (rect(&w), rect(&p));
                if c.width() < 1.0 || c.height() < 1.0 || pr.width() < 1.0 {
                    continue;
                }
                let out = (pr.x0 - c.x0)
                    .max(c.x1 - pr.x1)
                    .max(pr.y0 - c.y0)
                    .max(c.y1 - pr.y1);
                if out > 2.0 {
                    problems.push(format!(
                        "{page} at {width}px: {:?} {:?} is {out:.0}px outside its parent {pr:?}",
                        label(&h, &w),
                        c
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
fn every_picture_has_a_size() {
    let mut problems = Vec::new();
    for width in WIDTHS {
        for page in PAGES {
            let h = open(page, width);
            let shown: Vec<_> = shown(&h).into_iter().map(|(w, _)| w.id()).collect();
            let pictures = h
                .find_role(deltaui::accesskit::Role::Image)
                .into_iter()
                .chain(h.canvases());
            for id in pictures.filter(|id| shown.contains(id)) {
                let r = h.rect_of(id);
                if r.width() < 1.0 || r.height() < 1.0 {
                    problems.push(format!("{page} at {width}px: {id:?} is {r:?}"));
                }
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
fn every_scroll_area_scrolls() {
    let mut problems = Vec::new();
    for width in WIDTHS {
        for page in PAGES {
            let mut h = open(page, width);
            let window = Rect::new(0.0, 0.0, f64::from(width), f64::from(HEIGHT));
            for id in h.scrollers() {
                if h.scroll_max(id).1 < 1.0 {
                    continue;
                }
                let r = h.rect_of(id).intersect(window);
                if r.width() < 8.0 || r.height() < 8.0 {
                    continue;
                }
                // The wheel over it scrolls it or a scroll area inside it.
                let at = r.center();
                let inside: Vec<_> = h
                    .scrollers()
                    .into_iter()
                    .filter(|s| h.rect_of(*s).contains(at))
                    .collect();
                let before: Vec<_> = inside.iter().map(|s| h.scroll_offset(*s)).collect();
                h.mouse_move(at);
                h.scroll_wheel(0.0, 120.0);
                h.animate(400);
                let after: Vec<_> = inside.iter().map(|s| h.scroll_offset(*s)).collect();
                if before == after {
                    problems.push(format!(
                        "{page} at {width}px: the wheel at {at:?} doesn't scroll {id:?} {:?} (max {:?})",
                        h.rect_of(id),
                        h.scroll_max(id)
                    ));
                }
                h.scroll_wheel(0.0, -120.0);
                h.animate(400);
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// What a screen reader would read as the state of each control: its value, number, check
/// state and selection.
fn values(h: &Harness) -> Vec<(u64, String)> {
    h.accessibility_tree()
        .nodes
        .iter()
        .filter_map(|(id, n)| {
            let state = format!(
                "{:?} {:?} {:?} {:?}",
                n.value(),
                n.numeric_value(),
                n.toggled(),
                n.is_selected()
            );
            (state != "None None None None").then_some((id.0, state))
        })
        .collect()
}

#[test]
fn moving_the_mouse_changes_no_value() {
    let mut problems = Vec::new();
    for width in WIDTHS {
        for page in PAGES {
            let mut h = open(page, width);
            let window = Rect::new(0.0, 0.0, f64::from(width), f64::from(HEIGHT));
            // Two points in every node in view: where the mouse passes on its way.
            let points: Vec<Point> = h
                .all_nodes()
                .into_iter()
                .map(|id| h.rect_of(id).intersect(window))
                .filter(|r| r.width() >= 1.0 && r.height() >= 1.0)
                .flat_map(|r| [r.center(), Point::new(r.x0 + r.width() * 0.2, r.center().y)])
                .collect();
            // What changes by itself (a timer, an animation) in as many frames doesn't count.
            let start = values(&h);
            for _ in &points {
                h.pump();
            }
            let still = values(&h);
            let live: Vec<_> = start
                .iter()
                .filter(|v| !still.contains(v))
                .map(|(id, _)| *id)
                .collect();
            for &at in &points {
                h.mouse_move(at);
            }
            h.mouse_move(Point::new(1.0, f64::from(HEIGHT) - 1.0));
            h.pump();
            let moved = values(&h);
            for (id, was) in &still {
                if live.contains(id) {
                    continue;
                }
                if let Some((_, now)) = moved.iter().find(|(i, _)| i == id)
                    && now != was
                {
                    problems.push(format!(
                        "{page} at {width}px: node {id} went from {was} to {now}"
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
