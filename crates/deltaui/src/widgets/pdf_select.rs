//! Selecting and searching the text of a [`pdf_view`](super::pdf_view).
//!
//! The pages of the view come and go while it scrolls, so the selection and the matches are
//! kept here as places in the text of a page, and input goes to the list around the pages.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

use deltaui_reactive::{Effect, Instant, Signal, untrack};
use kurbo::{Point, Rect};
use taffy::NodeId;

use super::pdf::PdfDocument;
use crate::theme::{theme, theme_peek};
use crate::tree::*;
use crate::widgets::touch_selection::{End, Geo, Ops, TouchUi, attach};
use crate::widgets::virtual_scroll::VirtualCtl;

/// How long the search reads pages before it lets the app draw again.
const SEARCH_SLICE: std::time::Duration = std::time::Duration::from_millis(12);
const LONG_PRESS: std::time::Duration = std::time::Duration::from_millis(500);
const MULTI_CLICK: std::time::Duration = std::time::Duration::from_millis(500);

/// A place in the text of a document: page and byte.
type Pos = (usize, usize);

/// A search in the text of a [`pdf_view`](super::pdf_view), for the app's own search field.
/// The view highlights the matches and scrolls to the current one. Case does not matter.
///
/// ```no_run
/// # use deltaui::prelude::*;
/// # fn main() { let _ = {
/// # let bytes: Vec<u8> = Vec::new();
/// let pdf = PdfDocument::open(bytes).unwrap();
/// let search = PdfSearch::new();
/// column((
///     text_input(search.query()).on_submit(move |_| search.next()),
///     text(move || format!("{:?} of {}", search.current(), search.count())),
///     pdf_view(&pdf).search(search).flex(1.0),
/// ))
/// # }; }
/// ```
#[derive(Clone, Copy)]
pub struct PdfSearch {
    query: Signal<String>,
    found: Signal<Rc<Vec<(usize, Range<usize>)>>>,
    current: Signal<usize>,
    searching: Signal<bool>,
    /// Counts the calls that ask to show the current match.
    moved: Signal<u32>,
}

impl Default for PdfSearch {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfSearch {
    pub fn new() -> Self {
        Self {
            query: Signal::new(String::new()),
            found: Signal::new(Rc::new(Vec::new())),
            current: Signal::new(0),
            searching: Signal::new(false),
            moved: Signal::new(0),
        }
    }

    /// What is searched for; empty for no search.
    pub fn query(&self) -> Signal<String> {
        self.query
    }

    /// The number of matches found so far.
    pub fn count(&self) -> usize {
        self.found.with(|f| f.len())
    }

    /// The number of the current match, from 1.
    pub fn current(&self) -> Option<usize> {
        let current = self.current.get();
        self.found.with(|f| (!f.is_empty()).then_some(current + 1))
    }

    /// Whether pages are still to be read.
    pub fn searching(&self) -> bool {
        self.searching.get()
    }

    /// Shows the next match, the first one after the last.
    pub fn next(&self) {
        self.step(1);
    }

    /// Shows the match before.
    pub fn previous(&self) {
        self.step(-1);
    }

    fn step(&self, by: isize) {
        let len = self.found.with_untracked(|f| f.len());
        if len == 0 {
            return;
        }
        let next = (self.current.get_untracked() as isize + by).rem_euclid(len as isize);
        self.current.set(next as usize);
        self.moved.set(self.moved.get_untracked().wrapping_add(1));
    }
}

/// The selection and search of one view.
struct Shared {
    document: PdfDocument,
    /// The list around the pages.
    list: Cell<Option<NodeId>>,
    /// The pages that are built.
    pages: RefCell<BTreeMap<usize, NodeId>>,
    /// Where the selection began and where it ends.
    sel: Cell<Option<(Pos, Pos)>>,
    /// The end that stays while a handle is dragged.
    fixed: Cell<Option<Pos>>,
    dragging: Cell<bool>,
    clicks: Cell<Option<(Instant, Point, u8)>>,
    press_seq: Cell<u64>,
    press_at: Cell<Option<Point>>,
    touch_mode: Cell<bool>,
    touch: Cell<Option<TouchUi>>,
    search: Option<PdfSearch>,
    /// Raised for a new query, which ends the reading for the one before.
    generation: Cell<u64>,
    /// The match to scroll to, until its page is built.
    reveal: RefCell<Option<(usize, Range<usize>)>>,
}

/// What the pages of a view call to take part.
#[derive(Clone)]
pub(super) struct PdfTexts(Rc<Shared>);

impl PdfTexts {
    pub(super) fn new(document: &PdfDocument, search: Option<PdfSearch>) -> Self {
        Self(Rc::new(Shared {
            document: document.clone(),
            list: Cell::new(None),
            pages: RefCell::default(),
            sel: Cell::new(None),
            fixed: Cell::new(None),
            dragging: Cell::new(false),
            clicks: Cell::new(None),
            press_seq: Cell::new(0),
            press_at: Cell::new(None),
            touch_mode: Cell::new(false),
            touch: Cell::new(None),
            search,
            generation: Cell::new(0),
            reveal: RefCell::new(None),
        }))
    }

