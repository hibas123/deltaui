//! Every page of the gallery, at a phone's and a desktop's width:
//! - nothing shows outside the box of a parent it lies in (unless the parent cuts it off),
//! - every picture and canvas has a size,
//! - every scroll area with more content than room scrolls under the wheel,
//! - clicking any control of a page (on a fresh page each) leaves all of that in shape, in
//!   the menus, dialogs and popovers it opens too,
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
    "inventory",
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

/// The shown nodes of the window and of its layers (menus, dialogs, popovers), each with the
/// parent it lies in.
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
    for root in h.layer_roots() {
        walk(&h.widget(root), None, &mut out);
    }
    out
}

fn label(h: &Harness, w: &WidgetInfo) -> String {
    h.texts(w.id()).join(" | ").chars().take(40).collect()
}

/// What is wrong with the layout as it is: nodes outside a parent that doesn't clip them, and
/// pictures without a size.
fn layout_problems(h: &Harness) -> Vec<String> {
    let mut problems = Vec::new();
    let shown = shown(h);
    for (w, parent) in &shown {
        let Some(p) = parent else { continue };
        if p.clips() {
            continue;
        }
        let (c, pr) = (rect(w), rect(p));
        if c.width() < 1.0 || c.height() < 1.0 || pr.width() < 1.0 {
            continue;
        }
        let out = (pr.x0 - c.x0)
            .max(c.x1 - pr.x1)
            .max(pr.y0 - c.y0)
            .max(c.y1 - pr.y1);
        if out > 2.0 {
            problems.push(format!(
                "{:?} {c:?} is {out:.0}px outside its parent {pr:?}",
                label(h, w)
            ));
        }
    }
    let ids: Vec<_> = shown.iter().map(|(w, _)| w.id()).collect();
    let pictures = h
        .find_role(deltaui::accesskit::Role::Image)
        .into_iter()
        .chain(h.canvases());
    for id in pictures.filter(|id| ids.contains(id)) {
        let r = h.rect_of(id);
        if r.width() < 1.0 || r.height() < 1.0 {
            problems.push(format!("picture {id:?} has no size: {r:?}"));
        }
    }
    problems
}

#[test]
fn every_page_is_in_shape() {
    let mut problems = Vec::new();
    for width in WIDTHS {
        for page in PAGES {
            let h = open(page, width);
            for p in layout_problems(&h) {
                problems.push(format!("{page} at {width}px: {p}"));
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// The controls of the page itself (not the navigation around it), in tree order.
fn page_controls(h: &Harness) -> Vec<deltaui::NodeId> {
    fn ids(w: &WidgetInfo, out: &mut Vec<deltaui::NodeId>) {
        out.push(w.id());
        for c in w.children() {
            ids(&c, out);
        }
    }
    // The page is the largest scroll area.
    let Some(page) = h.scrollers().into_iter().max_by(|a, b| {
        let (a, b) = (h.rect_of(*a), h.rect_of(*b));
        a.area().total_cmp(&b.area())
    }) else {
        return Vec::new();
    };
    let mut inside = Vec::new();
    ids(&h.widget(page), &mut inside);
    h.controls()
        .into_iter()
        .filter(|id| inside.contains(id))
        .collect()
}

/// Every control of `pages`, clicked on a fresh page: what it opens or changes is in shape.
fn click_through(pages: &[&str]) {
    let mut problems = Vec::new();
    for width in WIDTHS {
        for page in pages {
            let count = page_controls(&open(page, width)).len();
            for i in 0..count {
                let mut h = open(page, width);
                let Some(&id) = page_controls(&h).get(i) else {
                    continue;
                };
                let what = format!("{:?} at {:?}", label(&h, &h.widget(id)), h.rect_of(id));
                h.click(id);
                h.animate(400);
                h.render();
                for p in layout_problems(&h) {
                    problems.push(format!("{page} at {width}px, after {what}: {p}"));
                }
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

// In four parts, which run side by side.
fn quarter(n: usize) -> &'static [&'static str] {
    let size = PAGES.len().div_ceil(4);
    let start = (n * size).min(PAGES.len());
    &PAGES[start..((n + 1) * size).min(PAGES.len())]
}

#[test]
fn every_control_leaves_the_page_in_shape_1() {
    click_through(quarter(0));
}

#[test]
fn every_control_leaves_the_page_in_shape_2() {
    click_through(quarter(1));
}

#[test]
fn every_control_leaves_the_page_in_shape_3() {
    click_through(quarter(2));
}

#[test]
fn every_control_leaves_the_page_in_shape_4() {
    click_through(quarter(3));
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
            // What changes by itself (a timer, an animation) doesn't count. Seen by letting time
            // pass on the app's clock, longer than the slowest of them (a carousel's 5 s):
            // how long the moves below take in real time varies.
            let start = values(&h);
            h.animate(6000);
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
