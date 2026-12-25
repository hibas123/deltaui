//! The text editor: a paragraph document (`text_doc`) inside a node. Text fields, text areas and password
//! fields are built on it.

use deltaui_reactive::Instant;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crate::paint_util::{BrushIndex, render_text, render_text_lines};
use accesskit::Role;
use deltaui_reactive::{Effect, Signal, untrack};
use kurbo::{Affine, Point, Rect};
use parley::style::StyleProperty;
use peniko::Brush;
use taffy::Style as TStyle;
use taffy::prelude::*;
use ui_events::keyboard::KeyboardEvent;
use ui_events::keyboard::{Key, KeyState, NamedKey};

use crate::text::{TextStyle, shape, with_fonts};
use crate::theme::theme_peek;
use crate::tree::*;
use crate::view::{Element, TextSource};
#[cfg(feature = "markdown-editor")]
use crate::widgets::markdown_editor;
use crate::widgets::text_doc::{Doc, DocDriver};
use crate::widgets::touch_selection::{self, End, Geo, Ops};

const BULLET: &str = "•";
const BULLET_LEN: usize = 3;
const NATURAL_WIDTH: f32 = 200.0;
const AREA_WIDTH: f32 = 260.0;
const AREA_LINES: f32 = 3.0;
const MULTI_CLICK: Duration = Duration::from_millis(450);
const LONG_PRESS: Duration = Duration::from_millis(500);

/// What a field is configured with.
pub(crate) struct EditorConfig {
    pub value: deltaui_reactive::Binding<String>,
    pub multiline: bool,
    pub password: bool,
    pub placeholder: Option<TextSource>,
    pub on_submit: Option<Rc<dyn Fn(String)>>,
    /// Shift+Enter in a single-line field, where it differs from Enter.
    pub on_shift_enter: Option<Rc<dyn Fn()>>,
    /// In a text area: Enter submits, Shift+Enter starts a new line.
    pub submit_on_enter: bool,
    pub on_cancel: Option<Rc<dyn Fn()>>,
    pub on_change: Option<Rc<dyn Fn(String)>>,
    pub font_size: Option<f32>,
    pub mono: bool,
    pub family: Option<&'static str>,
    pub read_only: bool,
    /// Takes the focus once it is mounted.
    pub autofocus: bool,
    /// The keyboard: what the field takes, capitalization and corrections (`None`: the field's
    /// default), and what it holds for autofill.
    pub kind: crate::ime::InputKind,
    pub capitalize: Option<crate::ime::Capitalize>,
    pub autocorrect: Option<bool>,
    pub learning: Option<bool>,
    pub autofill: Option<crate::ime::Autofill>,
    /// Shows the text as Markdown.
    #[cfg(feature = "markdown-editor")]
    pub markdown: Option<markdown_editor::EditorExt>,
}

impl EditorConfig {
    pub(crate) fn new(value: deltaui_reactive::Binding<String>) -> Self {
        Self {
            value,
            multiline: false,
            password: false,
            placeholder: None,
            on_submit: None,
            on_shift_enter: None,
            submit_on_enter: false,
            on_cancel: None,
            on_change: None,
            font_size: None,
            mono: false,
            family: None,
            read_only: false,
            autofocus: false,
            kind: crate::ime::InputKind::Text,
            capitalize: None,
            autocorrect: None,
            learning: None,
            autofill: None,
            #[cfg(feature = "markdown-editor")]
            markdown: None,
        }
    }

    /// The keyboard the field asks for: text areas capitalize sentences, e-mail addresses, links
    /// and passwords get no corrections.
    pub(crate) fn keyboard(&self) -> crate::ime::Keyboard {
        use crate::ime::{Capitalize, InputKind, Keyboard};
        let plain = matches!(self.kind, InputKind::Text | InputKind::Search);
        Keyboard {
            kind: self.kind,
            multiline: self.multiline,
            password: self.password,
            capitalize: self.capitalize.unwrap_or(if self.multiline {
                Capitalize::Sentences
            } else {
                Capitalize::None
            }),
            autocorrect: !self.password && self.autocorrect.unwrap_or(plain),
            learning: !self.password && self.learning.unwrap_or(true),
            code: false,
            custom: false,
        }
    }

    /// With the font and editing options of another configuration.
    pub(crate) fn with_font(
        mut self,
        font_size: Option<f32>,
        mono: bool,
        family: Option<&'static str>,
        read_only: bool,
    ) -> Self {
        self.font_size = font_size;
        self.mono = mono;
        self.family = family;
        self.read_only = read_only;
        self
    }
}

struct Ed {
    editor: Doc,
    multiline: bool,
    password: bool,
    read_only: bool,
    /// The real text of a password field (the editor holds bullets).
    real: String,
    scroll: (f64, f64),
    caret_on: bool,
    focused: bool,
    /// The field's context menu is open: the selection stays visible (dimmed) while the menu has
    /// the focus.
    menu_open: bool,
    placeholder: String,
    dragging: bool,
    clicks: (Instant, Point, u32),
    /// A finger is being used: the handles and the toolbar show.
    touch_mode: bool,
    /// The end of the selection that stays put while a handle is dragged.
    drag_fixed: Option<usize>,
    /// Counts presses, to tell a long press timer which press it was started for.
    press_seq: u32,
    press_at: Option<(f64, f64)>,
    /// A finger went down on text that scrolls: only a tap sets the caret.
    tap_waits: bool,
    /// The scroll bar's thumb is being dragged: where along it the pointer holds it.
    bar_drag: Option<f64>,
    /// Where the press is, in the editor's own coordinates.
    press_pos: (f64, f64),
    size: (f64, f64),
    explicit_size: Option<f32>,
    applied_size: f32,
    /// A text area was laid out at its real width (intrinsic sizing then reuses that layout).
    has_width: bool,
    mono: bool,
    family: Option<&'static str>,
    /// It is a Markdown editor.
    #[cfg(feature = "markdown-editor")]
    markdown: bool,
    /// The link or check box under the press, and where the press is in the window and in the
    /// text: a click if the pointer stays there.
    #[cfg(feature = "markdown-editor")]
    pressed: Option<(
        markdown_editor::Hit,
        std::ops::Range<usize>,
        Point,
        (f32, f32),
    )>,
}

impl Ed {
    fn new(cfg: &EditorConfig) -> Self {
        let size = cfg
            .font_size
            .unwrap_or_else(|| theme_peek(|t| t.font_base()));
        let mut editor = Doc::new(size);
        let mut ed = Self {
            editor: Doc::new(size),
            multiline: cfg.multiline,
            password: cfg.password,
            read_only: cfg.read_only,
            real: String::new(),
            scroll: (0.0, 0.0),
            caret_on: true,
            focused: false,
            menu_open: false,
            placeholder: String::new(),
            dragging: false,
            clicks: (
                Instant::now()
                    .checked_sub(Duration::from_secs(10))
                    .unwrap_or_else(Instant::now),
                Point::ZERO,
                0,
            ),
            touch_mode: false,
            drag_fixed: None,
            press_seq: 0,
            press_at: None,
            tap_waits: false,
            bar_drag: None,
            press_pos: (0.0, 0.0),
            size: (0.0, 0.0),
            explicit_size: cfg.font_size,
            applied_size: size,
            has_width: false,
            mono: cfg.mono,
            family: cfg.family,
            #[cfg(feature = "markdown-editor")]
            markdown: cfg.markdown.is_some(),
            #[cfg(feature = "markdown-editor")]
            pressed: None,
        };
        #[cfg(feature = "markdown-editor")]
        if let Some(ext) = &cfg.markdown {
            editor.set_markdown(ext.styler());
        }
        editor.edit_styles().insert(StyleProperty::FontSize(size));
        // A password's history would hold the bullets, not the text.
        editor.set_undoable(!cfg.password);
        ed.editor = editor;
        ed.apply_base_styles();
        ed
    }

    fn apply_base_styles(&mut self) {
        let styles = self.editor.edit_styles();
        styles.insert(StyleProperty::Brush(BrushIndex(0)));
        if self.mono {
            styles.insert(StyleProperty::FontFamily(
                parley::fontique::GenericFamily::Monospace.into(),
            ));
        } else if let Some(family) = self.family {
            crate::text::ensure_family(family);
            styles.insert(StyleProperty::FontFamily(parley::FontFamily::named(family)));
        }
    }

    fn sync_size(&mut self) {
        let size = self
            .explicit_size
            .unwrap_or_else(|| theme_peek(|t| t.font_base()));
        if size != self.applied_size {
            self.applied_size = size;
            self.editor
                .edit_styles()
                .insert(StyleProperty::FontSize(size));
        }
    }