    /// A page was built; it is forgotten when its view goes.
    pub(super) fn mount(&self, page: usize, node: NodeId) {
        self.0.pages.borrow_mut().insert(page, node);
        let shared = self.0.clone();
        deltaui_reactive::on_cleanup(move || {
            let mut pages = shared.pages.borrow_mut();
            if pages.get(&page) == Some(&node) {
                pages.remove(&page);
            }
        });
    }

    /// The boxes to mark on a page, in points, with their colors.
    pub(super) fn marks(&self, page: usize) -> Vec<(Rect, peniko::Color)> {
        let mut out = Vec::new();
        if let Some(search) = self.0.search {
            let current = search.current.get_untracked();
            let found = search.found.get_untracked();
            let from = found.partition_point(|(p, _)| *p < page);
            for (i, (p, range)) in found.iter().enumerate().skip(from) {
                if *p != page {
                    break;
                }
                let color = if i == current {
                    peniko::Color::from_rgba8(255, 120, 0, 120)
                } else {
                    peniko::Color::from_rgba8(255, 210, 0, 90)
                };
                let text = self.0.document.text_of(page);
                out.extend(text.rects(range).into_iter().map(|r| (r, color)));
            }
        }
        if let Some(range) = self.selected_on(page) {
            let color = theme_peek(|t| t.accent).with_alpha(0.3);
            let text = self.0.document.text_of(page);
            out.extend(text.rects(&range).into_iter().map(|r| (r, color)));
        }
        out
    }

    /// The selection with the earlier end first, `None` when nothing is selected.
    fn bounds(&self) -> Option<(Pos, Pos)> {
        let (a, b) = self.0.sel.get()?;
        (a != b).then(|| (a.min(b), a.max(b)))
    }

    fn selected_on(&self, page: usize) -> Option<Range<usize>> {
        let (a, b) = self.bounds()?;
        if page < a.0 || page > b.0 {
            return None;
        }
        let start = if page == a.0 { a.1 } else { 0 };
        let end = if page == b.0 {
            b.1
        } else {
            self.0.document.text_of(page).text.len()
        };
        (start < end).then_some(start..end)
    }

    fn selected_text(&self) -> Option<String> {
        let (a, b) = self.bounds()?;
        let parts: Vec<String> = (a.0..=b.0)
            .filter_map(|page| {
                let range = self.selected_on(page)?;
                let text = self.0.document.text_of(page);
                text.text.get(range).map(str::to_owned)
            })
            .collect();
        (!parts.is_empty()).then(|| parts.join("\n"))
    }

    fn copy(&self) {
        if let Some(text) = self.selected_text() {
            crate::clipboard::write_text(text);
        }
    }

    fn select_all(&self) {
        let last = self.0.document.page_count() - 1;
        let end = self.0.document.text_of(last).text.len();
        self.set(Some(((0, 0), (last, end))));
    }

    fn redraw(&self) {
        let pages = self.0.pages.borrow();
        with_tree(|t| {
            for node in pages.values() {
                if t.exists(*node) {
                    t.invalidate(*node);
                }
            }
        });
    }

    fn set(&self, sel: Option<(Pos, Pos)>) {
        self.0.sel.set(sel);
        self.redraw();
        self.refresh_touch();
    }

    fn clear(&self) {
        self.0.dragging.set(false);
        self.0.touch_mode.set(false);
        if self.0.sel.take().is_some() {
            self.redraw();
        }
        self.refresh_touch();
    }

    /// The page at a window position (or the nearest one), and the position in its points.
    fn locate(&self, at: Point) -> Option<(usize, Point)> {
        let pages = self.0.pages.borrow();
        let (page, rect) = with_tree(|t| {
            pages
                .iter()
                .filter(|(_, node)| t.exists(**node))
                .map(|(page, node)| (*page, t.rect_of(*node)))
                .filter(|(_, r)| r.width() > 0.0)
                .min_by(|a, b| {
                    let away = |r: Rect| (r.y0 - at.y).max(at.y - r.y1).max(0.0);
                    away(a.1).total_cmp(&away(b.1))
                })
        })?;
        let width = f64::from(self.0.document.page_size(page)?.0);
        let scale = width / rect.width();
        Some((
            page,
            Point::new((at.x - rect.x0) * scale, (at.y - rect.y0) * scale),
        ))
    }

    fn position(&self, at: Point) -> Option<Pos> {
        let (page, p) = self.locate(at)?;
        Some((page, self.0.document.text_of(page).position(p.x, p.y)))
    }

    fn word(&self, at: Point) -> Option<(Pos, Pos)> {
        let (page, p) = self.locate(at)?;
        let range = self.0.document.text_of(page).word(p.x, p.y);
        (!range.is_empty()).then_some(((page, range.start), (page, range.end)))
    }

    fn line(&self, at: Point) -> Option<(Pos, Pos)> {
        let (page, byte) = self.position(at)?;
        let range = self.0.document.text_of(page).line(byte);
        Some(((page, range.start), (page, range.end)))
    }

    /// Where a box of a page is in the window, if the page is built.
    fn window_rect(&self, page: usize, rect: Rect) -> Option<Rect> {
        let node = *self.0.pages.borrow().get(&page)?;
        let on = with_tree(|t| t.exists(node).then(|| t.rect_of(node)))?;
        if on.width() <= 0.0 {
            return None;
        }
        let scale = on.width() / f64::from(self.0.document.page_size(page)?.0);
        Some(rect.scale_from_origin(scale) + on.origin().to_vec2())
    }

    /// Where the ends of the selection are on screen, for the touch handles.
    fn geo(&self) -> Option<Geo> {
        if !self.0.touch_mode.get() {
            return None;
        }
        let (a, b) = self.bounds()?;
        let end_point = |page: usize, last: bool| -> Option<(Point, f64)> {
            let range = self.selected_on(page)?;
            let rects = self.0.document.text_of(page).rects(&range);
            let rect = if last { rects.last() } else { rects.first() };
            let r = self.window_rect(page, *rect?)?;
            let x = if last { r.x1 } else { r.x0 };
            Some((Point::new(x, r.y1), r.height()))
        };
        let (start, line_height) = end_point(a.0, false)?;
        let (end, _) = end_point(b.0, true)?;
        // Not over what is around the view.
        let view = with_tree(|t| self.0.list.get().map(|l| t.rect_of(l)))?;
        let visible = |p: Point| p.y >= view.y0 && p.y <= view.y1 + 1.0;
        (visible(start) || visible(end)).then_some(Geo {
            start,
            end,
            line_height,
            collapsed: false,
        })
    }

    fn refresh_touch(&self) {
        if let Some(ui) = self.0.touch.get() {
            ui.set(self.geo());
        }
    }

    fn drag_to(&self, anchor: Pos, at: Point) {
        if let Some(to) = self.position(at) {
            self.set(Some((anchor, to)));
        }
    }

    /// Makes `list` take the input for the text and follow the search. Called while the
    /// view is built, so what it creates goes away with the view.
    pub(super) fn attach(&self, list: NodeId, ctl: VirtualCtl) {
        self.0.list.set(Some(list));
        self.input(list);
        self.touch_ui(list);
        if let Some(search) = self.0.search {
            self.follow(search, ctl);
        }
        // The handles stay at the selection while it scrolls, and a match is scrolled to
        // once its page is there.
        let shared = self.clone();
        let hook = add_layout_hook(Rc::new(move || {
            if shared.0.touch_mode.get() {
                shared.refresh_touch();
            }
            shared.reveal_now()
        }));
        deltaui_reactive::on_cleanup(move || remove_layout_hook(hook));
    }