    fn with_driver<R>(&mut self, f: impl FnOnce(&mut DocDriver<'_>) -> R) -> R {
        with_fonts(|fo| {
            let mut d = self.editor.driver(&mut fo.fcx, &mut fo.lcx);
            f(&mut d)
        })
    }

    fn text(&self) -> String {
        if self.password {
            self.real.clone()
        } else {
            self.editor.raw_text()
        }
    }

    /// Replaces the text with one that came from outside (the value signal). The selection
    /// follows the change: offsets before the changed part stay, offsets after it keep their
    /// distance from the end, offsets inside it go to the end of the new part. The scroll
    /// position stays unless the caret would leave the view.
    fn set_text(&mut self, text: &str) {
        if self.editor.is_composing() {
            self.with_driver(|d| d.clear_compose());
        }
        let old = self.text();
        let to_char = |byte: usize| {
            if self.password {
                byte / BULLET_LEN
            } else {
                old.get(..byte).map_or(0, |s| s.chars().count())
            }
        };
        let (anchor, focus) = (
            to_char(self.editor.anchor_index()),
            to_char(self.editor.focus_index()),
        );
        let (anchor, focus) = (
            map_offset(&old, text, anchor),
            map_offset(&old, text, focus),
        );
        if self.password {
            self.real = text.to_owned();
            let bullets = BULLET.repeat(text.chars().count());
            self.editor.set_text(&bullets);
        } else {
            self.editor.set_text(text);
        }
        let to_byte = |chars: usize| {
            if self.password {
                chars * BULLET_LEN
            } else {
                text.char_indices()
                    .nth(chars)
                    .map_or(text.len(), |(i, _)| i)
            }
        };
        let (anchor, focus) = (to_byte(anchor), to_byte(focus));
        self.with_driver(|d| d.select_byte_range(anchor, focus));
        self.ensure_caret_visible();
    }

    /// The editor's byte offset of a byte offset into the real text (they differ for passwords,
    /// whose editor holds bullets).
    fn real_to_doc(&self, at: usize) -> usize {
        if self.password {
            let at = at.min(self.real.len());
            self.real[..at].chars().count() * BULLET_LEN
        } else {
            at
        }
    }

    /// The byte offset into the real text of an editor offset.
    fn doc_to_real(&self, at: usize) -> usize {
        if self.password {
            self.real
                .char_indices()
                .nth(at / BULLET_LEN)
                .map_or(self.real.len(), |(i, _)| i)
        } else {
            at
        }
    }

    /// The selection (anchor, focus) as byte offsets into the real text.
    fn real_selection(&self) -> (usize, usize) {
        (
            self.doc_to_real(self.editor.anchor_index()),
            self.doc_to_real(self.editor.focus_index()),
        )
    }

    /// Selects `anchor..focus` (real text offsets) unless it is selected already (moving the
    /// selection would end the undo step).
    fn select_real(&mut self, anchor: usize, focus: usize) {
        let (a, f) = (self.real_to_doc(anchor), self.real_to_doc(focus));
        if (self.editor.anchor_index(), self.editor.focus_index()) != (a, f) {
            self.with_driver(|d| d.select_byte_range(a, f));
        }
    }

    fn selection_chars(&self) -> (usize, usize) {
        let r = self.editor.selection_range();
        (r.start / BULLET_LEN, r.end / BULLET_LEN)
    }

    fn replace_real(&mut self, a: usize, b: usize, with: &str) {
        let byte = |s: &str, n: usize| s.char_indices().nth(n).map_or(s.len(), |(i, _)| i);
        let (ba, bb) = (byte(&self.real, a), byte(&self.real, b));
        self.real.replace_range(ba..bb, with);
    }

    fn insert(&mut self, s: &str) {
        if self.read_only {
            return;
        }
        let s = if self.multiline {
            s.replace("\r\n", "\n")
        } else {
            s.replace(['\n', '\r'], " ")
        };
        if s.is_empty() {
            return;
        }
        if self.password {
            let (a, b) = self.selection_chars();
            self.replace_real(a, b, &s);
            let bullets = BULLET.repeat(s.chars().count());
            self.with_driver(|d| d.insert_or_replace_selection(&bullets));
        } else {
            self.with_driver(|d| d.insert_or_replace_selection(&s));
        }
    }

    /// Runs a deleting operation; for password fields the real text follows.
    fn delete_with(&mut self, f: impl FnOnce(&mut DocDriver<'_>)) {
        if self.read_only {
            return;
        }
        if self.password {
            let before = self.editor.raw_text().chars().count();
            self.with_driver(f);
            let after = self.editor.raw_text().chars().count();
            let at = self.selection_chars().0;
            self.replace_real(at, at + before.saturating_sub(after), "");
        } else {
            self.with_driver(f);
        }
    }

    /// An on-screen keyboard's Backspace or Delete comes as the removal of the character at the
    /// caret. In a Markdown text it goes the way of the key, which keeps tables whole.
    #[cfg(feature = "markdown-editor")]
    fn delete_one(&mut self, range: &std::ops::Range<usize>) -> bool {
        let one = self
            .editor
            .raw_text()
            .get(range.clone())
            .is_some_and(|s| s.chars().count() == 1);
        let caret = self.editor.focus_index();
        if !one || !self.editor.is_collapsed() {
            false
        } else if range.end == caret {
            self.delete_with(|d| d.backdelete());
            true
        } else if range.start == caret {
            self.delete_with(|d| d.delete());
            true
        } else {
            false
        }
    }

    fn selected(&self) -> Option<String> {
        if self.password {
            return None;
        }
        self.editor.selected_text().filter(|t| !t.is_empty())
    }

    fn prepare_layout(&mut self, width: Option<f32>) {
        self.sync_size();
        self.editor
            .set_width(if self.multiline { width } else { None });
        if self.multiline && width.is_some_and(|w| w > 0.0) {
            self.has_width = true;
        }
        self.refresh();
    }

    /// The document, laid out.
    fn doc(&mut self) -> &Doc {
        self.refresh();
        &self.editor
    }

    fn refresh(&mut self) {
        with_fonts(|fo| self.editor.refresh(&mut fo.fcx, &mut fo.lcx));
    }

    /// Whether the caret is in a code block or the front matter of a Markdown text, where words
    /// are not those of a language.
    fn caret_in_code(&self) -> bool {
        #[cfg(feature = "markdown-editor")]
        if self.markdown {
            let text = self.editor.raw_text();
            let at = self.editor.focus_index().min(text.len());
            let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
            // With the caret's own line: what follows an opening fence is code, what follows a
            // closing one isn't.
            return !markdown_editor::syntax::outside_code(&text[..end]);
        }
        false
    }

    /// Up to 256 characters before the caret: the context the on-screen keyboard gets for its
    /// predictions (nothing for a password).
    fn before_caret(&self) -> String {
        if self.password {
            return String::new();
        }
        let at = self.editor.selection_range().start;
        self.editor.text_before(at, 256)
    }

    /// The height of a line of text as the font has it (from the current layout; an estimate
    /// while there is none).
    fn line_height(&mut self) -> f32 {
        Some(self.doc().first_line_height())
            .filter(|h| *h > 0.0)
            .unwrap_or(self.applied_size * 1.35)
    }

    fn measure(&mut self, width: Option<f32>) -> (f32, f32) {
        // A field gives way when the room is short (0 is the minimum size).
        let w = if self.multiline {
            width.unwrap_or(AREA_WIDTH)
        } else {
            width.map_or(NATURAL_WIDTH, |m| NATURAL_WIDTH.min(m))
        };
        // A text area's intrinsic size (no width, or none at all) is asked for with every layout:
        // answered from the layout at the real width, as breaking all lines again for it costs.
        let intrinsic = self.multiline && width.is_none_or(|w| w <= 0.0) && self.has_width;
        if !intrinsic {
            self.prepare_layout(Some(w));
        }
        let h = self.doc().height();
        let min = self.line_height()
            * if self.multiline && !self.read_only {
                AREA_LINES
            } else {
                1.0
            };
        (w, h.max(min))
    }

    /// Where the ends of the selection are, in window coordinates (`origin` is the editor's).
    fn touch_geo(&mut self, origin: (f64, f64)) -> Option<Geo> {
        if !self.focused || !self.touch_mode || self.size.0 <= 0.0 {
            return None;
        }
        self.prepare_layout(Some(self.size.0 as f32));
        let (sx, sy) = self.scroll;
        let at = |x: f64, y: f64| Point::new(origin.0 + x - sx, origin.1 + y - sy);
        // Read-only text has no caret, so no caret handle either; only a selection has handles.
        if self.read_only && self.editor.is_collapsed() {
            return None;
        }
        let (start, end, collapsed) = if self.editor.is_collapsed() {
            let c = self.editor.cursor_geometry(1.5)?;
            (at(c.x0, c.y1), at(c.x0, c.y1), true)
        } else {
            let sel = self.editor.selection_geometry(f32::MIN, f32::MAX);
            let (first, last) = (*sel.first()?, *sel.last()?);
            (at(first.x0, first.y1), at(last.x1, last.y1), false)
        };
        // A caret scrolled out of the field has no handle.
        let line_height = self.line_height() as f64;
        let inside = |p: Point| {
            p.x >= origin.0 - 1.0
                && p.x <= origin.0 + self.size.0 + 1.0
                && p.y >= origin.1 - 1.0
                && p.y <= origin.1 + self.size.1 + line_height + 1.0
        };
        (inside(start) && inside(end)).then_some(Geo {
            start,
            end,
            line_height,
            collapsed,
        })
    }

    /// Where the input method should open its candidates (the composed word, or the caret), in
    /// window coordinates (`origin` is the editor's).
    fn ime_area(&mut self, origin: (f64, f64)) -> Option<Rect> {
        let b = self.doc().ime_area()?;
        let (x, y) = (origin.0 - self.scroll.0, origin.1 - self.scroll.1);
        Some(Rect::new(b.x0 + x, b.y0 + y, b.x1 + x, b.y1 + y))
    }

    /// The scroll bar of a text area whose text is taller than it: (thumb start, thumb length,
    /// how far the text can scroll).
    fn bar(&mut self) -> Option<(f64, f64, f64)> {
        if !self.multiline || self.size.1 <= 0.0 {
            return None;
        }
        let total = self.doc().height() as f64;
        let max = total - self.size.1;
        let (start, len) =
            crate::scrollbar::Look::current().thumb_span(self.size.1, max, self.scroll.1)?;
        Some((start, len, max))
    }

    fn ensure_caret_visible(&mut self) {
        self.prepare_layout(Some(self.size.0 as f32));
        let Some(c) = self.editor.cursor_geometry(1.5) else {
            return;
        };
        let (w, h) = self.size;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if !self.multiline {
            let full = self.doc().full_width() as f64;
            if c.x1 - self.scroll.0 > w - 1.0 {
                self.scroll.0 = c.x1 - w + 1.0;
            }
            if c.x0 - self.scroll.0 < 0.0 {
                self.scroll.0 = c.x0;
            }
            self.scroll.0 = self.scroll.0.clamp(0.0, (full - w + 2.0).max(0.0));
        } else {
            let total = self.doc().height() as f64;
            if c.y1 - self.scroll.1 > h {
                self.scroll.1 = c.y1 - h;
            }
            if c.y0 - self.scroll.1 < 0.0 {
                self.scroll.1 = c.y0;
            }
            self.scroll.1 = self.scroll.1.clamp(0.0, (total - h).max(0.0));
        }
    }

    fn draw(&mut self, p: &mut imaging::Painter<'_>, size: kurbo::Size, disabled: bool) {
        self.size = (size.width, size.height);
        self.prepare_layout(Some(size.width as f32));
        let t = theme_peek(|t| t.clone());
        // Content that got smaller scrolls back.
        let total = {
            let d = self.doc();
            (d.full_width() as f64, d.height() as f64)
        };
        self.scroll.0 = self
            .scroll
            .0
            .clamp(0.0, (total.0 - size.width + 2.0).max(0.0));
        self.scroll.1 = self.scroll.1.clamp(0.0, (total.1 - size.height).max(0.0));
        let origin = Affine::translate((-self.scroll.0, -self.scroll.1));
        let empty = self.editor.is_empty() && !self.editor.is_composing();
        if empty && !self.placeholder.is_empty() {
            let style = TextStyle {
                size: self.applied_size,
                mono: self.mono,
                family: self.family,
                ..Default::default()
            };
            let mut layout = shape(&self.placeholder, &style, 1.0);
            // A shaped layout has no lines until it is broken.
            layout.break_all_lines(if self.multiline {
                Some(size.width as f32)
            } else {
                None
            });
            render_text(
                p,
                Affine::IDENTITY,
                &layout,
                &[Brush::Solid(t.placeholder)],
                true,
            );
        }
        #[cfg(feature = "markdown-editor")]
        if self.markdown {
            let view = (self.scroll.1 as f32, (self.scroll.1 + size.height) as f32);
            markdown_editor::draw_decorations(p, &self.editor, &t, origin, view);
        }
        // The Markdown editor shows it always: a search bar beside it selects what it found.
        #[cfg(feature = "markdown-editor")]
        let always = self.markdown;
        #[cfg(not(feature = "markdown-editor"))]
        let always = false;
        if (self.focused || self.menu_open || always) && !disabled {
            let sel = t.accent.with_alpha(if self.focused { 0.35 } else { 0.2 });
            let (top, bottom) = (self.scroll.1 as f32, (self.scroll.1 + size.height) as f32);
            for rect in self.editor.selection_geometry(top, bottom) {
                p.fill(
                    Rect::new(rect.x0, rect.y0, rect.x1, rect.y1) + origin.translation(),
                    sel,
                )
                .draw();
            }
        }
        if let Some((y, len, _)) = self.bar() {
            let area = Rect::new(0.0, 0.0, size.width, size.height);
            let active = self.bar_drag.is_some();
            crate::scrollbar::Look::of(&t).paint(p, Affine::IDENTITY, area, true, (y, len), active);
        }
        let color = if disabled { t.text_disabled } else { t.text };
        // Only the paragraphs and lines in view are recorded.
        let (top, bottom) = (self.scroll.1 as f32, (self.scroll.1 + size.height) as f32);
        #[cfg(feature = "markdown-editor")]
        let brushes = if self.markdown {
            markdown_editor::TextBrush::all(&t, color)
        } else {
            vec![Brush::Solid(color)]
        };
        #[cfg(not(feature = "markdown-editor"))]
        let brushes = [Brush::Solid(color)];
        for (x, y, layout) in self.editor.visible(top, bottom) {
            let at = origin * Affine::translate((x as f64, y as f64));
            let range = Some((top - y, bottom - y));
            render_text_lines(p, at, layout, &brushes, true, range);
        }
        // Read-only text (`selectable_text`) can be selected, but has no caret to type at.
        if self.focused
            && self.caret_on
            && !disabled
            && !self.read_only
            && let Some(c) = self.editor.cursor_geometry(1.5)
        {
            p.fill(
                Rect::new(c.x0, c.y0, c.x1, c.y1) + origin.translation(),
                t.text,
            )
            .draw();
        }
    }
}

fn touch(leaf: NodeId, layout: bool) {
    with_tree(|t| {
        if t.exists(leaf) {
            if layout {
                t.invalidate_layout(leaf);
            }
            t.invalidate(leaf);
        }
    });
}

pub(crate) fn build_editor(#[allow(unused_mut)] mut cfg: EditorConfig) -> Element {
    let value = cfg.value;
    let multiline = cfg.multiline;
    let password = cfg.password;
    let autofocus = cfg.autofocus;
    // Counts changes of text and selection (for hosts that mirror the field).
    let revision = Rc::new(std::cell::Cell::new(0u64));
    let replaced = Rc::new(std::cell::Cell::new(0u64));
    let ed = Rc::new(RefCell::new(Ed::new(&cfg)));
    let keyboard: Rc<dyn Fn() -> crate::ime::Keyboard> = {
        let (ed, plain) = (ed.clone(), cfg.keyboard());
        Rc::new(move || {
            let mut keyboard = plain;
            if ed.borrow().caret_in_code() {
                keyboard.capitalize = crate::ime::Capitalize::None;
                keyboard.autocorrect = false;
                keyboard.code = true;
            }
            keyboard
        })
    };
    #[cfg(feature = "markdown-editor")]
    let mut markdown_ext = cfg.markdown.take();
    // Set below, once there is a way to edit.
    #[cfg(feature = "markdown-editor")]
    let markdown: Rc<std::cell::OnceCell<Rc<markdown_editor::Attached>>> = Rc::default();
    {
        let mut e = ed.borrow_mut();
        e.set_text(&value.get_untracked());
        e.with_driver(|d| d.move_to_text_end());
    }

    let measure_ed = ed.clone();
    let draw_ed = ed.clone();
    let leaf = with_tree(|t| {
        let leaf = t.new_custom(Custom {
            measure: Some(Rc::new(move |w| measure_ed.borrow_mut().measure(w))),
            draw: Some(Rc::new(move |p, size, state| {
                draw_ed.borrow_mut().draw(p, size, state.disabled)
            })),
            inherit: false,
        });
        t.set_base(leaf, |s| {
            s.flex_grow = 1.0;
            s.flex_shrink = 1.0;
            s.min_size = Size {
                width: length(0.0),
                height: length(0.0),
            };
        });
        t.set_clip(leaf, true);
        leaf
    });
    #[cfg(feature = "markdown-editor")]
    let views = markdown_ext
        .as_mut()
        .and_then(|ext| ext.blocks.take())
        .map(|build| Rc::new(markdown_editor::Views::new(build)));
    #[cfg(feature = "markdown-editor")]
    let has_views = views.is_some();
    // The text, and the views of its blocks.
    #[cfg(feature = "markdown-editor")]
    let body = views.as_ref().map_or(leaf, |v| {
        with_tree(|t| {
            let b = t.new_box(TStyle {
                display: Display::Flex,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: Size::zero(),
                ..Default::default()
            });
            // Under the text, whose scroll bar and selection show over them.
            t.add_child(b, v.layer);
            t.add_child(b, leaf);
            b
        })
    });
    #[cfg(not(feature = "markdown-editor"))]
    let body = leaf;
    let wrapper = with_tree(|t| {
        let w = t.new_box(TStyle {
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            align_items: if multiline {
                AlignItems::STRETCH
            } else {
                AlignItems::CENTER
            },
            ..Default::default()
        });
        t.add_child(w, body);
        t.set_focusable(w, true);
        t.set_role(
            w,
            if password {
                Role::PasswordInput
            } else if multiline {
                Role::MultilineTextInput
            } else {
                Role::TextInput
            },
        );
        let value_ed = ed.clone();
        t.set_value_fn(w, Rc::new(move || value_ed.borrow().text()));
        t.set_cursor(w, Cursor::Text);
        t.set_clip(w, true);
        w
    });

    // After a layout: the views get their places, and the text makes room for them.
    #[cfg(feature = "markdown-editor")]
    if let Some(views) = &views {
        let (ed, shown) = (ed.clone(), views.clone());
        let hook =
            crate::tree::add_layout_hook(Rc::new(move || place_blocks(&ed, &shown, wrapper, leaf)));
        let views = views.clone();
        deltaui_reactive::on_cleanup(move || {
            crate::tree::remove_layout_hook(hook);
            views.dispose();
        });
    }

    // The placeholder follows its source.
    if let Some(ph) = cfg.placeholder {
        let ed2 = ed.clone();
        let initial = ph.bind(move |text: std::sync::Arc<str>| {
            ed2.borrow_mut().placeholder = text.to_string();
            touch(leaf, false);
        });
        ed.borrow_mut().placeholder = initial.to_string();
    }

    // The value signal writes into the editor (unless the editor is where it came from).
    {
        let ed = ed.clone();
        let revision = revision.clone();
        let replaced = replaced.clone();
        Effect::new(move || {
            let v = value.get();
            let differs = ed.borrow().text() != v;
            if differs {
                revision.set(revision.get() + 1);
                replaced.set(replaced.get() + 1);
                ed.borrow_mut().set_text(&v);
                crate::ime::set_context(&ed.borrow().text());
                touch(leaf, true);
            }
        });
    }
    // The theme's font size and colors.
    {
        let ed = ed.clone();
        Effect::new(move || {
            let size = crate::theme::theme().font_base();
            let _ = size;
            ed.borrow_mut().sync_size();
            touch(leaf, true);
        });
    }

    let focused = Signal::new(false);
    // The caret blinks while the field has the focus (read-only text has no caret).
    let read_only_text = cfg.read_only;
    deltaui_reactive::interval_while(
        move || focused.get() && !read_only_text,
        Duration::from_millis(530),
        {
            let ed = ed.clone();
            move || {
                let on = {
                    let mut e = ed.borrow_mut();
                    e.caret_on = !e.caret_on;
                    e.caret_on
                };
                let _ = on;
                touch(leaf, false);
            }
        },
    );

    let on_submit = cfg.on_submit.clone();
    let on_shift_enter = cfg.on_shift_enter.clone();
    let submit_on_enter = cfg.submit_on_enter;
    let on_cancel = cfg.on_cancel.clone();
    let on_change = cfg.on_change.clone();

    // Refreshes the touch selection handles (set once they exist; `after` needs it first).
    let refresh_cell: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
    // The handles sit at window positions: when the field moves (rotation, a resized window, a
    // keyboard coming up), they move with it.
    {
        let refresh_cell = refresh_cell.clone();
        let ed = ed.clone();
        let last = std::cell::Cell::new((f64::NAN, f64::NAN));
        let hook = crate::tree::add_layout_hook(Rc::new(move || {
            let Some(refresh) = refresh_cell.borrow().clone() else {
                return false;
            };
            {
                let e = ed.borrow();
                if !e.focused || !e.touch_mode {
                    return false;
                }
            }
            let Some(at) = with_tree(|t| {
                (t.exists(leaf) && t.window_of(leaf).is_some()).then(|| {
                    let r = t.rect_of(leaf);
                    (r.x0, r.y0)
                })
            }) else {
                return false;
            };
            if last.replace(at) == at {
                return false;
            }
            refresh();
            true
        }));
        deltaui_reactive::on_cleanup(move || crate::tree::remove_layout_hook(hook));
    }

    // Tells the input method where the caret is, while the field has the focus.
    let report_ime: Rc<dyn Fn()> = {
        let ed = ed.clone();
        Rc::new(move || {
            if !ed.borrow().focused {
                return;
            }
            let Some((win, origin)) =
                with_tree(|t| t.exists(leaf).then(|| (t.window_of(leaf), t.rect_of(leaf))))
            else {
                return;
            };
            let mut e = ed.borrow_mut();
            if let (Some(win), Some(area)) = (win, e.ime_area((origin.x0, origin.y0))) {
                crate::ime::set_area(win, area, e.applied_size);
            }
        })
    };

    // After something changed the editor: write the value, scroll, redraw.
    // Selected text becomes the primary selection (Linux: the middle button pastes it), once the
    // selection rests for a moment (not at every step of a drag).
    let claim_primary: Rc<dyn Fn()> = {
        let ed = ed.clone();
        let pending = Rc::new(std::cell::Cell::new(false));
        Rc::new(move || {
            if cfg!(not(target_os = "linux")) || ed.borrow().password || pending.get() {
                return;
            }
            if ed.borrow().editor.is_collapsed() {
                return;
            }
            pending.set(true);
            let (ed, pending) = (ed.clone(), pending.clone());
            deltaui_reactive::timeout(std::time::Duration::from_millis(100), move || {
                pending.set(false);
                if let Ok(e) = ed.try_borrow()
                    && let Some(text) = e.selected()
                {
                    crate::clipboard::write_primary(&text);
                }
            });
        })
    };
    let after: Rc<dyn Fn(bool, bool)> = {
        let claim_primary = claim_primary.clone();
        let report_ime = report_ime.clone();
        let revision = revision.clone();
        let ed = ed.clone();
        let refresh_cell = refresh_cell.clone();
        #[cfg(feature = "markdown-editor")]
        let markdown = markdown.clone();
        Rc::new(move |edited: bool, moved: bool| {
            revision.set(revision.get() + 1);
            let text = {
                let mut e = ed.borrow_mut();
                e.caret_on = true;
                e.size = with_tree(|t| {
                    let s = t.size_of(leaf);
                    (s.0 as f64, s.1 as f64)
                });
                e.ensure_caret_visible();
                edited.then(|| e.text())
            };
            if let Some(text) = &text {
                value.set_if_changed(text.clone());
                if let Some(f) = &on_change {
                    f(text.clone());
                }
            }
            if edited || moved {
                let before = ed.borrow().before_caret();
                crate::ime::set_context(&before);
                report_ime();
            }
            if edited {
                ed.borrow_mut().touch_mode = false;
            }
            claim_primary();
            if let Some(f) = refresh_cell.borrow().clone() {
                f();
            }
            // Moving the caret shows and hides markup, which changes the height.
            #[cfg(feature = "markdown-editor")]
            if let Some(m) = markdown.get() {
                m.changed(edited);
                return touch(leaf, true);
            }
            touch(leaf, edited);
        })
    };

    // Touch selection: handles at the ends of the selection and a toolbar.
    let read_only = cfg.read_only;
    let touch_ui = {
        let begin_ed = ed.clone();
        let drag_ed = ed.clone();
        let drag_after = after.clone();
        let all_ed = ed.clone();
        let all_after = after.clone();
        let copy_ed = ed.clone();
        let copy_after = after.clone();
        let cut_ed = ed.clone();
        let cut_after = after.clone();
        let paste_insert = None::<()>;
        let _ = paste_insert;
        let paste_after = after.clone();
        let paste_ed = ed.clone();
        let copy: Option<Rc<dyn Fn()>> = (!password).then(|| {
            Rc::new(move || {
                if let Some(text) = copy_ed.borrow().selected() {
                    crate::clipboard::write_text(text);
                }
                copy_ed.borrow_mut().touch_mode = false;
                copy_after(false, true);
            }) as Rc<dyn Fn()>
        });
        let cut: Option<Rc<dyn Fn()>> = (!password && !read_only).then(|| {
            Rc::new(move || {
                {
                    let mut e = cut_ed.borrow_mut();
                    if let Some(text) = e.selected() {
                        crate::clipboard::write_text(text);
                        e.delete_with(|d| d.delete_selection());
                    }
                }
                cut_after(true, true);
            }) as Rc<dyn Fn()>
        });
        let paste: Option<Rc<dyn Fn(String)>> = (!read_only).then(|| {
            Rc::new(move |text: String| {
                {
                    let mut e = paste_ed.borrow_mut();
                    if e.editor.is_composing() {
                        e.with_driver(|d| d.clear_compose());
                    }
                    e.insert(&text);
                }
                paste_after(true, true);
            }) as Rc<dyn Fn(String)>
        });
        let ui = touch_selection::attach(Ops {
            begin_drag: Rc::new(move |end| {
                let mut e = begin_ed.borrow_mut();
                let r = e.editor.selection_range();
                e.drag_fixed =
                    (!r.is_empty()).then(|| if end == End::Start { r.end } else { r.start });
            }),
            drag: Rc::new(move |p: Point| {
                {
                    let mut e = drag_ed.borrow_mut();
                    let Some(o) = with_tree(|t| t.exists(leaf).then(|| t.rect_of(leaf))) else {
                        return;
                    };
                    let (px, py) = (
                        (p.x - o.x0 + e.scroll.0) as f32,
                        (p.y - o.y0 + e.scroll.1) as f32,
                    );
                    let w = e.size.0 as f32;
                    e.prepare_layout(Some(w));
                    let fixed = e.drag_fixed;
                    e.with_driver(|d| match fixed {
                        Some(f) => {
                            d.move_to_byte(f);
                            d.extend_selection_to_point(px, py);
                        }
                        None => d.move_to_point(px, py),
                    });
                }
                drag_after(false, true);
            }),
            select_all: Rc::new(move || {
                all_ed.borrow_mut().with_driver(|d| d.select_all());
                all_after(false, true);
            }),
            copy,
            cut,
            paste,
        });
        let refresh_ed = ed.clone();
        let refresh: Rc<dyn Fn()> = Rc::new(move || {
            let Some(origin) = with_tree(|t| t.exists(leaf).then(|| t.rect_of(leaf))) else {
                return;
            };
            let geo = refresh_ed.borrow_mut().touch_geo((origin.x0, origin.y0));
            ui.set(geo);
        });
        *refresh_cell.borrow_mut() = Some(refresh);
        ui
    };

    #[cfg(feature = "markdown-editor")]
    if let Some(ext) = markdown_ext {
        let (read_ed, edit_ed, select_ed, caret_ed, live_ed) =
            (ed.clone(), ed.clone(), ed.clone(), ed.clone(), ed.clone());
        let (edit_after, select_after) = (after.clone(), after.clone());
        let ends_ed = ed.clone();
        let ops = markdown_editor::Ops {
            table_ends: Rc::new(move || ends_ed.borrow().editor.table_ends()),
            read: Rc::new(move || {
                let e = read_ed.borrow();
                (e.editor.raw_text(), e.editor.selection_range())
            }),
            edit: Rc::new(move |edit| {
                edit_ed.borrow_mut().with_driver(|d| {
                    d.clear_compose();
                    d.replace_range(edit.range, &edit.text, edit.selection);
                });
                edit_after(true, true);
            }),
            select: Rc::new(move |range| {
                select_ed
                    .borrow_mut()
                    .with_driver(|d| d.select_byte_range(range.start, range.end));
                select_after(false, true);
            }),
            caret: Rc::new(move || {
                let o = with_tree(|t| t.exists(leaf).then(|| t.rect_of(leaf)))?;
                caret_ed.borrow_mut().ime_area((o.x0, o.y0))
            }),
            node: wrapper,
            read_only,
            live: Rc::new(std::cell::Cell::new(true)),
        };
        let attached = ext.attach(ops, move |live| {
            let mut e = live_ed.borrow_mut();
            let at_caret = e.focused && !e.read_only;
            e.editor.show_markup(at_caret, !live);
            drop(e);
            touch(leaf, true);
        });
        let _ = markdown.set(attached);
    }

    // Typed text, pasted text and input-method commits.
    let insert: Rc<dyn Fn(&str)> = {
        let ed = ed.clone();
        let after = after.clone();
        #[cfg(feature = "markdown-editor")]
        let markdown = markdown.clone();
        Rc::new(move |s: &str| {
            // The Enter of an on-screen keyboard comes as text.
            #[cfg(feature = "markdown-editor")]
            if s == "\n"
                && !read_only
                && let Some(m) = markdown.get()
                && m.enter()
            {
                return;
            }
            {
                let mut e = ed.borrow_mut();
                if e.editor.is_composing() {
                    e.with_driver(|d| d.clear_compose());
                }
                e.insert(s);
            }
            after(true, true);
        })
    };

    // Ctrl+V and the menu: the clipboard's text, or else its picture, for who takes those.
    let paste: Rc<dyn Fn()> = {
        let insert = insert.clone();
        #[cfg(feature = "markdown-editor")]
        let markdown = markdown.clone();
        Rc::new(move || {
            let insert = insert.clone();
            #[cfg(feature = "markdown-editor")]
            let take = markdown.get().and_then(|m| m.image_taker());
            deltaui_reactive::spawn_local(async move {
                if let Some(text) = crate::clipboard::read_text().await {
                    insert(&text);
                } else {
                    #[cfg(feature = "markdown-editor")]
                    if let Some(take) = take
                        && let Some(image) = crate::clipboard::read_image().await
                    {
                        take(image);
                    }
                }
            });
        })
    };
    // In browsers, a paste is an event of its own.
    #[cfg(all(target_arch = "wasm32", feature = "markdown-editor"))]
    {
        let markdown = markdown.clone();
        crate::input::register_paste_image(
            wrapper,
            Rc::new(move |image| {
                if let Some(take) = markdown.get().and_then(|m| m.image_taker()) {
                    take(image);
                }
            }),
        );
    }

    // The context menu: a right-click, the Menu key or Shift+F10.
    let open_menu: Rc<dyn Fn(Point, bool)> = {
        use crate::widgets::menu::{MenuAnchor, menu_layer};
        let open = Signal::new(false);
        let anchor = Rc::new(std::cell::Cell::new(MenuAnchor::Point(Point::ZERO)));
        let focus_first = Rc::new(std::cell::Cell::new(false));
        let items: Rc<dyn Fn() -> crate::Menu> = {
            let (ed, after, paste) = (ed.clone(), after.clone(), paste.clone());
            Rc::new(move || field_menu(&ed, &after, &paste))
        };
        menu_layer(open, anchor.clone(), items, None, focus_first.clone());
        {
            let (ed, after) = (ed.clone(), after.clone());
            Effect::new(move || {
                let o = open.get();
                let changed = ed.try_borrow_mut().is_ok_and(|mut e| {
                    let changed = e.menu_open != o;
                    e.menu_open = o;
                    changed
                });
                if changed {
                    untrack(|| after(false, false));
                }
            });
        }
        Rc::new(move |at: Point, keyboard: bool| {
            anchor.set(MenuAnchor::Point(at));
            // Opened from the keyboard: the first entry has the focus.
            focus_first.set(keyboard);
            // Reopens at the new place if it was open already.
            open.set(false);
            open.set(true);
        })
    };
    let secondary: Rc<dyn Fn(Point)> = {
        let ed = ed.clone();
        let after = after.clone();
        let open_menu = open_menu.clone();
        Rc::new(move |at: Point| {
            crate::input::focus(wrapper);
            {
                let mut e = ed.borrow_mut();
                // A click outside the selection moves the caret there; inside, the menu acts on
                // the selection.
                let off = with_tree(|t| t.location_of(leaf));
                let (px, py) = (
                    (at.x - off.0 as f64 + e.scroll.0) as f32,
                    (at.y - off.1 as f64 + e.scroll.1) as f32,
                );
                let w = e.size.0 as f32;
                e.prepare_layout(Some(w));
                let at_index = e.editor.index_at_point(px, py);
                let sel = e.editor.selection_range();
                if sel.is_empty() || !(sel.start..=sel.end).contains(&at_index) {
                    e.with_driver(|d| d.move_to_point(px, py));
                }
            }
            after(false, true);
            open_menu(at, false);
        })
    };

    let key: KeyFn = {
        let ed = ed.clone();
        let after = after.clone();
        let open_menu = open_menu.clone();
        let paste = paste.clone();
        #[cfg(feature = "markdown-editor")]
        let markdown = markdown.clone();
        Rc::new(move |ev: &KeyboardEvent| {
            if ev.state != KeyState::Down {
                return false;
            }
            // A key for something in the view of a block, which comes by here.
            #[cfg(feature = "markdown-editor")]
            if has_views
                && with_tree(|t| t.window_of(wrapper).and_then(|w| t.win(w).focused))
                    != Some(wrapper)
            {
                return false;
            }
            // While the keyboard composes a word only Enter in a single-line field gets through:
            // the word is part of the text it submits.
            if ed.borrow().editor.is_composing()
                && !(matches!(&ev.key, Key::Named(NamedKey::Enter)) && !ed.borrow().multiline)
            {
                return false;
            }
            let shift = ev.modifiers.shift();
            let action = if cfg!(target_os = "macos") {
                ev.modifiers.meta()
            } else {
                ev.modifiers.ctrl()
            };
            if ev.key == Key::Named(NamedKey::ContextMenu)
                || (ev.key == Key::Named(NamedKey::F10) && shift)
            {
                // At the caret.
                let origin = with_tree(|t| t.rect_of(leaf));
                let at = ed
                    .borrow_mut()
                    .ime_area((origin.x0, origin.y0))
                    .map_or(origin.center(), |r| Point::new(r.x0, r.y1));
                open_menu(at, true);
                return true;
            }
            // Words: Ctrl, Option on macOS, where Cmd goes to the edges of lines and the text.
            let word = if cfg!(target_os = "macos") {
                ev.modifiers.alt()
            } else {
                ev.modifiers.ctrl()
            };
            let mac_line = cfg!(target_os = "macos") && ev.modifiers.meta();
            #[cfg(feature = "markdown-editor")]
            if let Some(m) = markdown.get()
                && m.key(ev, action)
            {
                return true;
            }
            let mut edited = false;
            let mut moved = true;
            {
                let mut e = ed.borrow_mut();
                match &ev.key {
                    Key::Character(c) if action && c.eq_ignore_ascii_case("x") => {
                        if let Some(text) = e.selected() {
                            crate::clipboard::write_text(text);
                            if !e.read_only {
                                e.delete_with(|d| d.delete_selection());
                                edited = true;
                            }
                        }
                    }
                    Key::Character(c) if action && c.eq_ignore_ascii_case("c") => {
                        if let Some(text) = e.selected() {
                            crate::clipboard::write_text(text);
                        }
                        moved = false;
                    }
                    Key::Character(c) if action && c.eq_ignore_ascii_case("v") => {
                        drop(e);
                        paste();
                        return true;
                    }
                    // Ctrl+Z undoes, Ctrl+Shift+Z and Ctrl+Y redo (Cmd on macOS).
                    Key::Character(c)
                        if action
                            && !e.read_only
                            && (c.eq_ignore_ascii_case("z") || c.eq_ignore_ascii_case("y")) =>
                    {
                        let redo = shift || c.eq_ignore_ascii_case("y");
                        edited = e.with_driver(|d| if redo { d.redo() } else { d.undo() });
                    }
                    Key::Character(c) if action && c.eq_ignore_ascii_case("a") => {
                        e.with_driver(|d| {
                            if shift {
                                d.collapse_selection()
                            } else {
                                d.select_all()
                            }
                        });
                    }
                    // macOS: Cmd+Left/Right go to the line's edges, Cmd+Up/Down to the text's.
                    Key::Named(NamedKey::ArrowLeft) if mac_line => {
                        e.with_driver(|d| line_or_text_edge(d, false, false, shift))
                    }
                    Key::Named(NamedKey::ArrowRight) if mac_line => {
                        e.with_driver(|d| line_or_text_edge(d, true, false, shift))
                    }
                    Key::Named(NamedKey::ArrowUp) if mac_line => {
                        e.with_driver(|d| line_or_text_edge(d, false, true, shift))
                    }
                    Key::Named(NamedKey::ArrowDown) if mac_line => {
                        e.with_driver(|d| line_or_text_edge(d, true, true, shift))
                    }
                    Key::Named(NamedKey::ArrowLeft) => e.with_driver(|d| match (word, shift) {
                        (true, true) => d.select_word_left(),
                        (true, false) => d.move_word_left(),
                        (false, true) => d.select_left(),
                        (false, false) => d.move_left(),
                    }),
                    Key::Named(NamedKey::ArrowRight) => e.with_driver(|d| match (word, shift) {
                        (true, true) => d.select_word_right(),
                        (true, false) => d.move_word_right(),
                        (false, true) => d.select_right(),
                        (false, false) => d.move_right(),
                    }),
                    // Ctrl+Up/Down (Option on macOS): by paragraph.
                    Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) if e.multiline && word => {
                        let down = ev.key == Key::Named(NamedKey::ArrowDown);
                        e.with_driver(|d| d.paragraph(down, shift))
                    }
                    Key::Named(NamedKey::ArrowUp) if e.multiline => {
                        e.with_driver(|d| if shift { d.select_up() } else { d.move_up() })
                    }
                    Key::Named(NamedKey::ArrowDown) if e.multiline => e.with_driver(|d| {
                        if shift {
                            d.select_down()
                        } else {
                            d.move_down()
                        }
                    }),
                    Key::Named(NamedKey::PageUp | NamedKey::PageDown) if e.multiline => {
                        let down = ev.key == Key::Named(NamedKey::PageDown);
                        // A page is the visible height, less a line that stays in view.
                        let line = e.editor.first_line_height();
                        let height = (e.size.1 as f32 - line).max(line);
                        e.with_driver(|d| d.page(down, height, shift))
                    }
                    Key::Named(NamedKey::Home) => e.with_driver(|d| match (action, shift) {
                        (true, true) => d.select_to_text_start(),
                        (true, false) => d.move_to_text_start(),
                        (false, true) => d.select_to_line_start(),
                        (false, false) => d.move_to_line_start(),
                    }),
                    Key::Named(NamedKey::End) => e.with_driver(|d| match (action, shift) {
                        (true, true) => d.select_to_text_end(),
                        (true, false) => d.move_to_text_end(),
                        (false, true) => d.select_to_line_end(),
                        (false, false) => d.move_to_line_end(),
                    }),
                    Key::Named(NamedKey::Delete) if !e.read_only => {
                        e.delete_with(|d| if word { d.delete_word() } else { d.delete() });
                        edited = true;
                    }
                    // macOS: Cmd+Backspace deletes to the line's start.
                    Key::Named(NamedKey::Backspace) if !e.read_only && mac_line => {
                        let collapsed = e.editor.is_collapsed();
                        e.delete_with(|d| {
                            if collapsed {
                                d.select_to_line_start();
                            }
                            d.delete_selection();
                        });
                        edited = true;
                    }
                    Key::Named(NamedKey::Backspace) if !e.read_only => {
                        e.delete_with(|d| {
                            if word {
                                d.backdelete_word()
                            } else {
                                d.backdelete()
                            }
                        });
                        edited = true;
                    }
                    Key::Named(NamedKey::Enter)
                        if shift && !e.multiline && on_shift_enter.is_some() =>
                    {
                        drop(e);
                        if let Some(f) = &on_shift_enter {
                            f();
                        }
                        return true;
                    }
                    Key::Named(NamedKey::Enter) => {
                        // In a text area, Ctrl+Enter (Cmd+Enter) submits, and with
                        // `submit_on_enter` Enter too, but not Shift+Enter or an on-screen
                        // keyboard's Enter (there it means a new line).
                        let submits = on_submit.is_some()
                            && (action
                                || submit_on_enter
                                    && !shift
                                    && !crate::input::is_soft_keyboard_key());
                        if e.multiline && !e.read_only && !submits {
                            e.insert("\n");
                            edited = true;
                        } else {
                            let text = e.text();
                            drop(e);
                            if let Some(f) = &on_submit {
                                f(text);
                            }
                            return true;
                        }
                    }
                    Key::Named(NamedKey::Escape) => {
                        drop(e);
                        if let Some(f) = &on_cancel {
                            f();
                            return true;
                        }
                        return false;
                    }
                    Key::Character(text)
                        if !action && !ev.modifiers.alt()
                            || matches!(&ev.key, Key::Character(_))
                                && ev.modifiers.alt()
                                && ev.modifiers.ctrl() =>
                    {
                        let text = text.to_string();
                        e.insert(&text);
                        edited = true;
                    }
                    _ => return false,
                }
            }
            after(edited, moved);
            true
        })
    };

    let pointer: PointerFn = {
        let ed = ed.clone();
        let after = after.clone();
        let insert = insert.clone();
        #[cfg(feature = "markdown-editor")]
        let markdown = markdown.clone();
        Rc::new(move |e: &Ptr| {
            let off = with_tree(|t| t.location_of(leaf));
            let (x, y) = (e.x - off.0 as f64, e.y - off.1 as f64);
            let mut state = ed.borrow_mut();
            let (px, py) = ((x + state.scroll.0) as f32, (y + state.scroll.1) as f32);
            // A press on a link or a check box is a click once it is let go; moved, it selects
            // text from there (or scrolls, with a finger).
            #[cfg(feature = "markdown-editor")]
            if state.markdown {
                let at = Point::new(e.wx, e.wy);
                match e.phase {
                    Phase::Down if e.button == 0 && !e.shift => {
                        // The size of the last drawing may be missing or old.
                        let w = with_tree(|t| t.size_of(leaf)).0;
                        state.prepare_layout(Some(w));
                        let action = with_tree(|t| {
                            if cfg!(target_os = "macos") {
                                t.mods.meta
                            } else {
                                t.mods.ctrl
                            }
                        });
                        let hit = state.editor.hit(px, py).filter(|(hit, _)| match hit {
                            markdown_editor::Hit::Check => !state.read_only,
                            markdown_editor::Hit::Link(_, editing) => !editing || action,
                        });
                        state.pressed = hit.map(|(hit, range)| (hit, range, at, (px, py)));
                        if state.pressed.is_some() {
                            return true;
                        }
                    }
                    Phase::Move => {
                        if let Some((_, _, from, (fx, fy))) = &state.pressed {
                            if (at - *from).hypot() <= 6.0 {
                                return true;
                            }
                            let (fx, fy) = (*fx, *fy);
                            state.pressed = None;
                            if e.touch {
                                return true;
                            }
                            state.with_driver(|d| d.move_to_point(fx, fy));
                            state.dragging = true;
                            drop(state);
                            crate::input::focus(wrapper);
                            after(false, true);
                            return true;
                        }
                    }
                    Phase::Up | Phase::Cancel => {
                        if let Some((hit, range, ..)) = state.pressed.take() {
                            let check = matches!(hit, markdown_editor::Hit::Check);
                            let scroll = state.scroll;
                            drop(state);
                            if e.phase == Phase::Up
                                && let Some(m) = markdown.get()
                            {
                                m.activate(hit, range);
                                // The caret may be far from the box: what was ticked stays in
                                // sight.
                                if check {
                                    ed.borrow_mut().scroll = scroll;
                                    touch(leaf, false);
                                }
                            }
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            match e.phase {
                // Linux: the middle button pastes the primary selection where it is pressed.
                Phase::Down if e.button == 1 && cfg!(target_os = "linux") && !state.read_only => {
                    state.with_driver(|d| d.move_to_point(px, py));
                    drop(state);
                    crate::input::focus(wrapper);
                    after(false, true);
                    let insert = insert.clone();
                    deltaui_reactive::spawn_local(async move {
                        if let Some(text) = crate::clipboard::read_primary().await {
                            insert(&text);
                        }
                    });
                    return true;
                }
                Phase::Down
                    if e.button == 0
                        && !e.touch
                        && x >= state.size.0 - crate::scrollbar::Look::current().grab_zone
                        && state.bar().is_some() =>
                {
                    let (start, len, max) = state.bar().unwrap();
                    let grab = if y >= start && y <= start + len {
                        y - start
                    } else {
                        len / 2.0
                    };
                    state.bar_drag = Some(grab);
                    let look = crate::scrollbar::Look::current();
                    state.scroll.1 = look.offset_for(state.size.1, len, max, y - grab);
                    drop(state);
                    touch(leaf, false);
                }
                Phase::Move if state.bar_drag.is_some() => {
                    let grab = state.bar_drag.unwrap();
                    if let Some((_, len, max)) = state.bar() {
                        let look = crate::scrollbar::Look::current();
                        state.scroll.1 = look.offset_for(state.size.1, len, max, y - grab);
                    }
                    drop(state);
                    touch(leaf, false);
                }
                Phase::Up | Phase::Cancel if state.bar_drag.is_some() => {
                    state.bar_drag = None;
                    drop(state);
                    touch(leaf, false);
                }
                Phase::Down if e.button == 0 => {
                    let now = Instant::now();
                    let pos = Point::new(e.wx, e.wy);
                    let (last, last_pos, n) = state.clicks;
                    let count = if now.duration_since(last) < MULTI_CLICK
                        && (pos - last_pos).hypot() < 6.0
                    {
                        n % 3 + 1
                    } else {
                        1
                    };
                    state.clicks = (now, pos, count);
                    state.dragging = !e.touch;
                    // Handles show once a tap is over, or a word is selected.
                    state.touch_mode = e.touch && count == 2;
                    state.press_seq += 1;
                    state.press_at = e.touch.then_some((e.wx, e.wy));
                    state.press_pos = (f64::from(px), f64::from(py));
                    if e.touch && count != 2 {
                        touch_ui.show_menu(false);
                    }
                    if e.touch {
                        let seq = state.press_seq;
                        let (ed, after) = (ed.clone(), after.clone());
                        deltaui_reactive::timeout(LONG_PRESS, move || {
                            if !with_tree(|t| t.exists(leaf)) {
                                return;
                            }
                            {
                                let mut e = ed.borrow_mut();
                                if e.press_seq != seq
                                    || e.press_at.is_none()
                                    || e.editor.is_composing()
                                {
                                    return;
                                }
                                let (px, py) = (e.press_pos.0 as f32, e.press_pos.1 as f32);
                                let w = e.size.0 as f32;
                                e.prepare_layout(Some(w));
                                let password = e.password;
                                let (full, height) = {
                                    let d = e.doc();
                                    (d.full_width(), d.height())
                                };
                                // Past the end of the text there is no word: only the caret.
                                let beyond = (!e.multiline && px > full) || py > height;
                                e.with_driver(|d| {
                                    if password {
                                        d.select_all();
                                    } else if beyond {
                                        d.move_to_point(px, py);
                                    } else {
                                        d.select_word_at_point(px, py);
                                    }
                                });
                                e.touch_mode = true;
                            }
                            crate::input::focus(wrapper);
                            after(false, true);
                            touch_ui.show_menu(true);
                        });
                    }
                    state.tap_waits = e.touch && count == 1 && state.bar().is_some();
                    if state.editor.is_composing() || state.tap_waits {
                        return true;
                    }
                    let w = state.size.0 as f32;
                    state.prepare_layout(Some(w));
                    let shift = e.shift;
                    state.with_driver(|d| match count {
                        2 => d.select_word_at_point(px, py),
                        3 => d.select_hard_line_at_point(px, py),
                        _ if shift => d.shift_click_extension(px, py),
                        _ => d.move_to_point(px, py),
                    });
                    drop(state);
                    if e.touch {
                        crate::input::focus(wrapper);
                    }
                    after(false, true);
                    if e.touch && count == 2 {
                        touch_ui.show_menu(true);
                    }
                }
                Phase::Move
                    if state
                        .press_at
                        .is_some_and(|p| (p.0 - e.wx).hypot(p.1 - e.wy) > 8.0) =>
                {
                    // A finger that moves is scrolling or dragging, not pressing and holding.
                    state.press_at = None;
                }
                Phase::Move if state.dragging => {
                    let w = state.size.0 as f32;
                    state.prepare_layout(Some(w));
                    state.with_driver(|d| d.extend_selection_to_point(px, py));
                    drop(state);
                    after(false, true);
                }
                Phase::Up | Phase::Cancel => {
                    state.dragging = false;
                    // A tap shows the caret's handle.
                    if e.phase == Phase::Up
                        && e.touch
                        && state.press_at.is_some()
                        && !state.touch_mode
                    {
                        state.touch_mode = true;
                        state.press_at = None;
                        if std::mem::take(&mut state.tap_waits) && !state.editor.is_composing() {
                            let w = state.size.0 as f32;
                            state.prepare_layout(Some(w));
                            let (px, py) = (state.press_pos.0 as f32, state.press_pos.1 as f32);
                            state.with_driver(|d| d.move_to_point(px, py));
                        }
                        drop(state);
                        crate::input::focus(wrapper);
                        after(false, true);
                        return true;
                    }
                    state.press_at = None;
                }
                _ => {}
            }
            true
        })
    };

    let wheel: WheelFn = {
        let ed = ed.clone();
        let refresh_cell = refresh_cell.clone();
        Rc::new(move |dx: f64, dy: f64| {
            let mut e = ed.borrow_mut();
            let before = e.scroll;
            if e.multiline {
                let total = e.doc().height() as f64;
                e.scroll.1 = (e.scroll.1 + dy).clamp(0.0, (total - e.size.1).max(0.0));
            } else {
                // A single line scrolls sideways: with a sideways wheel, or the wheel with Shift.
                // Without Shift, the wheel passes on, so a page keeps scrolling over its fields.
                let shift = with_tree(|t| t.mods.shift);
                let full = e.doc().full_width() as f64;
                e.scroll.0 = (e.scroll.0 + dx + if shift && dx == 0.0 { dy } else { 0.0 })
                    .clamp(0.0, (full - e.size.0 + 2.0).max(0.0));
            }
            let moved = e.scroll != before;
            let handles = moved && e.touch_mode;
            drop(e);
            if handles && let Some(refresh) = refresh_cell.borrow().clone() {
                refresh();
            }
            if moved {
                touch(leaf, false);
            }
            moved
        })
    };

    let focus: Rc<dyn Fn(bool)> = {
        let ed = ed.clone();
        let keyboard = keyboard.clone();
        #[cfg(feature = "markdown-editor")]
        let markdown = markdown.clone();
        Rc::new(move |f: bool| {
            {
                let mut e = ed.borrow_mut();
                e.focused = f;
                #[cfg(feature = "markdown-editor")]
                {
                    // With views, `place_blocks` hides it again: the focus may stay inside.
                    if f || !has_views {
                        let at_caret = f && !e.read_only;
                        e.editor.show_markup_at_caret(at_caret);
                    }
                }
                e.caret_on = true;
                if !f {
                    e.dragging = false;
                    e.touch_mode = false;
                }
            }
            // The field can be disposed while it still has the focus (its dialog closes, then the
            // focus goes back to what it was on). The focus leaves it after that, when its
            // signals (the touch handles' too) are gone: only the keyboard still has to hear
            // of it.
            if focused.try_update(|v| *v = f).is_some()
                && let Some(r) = refresh_cell.borrow().clone()
            {
                r();
            }
            let win = with_tree(|t| t.exists(leaf).then(|| t.window_of(leaf)).flatten());
            // Read-only text (`selectable_text`) can be selected but takes no typing: no
            // soft keyboard and no input method for it.
            if f && !ed.borrow().read_only {
                let before = ed.borrow().before_caret();
                crate::ime::set_context(&before);
                crate::ime::set_active(win, true, keyboard());
                report_ime();
            } else if !ed.borrow().read_only {
                crate::ime::set_active(win, false, keyboard());
            }
            #[cfg(feature = "markdown-editor")]
            if let Some(m) = markdown.get() {
                if !f {
                    m.close_suggestions();
                }
                return touch(leaf, true);
            }
            touch(leaf, false);
        })
    };

    let preedit: Rc<dyn Fn(&str, Option<(usize, usize)>)> = {
        let ed = ed.clone();
        let after = after.clone();
        Rc::new(move |text: &str, cursor: Option<(usize, usize)>| {
            {
                let mut e = ed.borrow_mut();
                if e.password || e.read_only {
                    return;
                }
                if text.is_empty() {
                    e.with_driver(|d| d.clear_compose());
                } else {
                    e.with_driver(|d| d.set_compose(text, cursor));
                }
            }
            after(false, true);
        })
    };

    with_tree(|t| {
        let ed = ed.clone();
        let mut h = t.handlers_mut(wrapper);
        h.own_scroll = Some(Rc::new(move |t: &crate::tree::Tree| {
            ed.try_borrow_mut().is_ok_and(|mut e| {
                let (w, h) = t.size_of(leaf);
                e.size = (f64::from(w), f64::from(h));
                e.bar().is_some()
            })
        }));
        h.key = Some(key);
        h.pointer = Some(pointer);
        h.wheel = Some(wheel);
        h.focus = Some(focus);
        h.text = Some(insert.clone());
        h.preedit = Some(preedit);
        h.secondary = Some(secondary);
    });
    // A tap on a button while a word is being composed: the word becomes text (so the button's
    // handler sees it in the value) and the keyboard starts over with it as context.
    crate::input::register_end_composition(wrapper, {
        let ed = ed.clone();
        let after = after.clone();
        Rc::new(move || {
            {
                let mut e = ed.borrow_mut();
                if !e.editor.is_composing() {
                    return;
                }
                e.with_driver(|d| d.finish_compose());
            }
            after(true, true);
            crate::ime::restart(&ed.borrow().before_caret());
        })
    });
    // Hosts that mirror the field in a platform one (the web) see its text and edit it.
    crate::input::register_text_bridge(
        wrapper,
        crate::input::TextBridge {
            text: {
                let ed = ed.clone();
                Rc::new(move || ed.borrow().text())
            },
            selection: {
                let ed = ed.clone();
                Rc::new(move || ed.borrow().real_selection())
            },
            edit: {
                let ed = ed.clone();
                let after = after.clone();
                #[cfg(feature = "markdown-editor")]
                let markdown = markdown.clone();
                Rc::new(
                    move |range: std::ops::Range<usize>, text: &str, sel: (usize, usize)| {
                        // An on-screen keyboard's Enter is a line break in the text it reports,
                        // perhaps behind the word it corrected. A Markdown editor takes it like
                        // the key: lists go on and tables stay whole.
                        #[cfg(feature = "markdown-editor")]
                        if !read_only
                            && let Some(m) = markdown.get()
                            && let Some(word) = text.strip_suffix('\n')
                            && !word.contains('\n')
                            && sel.0 == sel.1
                        {
                            {
                                let mut e = ed.borrow_mut();
                                if e.editor.is_composing() {
                                    e.with_driver(|d| d.clear_compose());
                                }
                                if range.is_empty() && word.is_empty() {
                                    // Among other line breaks only the caret tells which is new.
                                    let at = sel.0.saturating_sub(1);
                                    e.select_real(at, at);
                                } else {
                                    e.select_real(range.start, range.end);
                                    if word.is_empty() {
                                        e.delete_with(|d| d.delete_selection());
                                    } else {
                                        e.insert(word);
                                    }
                                }
                            }
                            if !m.enter() {
                                ed.borrow_mut().insert("\n");
                            }
                            return after(true, true);
                        }
                        let edited = {
                            let mut e = ed.borrow_mut();
                            if e.editor.is_composing() {
                                e.with_driver(|d| d.clear_compose());
                            }
                            let edited = !range.is_empty() || !text.is_empty();
                            if edited && !e.read_only {
                                #[cfg(feature = "markdown-editor")]
                                if e.markdown && text.is_empty() && e.delete_one(&range) {
                                    drop(e);
                                    return after(true, true);
                                }
                                e.select_real(range.start, range.end);
                                let before = e.editor.raw_text().len();
                                if text.is_empty() {
                                    e.delete_with(|d| d.delete_selection());
                                } else {
                                    e.insert(text);
                                }
                                // A pipe typed in a table is stored with a `\` before it.
                                let grown = (e.editor.raw_text().len() + range.len())
                                    .saturating_sub(before + text.len());
                                if grown > 0 && !e.password {
                                    let moved = |at| if at > range.start { at + grown } else { at };
                                    e.select_real(moved(sel.0), moved(sel.1));
                                    drop(e);
                                    return after(true, true);
                                }
                            }
                            e.select_real(sel.0, sel.1);
                            edited && !e.read_only
                        };
                        after(edited, true);
                    },
                )
            },
            revision: revision.clone(),
            replaced,
            keyboard,
            autofill: cfg.autofill,
        },
    );
    // Screen readers follow the caret and can move it (offsets into the shown text, so a
    // password's bullets).
    crate::a11y::register_text_access(wrapper, {
        let (e1, e2, e3) = (ed.clone(), ed.clone(), ed.clone());
        crate::a11y::TextAccess {
            text: Box::new(move || e1.borrow().editor.raw_text()),
            selection: Box::new(move || {
                let e = e2.borrow();
                (e.editor.anchor_index(), e.editor.focus_index())
            }),
            select: Box::new(move |a, f| {
                e3.borrow_mut().with_driver(|d| d.select_byte_range(a, f));
                touch(leaf, false);
            }),
        }
    });
    crate::input::register_replace_text(wrapper, {
        let ed = ed.clone();
        Rc::new(move |s: &str| {
            ed.borrow_mut().with_driver(|d| d.select_all());
            insert(s);
        })
    });

    if autofocus {
        crate::input::focus_when_mounted(wrapper, 8);
    }
    Element::new(wrapper)
}

/// Brings the views of a Markdown editor's blocks in step with its text; whether something has to
/// be laid out again.
#[cfg(feature = "markdown-editor")]
fn place_blocks(
    ed: &RefCell<Ed>,
    views: &markdown_editor::Views,
    wrapper: NodeId,
    leaf: NodeId,
) -> bool {
    let shown = with_tree(|t| {
        (t.exists(leaf) && t.window_of(leaf).is_some() && t.visible(leaf)).then(|| t.size_of(leaf))
    });
    let Some((width, height)) = shown.filter(|(w, _)| *w > 0.0) else {
        return false;
    };
    // A button in a view takes the focus: the text above it stays open, or the button would move
    // away from under the pointer.
    let focused = with_tree(|t| {
        let win = t.window_of(leaf)?;
        let mut at = t.win(win).focused;
        while at.is_some_and(|n| n != wrapper) {
            at = at.and_then(|n| t.parent(n));
        }
        at
    });
    let refresh = || {
        let mut e = ed.try_borrow_mut().ok()?;
        let at_caret = focused.is_some() && !e.read_only;
        e.editor.show_markup_at_caret(at_caret);
        e.prepare_layout(Some(width));
        Some(e)
    };
    let Some(e) = refresh() else { return false };
    let (version, blocks) = e.editor.blocks();
    let mut changed = views.is_behind(version);
    if changed {
        // The app's code may use the editor.
        let blocks = blocks.to_vec();
        drop(e);
        views.update(version, &blocks);
    } else {
        drop(e);
    }
    let Some(mut e) = refresh() else {
        return changed;
    };
    let blocks = e.editor.blocks().1.to_vec();
    let mut resized = false;
    for b in &blocks {
        let height = views.height(b.id);
        let bottom = e.editor.block_top(b) + b.height.unwrap_or(0.0);
        if e.editor.set_block_height(b.id, height) {
            resized = true;
            // What is on the screen stays where it is when a picture above it is loaded.
            if let (Some(old), Some(new)) = (b.height, height)
                && e.scroll.1 > 0.0
                && f64::from(bottom) <= e.scroll.1
            {
                e.scroll.1 += f64::from(new - old);
            }
        }
    }
    if resized {
        e.refresh();
        changed = true;
    }
    for b in &blocks {
        changed |= views.place(b.id, e.editor.block_top(b));
    }
    let total = f64::from(e.editor.height());
    e.scroll.1 = e.scroll.1.clamp(0.0, (total - f64::from(height)).max(0.0));
    let scroll = (0.0, e.scroll.1);
    drop(e);
    with_tree(|t| {
        t.set_virtual_extent(views.layer, Some(total));
        if t.scroll_offset(views.layer) != scroll {
            t.set_scroll_raw(views.layer, scroll);
        }
        if changed {
            t.invalidate_layout(leaf);
        }
    });
    changed
}

/// Where the character offset `at` in `old` lands in `new`: before the changed part (or at the
/// start of a replaced one) it stays, after it it keeps its distance from the end, inside it (or
/// where text was only inserted) it goes to the end of the new part.
fn map_offset(old: &str, new: &str, at: usize) -> usize {
    let old: Vec<char> = old.chars().collect();
    let new: Vec<char> = new.chars().collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let max_suffix = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    let at = at.min(old.len());
    let changed_end = old.len() - suffix;
    if at < prefix || (at == prefix && at < changed_end) {
        at
    } else if at > changed_end {
        new.len() - (old.len() - at)
    } else {
        new.len() - suffix
    }
}

/// The menu of a text field: undo, redo, cut, copy, paste, select all. What doesn't apply is
/// disabled: cut and copy without a selection or in a password field, editing in a read-only
/// one.
fn field_menu(
    ed: &Rc<RefCell<Ed>>,
    after: &Rc<dyn Fn(bool, bool)>,
    paste: &Rc<dyn Fn()>,
) -> crate::Menu {
    use crate::{Shortcut, menu_item, t};
    let (can_undo, can_redo, has_selection, password, read_only) = {
        let e = ed.borrow();
        (
            e.editor.can_undo(),
            e.editor.can_redo(),
            !e.editor.is_collapsed(),
            e.password,
            e.read_only,
        )
    };
    let edit = |redo: bool| {
        let (ed, after) = (ed.clone(), after.clone());
        move || {
            let edited = ed
                .borrow_mut()
                .with_driver(|d| if redo { d.redo() } else { d.undo() });
            after(edited, true);
        }
    };
    let mut menu = crate::menu();
    if !read_only && !password {
        menu = menu
            .item(
                menu_item(t("ui.undo"))
                    .shortcut(Shortcut::cmd_or_ctrl("z"))
                    .disabled(!can_undo),
                edit(false),
            )
            .item(
                menu_item(t("ui.redo"))
                    .shortcut(Shortcut::cmd_or_ctrl("z").shift())
                    .disabled(!can_redo),
                edit(true),
            )
            .separator();
    }
    let copy = {
        let ed = ed.clone();
        move || {
            if let Some(text) = ed.borrow().selected() {
                crate::clipboard::write_text(text);
            }
        }
    };
    if !read_only {
        let (ed, after) = (ed.clone(), after.clone());
        menu = menu.item(
            menu_item(t("ui.cut"))
                .shortcut(Shortcut::cmd_or_ctrl("x"))
                .disabled(!has_selection || password),
            move || {
                {
                    let mut e = ed.borrow_mut();
                    let Some(text) = e.selected() else {
                        return;
                    };
                    crate::clipboard::write_text(text);
                    e.delete_with(|d| d.delete_selection());
                }
                after(true, true);
            },
        );
    }
    menu = menu.item(
        menu_item(t("ui.copy"))
            .shortcut(Shortcut::cmd_or_ctrl("c"))
            .disabled(!has_selection || password),
        copy,
    );
    if !read_only {
        let paste = paste.clone();
        menu = menu.item(
            menu_item(t("ui.paste")).shortcut(Shortcut::cmd_or_ctrl("v")),
            move || paste(),
        );
    }
    let (ed, after) = (ed.clone(), after.clone());
    menu.separator().item(
        menu_item(t("ui.select_all")).shortcut(Shortcut::cmd_or_ctrl("a")),
        move || {
            ed.borrow_mut().with_driver(|d| d.select_all());
            after(false, true);
        },
    )
}

/// To the start or end (`end`) of the line, or of the text (`text`); `extend` keeps the anchor.
fn line_or_text_edge(d: &mut DocDriver<'_>, end: bool, text: bool, extend: bool) {
    match (text, end, extend) {
        (false, false, false) => d.move_to_line_start(),
        (false, false, true) => d.select_to_line_start(),
        (false, true, false) => d.move_to_line_end(),
        (false, true, true) => d.select_to_line_end(),
        (true, false, false) => d.move_to_text_start(),
        (true, false, true) => d.select_to_text_start(),
        (true, true, false) => d.move_to_text_end(),
        (true, true, true) => d.select_to_text_end(),
    }
}