    fn touch_ui(&self, list: NodeId) {
        let (begin, drag, all, copy) = (self.clone(), self.clone(), self.clone(), self.clone());
        let ui = attach(Ops {
            begin_drag: Rc::new(move |end| {
                begin.0.fixed.set(
                    begin
                        .bounds()
                        .map(|(a, b)| if end == End::Start { b } else { a }),
                );
            }),
            drag: Rc::new(move |p| {
                if let Some(fixed) = drag.0.fixed.get() {
                    drag.drag_to(fixed, p);
                }
            }),
            select_all: Rc::new(move || {
                with_tree(|t| t.exists(list)).then(|| all.select_all());
            }),
            copy: Some(Rc::new(move || {
                copy.copy();
                copy.0.touch_mode.set(false);
                copy.refresh_touch();
            })),
            cut: None,
            paste: None,
        });
        self.0.touch.set(Some(ui));
    }

    fn input(&self, list: NodeId) {
        let texts = self.clone();
        let pointer: PointerFn = Rc::new(move |e: &Ptr| texts.pointer(list, e));
        let texts = self.clone();
        let key: KeyFn = Rc::new(move |ev| {
            use ui_events::keyboard::{Key, KeyState};
            let action = if cfg!(target_os = "macos") {
                ev.modifiers.meta()
            } else {
                ev.modifiers.ctrl()
            };
            if ev.state != KeyState::Down || !action {
                return false;
            }
            match &ev.key {
                Key::Character(c) if c.eq_ignore_ascii_case("c") => texts.copy(),
                Key::Character(c) if c.eq_ignore_ascii_case("a") => texts.select_all(),
                _ => return false,
            }
            true
        });
        let texts = self.clone();
        let focus: Rc<dyn Fn(bool)> = Rc::new(move |on: bool| {
            if !on && !texts.0.dragging.get() {
                texts.clear();
            }
        });
        with_tree(|t| {
            t.set_focusable(list, true);
            t.set_touch_scroll_through(list, true);
            t.set_cursor(list, Cursor::Text);
            let mut h = t.handlers_mut(list);
            h.pointer = Some(pointer);
            h.key = Some(key);
            h.focus = Some(focus);
        });
    }

    fn pointer(&self, list: NodeId, e: &Ptr) -> bool {
        let s = &self.0;
        let at = Point::new(e.wx, e.wy);
        match e.phase {
            Phase::Down if e.button == 0 => {
                let now = Instant::now();
                let count = match s.clicks.get() {
                    Some((t, p, n))
                        if now.duration_since(t) < MULTI_CLICK && (at - p).hypot() < 6.0 =>
                    {
                        n % 3 + 1
                    }
                    _ => 1,
                };
                s.clicks.set(Some((now, at, count)));
                s.press_seq.set(s.press_seq.get() + 1);
                s.press_at.set(e.touch.then_some(at));
                s.dragging.set(!e.touch);
                if e.touch {
                    // A finger selects after a long press or a double tap.
                    s.touch_mode.set(false);
                    if count == 2 {
                        self.touch_word(at);
                    } else {
                        self.clear();
                        let (texts, seq) = (self.clone(), s.press_seq.get());
                        deltaui_reactive::timeout(LONG_PRESS, move || {
                            if texts.0.press_seq.get() == seq && texts.0.press_at.get().is_some() {
                                texts.touch_word(at);
                            }
                        });
                    }
                } else {
                    let selected = match count {
                        2 => self.word(at),
                        3 => self.line(at),
                        _ => self.position(at).map(|to| match s.sel.get() {
                            Some((anchor, _)) if e.shift => (anchor, to),
                            _ => (to, to),
                        }),
                    };
                    self.set(selected);
                }
                true
            }
            Phase::Move => {
                if s.press_at.get().is_some_and(|p| (p - at).hypot() > 8.0) {
                    // A finger that moves scrolls: it is not pressing and holding.
                    s.press_at.set(None);
                }
                if !s.dragging.get() {
                    return false;
                }
                // Past the upper or lower edge the view moves along.
                with_tree(|t| {
                    let view = t.rect_of(list);
                    let past =
                        (at.y - (view.y1 - 24.0)).max(0.0) + (at.y - (view.y0 + 24.0)).min(0.0);
                    if past != 0.0 {
                        t.scroll_by(list, 0.0, past);
                    }
                });
                if let Some((anchor, _)) = s.sel.get() {
                    self.drag_to(anchor, at);
                }
                true
            }
            Phase::Up | Phase::Cancel => {
                s.dragging.set(false);
                s.press_at.set(None);
                true
            }
            _ => false,
        }
    }

    fn touch_word(&self, at: Point) {
        if let Some(range) = self.word(at) {
            self.0.touch_mode.set(true);
            self.set(Some(range));
            if let Some(ui) = self.0.touch.get() {
                ui.show_menu(true);
            }
        }
    }

    /// Reads the pages for each new query and scrolls to the current match.
    fn follow(&self, search: PdfSearch, ctl: VirtualCtl) {
        let (texts, read) = (self.clone(), ctl.clone());
        Effect::new(move || {
            let query = search.query.get();
            untrack(|| {
                let generation = texts.0.generation.get() + 1;
                texts.0.generation.set(generation);
                texts.0.reveal.replace(None);
                search.found.set(Rc::new(Vec::new()));
                search.current.set(0);
                search.searching.set(!query.is_empty());
                if !query.is_empty() {
                    texts.read(search, read.clone(), query, generation, 0);
                }
                texts.redraw();
            });
        });
        let (texts, moved) = (self.clone(), ctl);
        Effect::new(move || {
            search.moved.get();
            untrack(|| {
                texts.show_current(search, &moved);
                texts.redraw();
            });
        });
    }

    fn read(
        &self,
        search: PdfSearch,
        ctl: VirtualCtl,
        query: String,
        generation: u64,
        from: usize,
    ) {
        let (pages, start) = (self.0.document.page_count(), Instant::now());
        let mut new = Vec::new();
        let mut page = from;
        while page < pages && (page == from || start.elapsed() < SEARCH_SLICE) {
            let text = self.0.document.text_of(page);
            new.extend(text.find(&query).into_iter().map(|r| (page, r)));
            page += 1;
        }
        if !new.is_empty() {
            let mut found = search.found.get_untracked();
            let first = found.is_empty();
            Rc::make_mut(&mut found).extend(new);
            search.found.set(found);
            if first {
                self.show_current(search, &ctl);
            }
            self.redraw();
        }
        if page >= pages {
            search.searching.set(false);
            return;
        }
        let texts = self.clone();
        let list = self.0.list.get();
        deltaui_reactive::timeout(std::time::Duration::from_millis(1), move || {
            // Unless the query changed or the view is gone.
            let here = list.is_some_and(|l| with_tree(|t| t.exists(l)));
            if here && texts.0.generation.get() == generation {
                texts.read(search, ctl, query, generation, page);
            }
        });
    }

    fn show_current(&self, search: PdfSearch, ctl: &VirtualCtl) {
        let found = search.found.get_untracked();
        let Some((page, range)) = found.get(search.current.get_untracked()).cloned() else {
            return;
        };
        self.0.reveal.replace(Some((page, range)));
        if !self.0.pages.borrow().contains_key(&page) {
            ctl.scroll_to(page);
        } else if let Some(list) = self.0.list.get() {
            with_tree(|t| t.invalidate_layout(list));
        }
    }

    /// Scrolls to the match that waits to be shown, if its page is there. Returns whether
    /// something moved.
    fn reveal_now(&self) -> bool {
        let Some((page, range)) = self.0.reveal.borrow().clone() else {
            return false;
        };
        let Some(list) = self.0.list.get() else {
            return false;
        };
        let text = self.0.document.text_of(page);
        let Some(rect) = text.rects(&range).first().copied() else {
            return false;
        };
        let Some(at) = self.window_rect(page, rect) else {
            return false;
        };
        self.0.reveal.replace(None);
        with_tree(|t| {
            let view = t.rect_of(list);
            let mut moved = false;
            if at.y0 < view.y0 || at.y1 > view.y1 {
                // A third down the view, with what comes before in sight.
                moved |= t.scroll_by(list, 0.0, at.y0 - (view.y0 + view.height() / 3.0));
            }
            // A zoomed page also scrolls sideways, in the area around the list.
            if let Some(around) = t.parent(list) {
                let view = t.rect_of(around);
                if at.x0 < view.x0 || at.x1 > view.x1 {
                    moved |= t.scroll_by(around, at.x0 - (view.x0 + view.width() / 4.0), 0.0);
                }
            }
            moved
        })
    }
}

/// Redraws the pages in the color of a theme that changed.
pub(super) fn follow_theme(node: NodeId) {
    Effect::new(move || {
        let _ = theme();
        with_tree(|t| {
            if t.exists(node) {
                t.invalidate(node);
            }
        });
    });
}
