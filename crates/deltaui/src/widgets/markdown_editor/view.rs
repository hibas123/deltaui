//! The view, its handle for toolbars, and what the text editor asks it for: keys, clicks,
//! decorations and suggestions.

use crate::clipboard::ClipboardImage;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use accesskit::Role;
use deltaui_reactive::{Binding, IntoReactive, Signal, on_cleanup};
use kurbo::{Affine, BezPath, Circle, Point, Rect, RoundedRect, Stroke};
use taffy::NodeId;
use ui_events::keyboard::{Key, KeyboardEvent, NamedKey};

use super::edits::{self, Edit};
use super::table;
use super::{Decor, LinkTarget, MarkdownBlock, Styler, TableCommand};
use crate::theme::{Theme, theme};
use crate::view::{BaseStyle, Element, IntoText, View, ViewExt};
use crate::widgets::editor::{EditorConfig, build_editor};
use crate::widgets::overlay::{OverlaySpec, layer_view};
use crate::widgets::text_doc::Doc;
use crate::widgets::{
    InteractAction, InteractFlags, InteractState, column, interact, styles, text,
};

/// A Markdown editor bound two-way to `value` (feature `markdown-editor`).
///
/// The text is shown formatted while it is edited; the markup itself shows in the line with the
/// caret. Clicking a task's box ticks it, clicking a link calls
/// [`on_link`](MarkdownEditorView::on_link). Ctrl+B, Ctrl+I, Ctrl+E and Ctrl+K make bold, italic,
/// code and links, Ctrl+L turns lines into tasks and ticks them, Enter continues lists and Tab
/// indents. After Escape, Tab moves the focus on.
///
/// The rows of a table are edited in a grid: Tab goes to the next cell, Enter adds a row and leaves
/// the table from an empty one, and [`TableCommand`]s change rows and columns.
///
/// ```no_run
/// # use deltaui::prelude::*;
/// # fn main() { let _ = {
/// let note = signal(String::from("# Shopping\n\n- [ ] Milk\n- [x] Bread"));
/// markdown_editor(note)
///     .placeholder("Write something…")
///     .on_link(|target| println!("open {target:?}"))
///     .style(|s| s.fill_width().height(400.0))
/// # }; }
/// ```
pub fn markdown_editor(value: impl Into<Binding<String>>) -> MarkdownEditorView {
    let mut cfg = EditorConfig::new(value.into());
    cfg.multiline = true;
    cfg.markdown = Some(EditorExt::default());
    MarkdownEditorView {
        cfg,
        mods: Default::default(),
    }
}

/// A Markdown editor; see [`markdown_editor`].
pub struct MarkdownEditorView {
    cfg: EditorConfig,
    mods: crate::view::Mods,
}

impl MarkdownEditorView {
    fn ext(&mut self) -> &mut EditorExt {
        self.cfg.markdown.get_or_insert_with(Default::default)
    }

    /// Hint text shown while the editor is empty.
    pub fn placeholder(mut self, text: impl IntoText) -> Self {
        self.cfg.placeholder = Some(text.into_text());
        self
    }

    /// Called after every edit by the user, with the new text.
    pub fn on_change(mut self, f: impl FnMut(String) + 'static) -> Self {
        self.cfg.on_change = Some(crate::util::shared1(f));
        self
    }

    /// Called when the user clicks a link or a tag (with Ctrl, or Cmd on macOS, in the line that
    /// is being edited). Without it, web addresses open in the browser.
    pub fn on_link(mut self, f: impl FnMut(LinkTarget) + 'static) -> Self {
        self.ext().on_link = Some(crate::util::shared1(f));
        self
    }

    /// Called when a paste brings a picture and no text, such as a screenshot. The editor
    /// inserts nothing by itself: keep the picture somewhere and put a link to it in with
    /// [`MarkdownHandle::insert`].
    ///
    /// This is for Ctrl+V (Cmd+V on macOS) and the context menu, and in browsers for every
    /// paste. Where [`clipboard::read_image`](crate::clipboard::read_image) finds no pictures
    /// (Android, Wayland without the data-control protocol), it isn't called.
    ///
    /// ```no_run
    /// # use deltaui::prelude::*;
    /// # fn main() { let _ = {
    /// # let note = signal(String::new());
    /// markdown_editor(note).on_paste_image(|image| println!("{} bytes", image.to_png().len()))
    /// # }; }
    /// ```
    pub fn on_paste_image(mut self, f: impl FnMut(ClipboardImage) + 'static) -> Self {
        self.ext().on_image = Some(crate::util::shared1(f));
        self
    }

    /// Suggestions for what is being typed after `[[` or `#`: gets the typed part, returns what
    /// fits, the best first.
    ///
    /// ```no_run
    /// # use deltaui::prelude::*;
    /// # fn main() { let _ = {
    /// # let note = signal(String::new());
    /// markdown_editor(note).completions(|request| match request {
    ///     CompletionRequest::Link(typed) => ["Garden", "Groceries"]
    ///         .into_iter()
    ///         .filter(|n| n.to_lowercase().starts_with(&typed.to_lowercase()))
    ///         .map(Completion::new)
    ///         .collect(),
    ///     CompletionRequest::Tag(_) => vec![],
    /// })
    /// # }; }
    /// ```
    pub fn completions(
        mut self,
        f: impl Fn(&CompletionRequest) -> Vec<Completion> + 'static,
    ) -> Self {
        self.ext().complete = Some(Rc::new(f));
        self
    }

    /// Whether markup is hidden outside the line with the caret (default). Without live preview
    /// the text is still formatted, but every character shows.
    pub fn live_preview(mut self, on: impl IntoReactive<bool> + 'static) -> Self {
        self.ext().live = Some(on.into_reactive().into_fn());
        self
    }

    /// Shows a view for a picture or a code block. It takes the place of the text while the caret
    /// is elsewhere, and is below the text while that is edited. A click that the view has no use
    /// for goes on to the text. `None` shows the text as without this.
    ///
    /// `f` is called once for a block. Its code comes as a signal, so that the view stays while
    /// the code is edited. Without [live preview](Self::live_preview) there are no such views.
    ///
    /// ```no_run
    /// # use deltaui::prelude::*;
    /// # fn main() { let _ = {
    /// # let note = signal(String::new());
    /// markdown_editor(note).blocks(|block| match block {
    ///     MarkdownBlock::Code { language, code } if language == "count" => {
    ///         Some(text(move || format!("{} lines", code.get().lines().count())))
    ///     }
    ///     _ => None,
    /// })
    /// # }; }
    /// ```
    pub fn blocks<V: View>(mut self, f: impl Fn(MarkdownBlock) -> Option<V> + 'static) -> Self {
        self.ext().blocks = Some(Rc::new(move |b| f(b).map(View::build)));
        self
    }

    /// Lets toolbars and menus act on the editor.
    pub fn handle(mut self, handle: &MarkdownHandle) -> Self {
        self.ext().handle = Some(handle.clone());
        self
    }

    /// Font size of normal text in logical pixels; headings and code are relative to it.
    pub fn font_size(mut self, size: f32) -> Self {
        self.cfg.font_size = Some(size);
        self
    }

    /// The text can be selected, copied and its links followed, but not edited.
    pub fn read_only(mut self) -> Self {
        self.cfg.read_only = true;
        self
    }

    /// Takes the focus when the editor is shown.
    pub fn autofocus(mut self) -> Self {
        self.cfg.autofocus = true;
        self
    }
}

impl crate::view::Widget for MarkdownEditorView {
    fn base_style(&self) -> Option<BaseStyle> {
        Some(Rc::new(styles::text_input))
    }
    fn build_node(self) -> Element {
        build_editor(self.cfg)
    }
    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget MarkdownEditorView);

/// What a [`MarkdownHandle`] can do to the selected text, or the line or word at the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkdownCommand {
    /// `**bold**`, on and off.
    Bold,
    /// `*italic*`, on and off.
    Italic,
    /// `~~struck through~~`, on and off.
    Strikethrough,
    /// `==marked==`, on and off.
    Highlight,
    /// `` `code` ``, on and off.
    Code,
    /// `[text]()` with the caret where the address goes; a selected address becomes the target.
    Link,
    /// A heading of this level (1 to 6). The same level again, or 0, makes normal text.
    Heading(u8),
    /// `- ` in front of the lines, on and off.
    BulletList,
    /// `1. ` in front of the lines, on and off.
    NumberedList,
    /// `- [ ] ` in front of the lines, on and off.
    TaskList,
    /// `> ` in front of the lines, on and off.
    Quote,
    /// The lines become a fenced code block.
    CodeBlock,
    /// Ticks or unticks the tasks of the lines; other lines become tasks.
    ToggleTask,
    /// One level further in.
    Indent,
    /// One level back out.
    Outdent,
    /// Makes a table or changes the one with the caret.
    Table(TableCommand),
}

/// What a [`MarkdownEditorView::completions`] callback is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompletionRequest {
    /// The start of a `[[link]]`, as typed so far.
    Link(String),
    /// The start of a `#tag`, without the `#`.
    Tag(String),
}

/// A suggestion of a [`MarkdownEditorView::completions`] callback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    label: String,
    detail: Option<String>,
    insert: Option<String>,
}

impl Completion {
    /// Shows and inserts `label`.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: None,
            insert: None,
        }
    }

    /// A second, muted text, such as the folder of a note.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// What is inserted in place of the typed part, if it isn't the label.
    pub fn insert(mut self, text: impl Into<String>) -> Self {
        self.insert = Some(text.into());
        self
    }
}

/// Acts on a [`markdown_editor`] from outside: toolbars, menus, search results.
///
/// ```no_run
/// # use deltaui::prelude::*;
/// # fn main() { let _ = {
/// # let note = signal(String::new());
/// let editor = MarkdownHandle::new();
/// let bold = editor.clone();
/// column((
///     button("Bold").on_click(move || bold.run(MarkdownCommand::Bold)),
///     markdown_editor(note).handle(&editor),
/// ))
/// # }; }
/// ```
///
/// Without a shown editor its methods do nothing.
#[derive(Clone, Default)]
pub struct MarkdownHandle(Rc<RefCell<Option<Ops>>>);

/// What the text editor offers.
#[derive(Clone)]
pub(crate) struct Ops {
    /// The text and the selection.
    pub read: Rc<dyn Fn() -> (String, Range<usize>)>,
    pub edit: Rc<dyn Fn(Edit)>,
    pub select: Rc<dyn Fn(Range<usize>)>,
    /// Where the caret is in the window.
    pub caret: Rc<dyn Fn() -> Option<Rect>>,
    pub node: NodeId,
    pub read_only: bool,
    /// Markup is hidden, and tables are drawn as such.
    pub live: Rc<Cell<bool>>,
    /// The caret is on the last line of a table that ends the text.
    pub table_ends: Rc<dyn Fn() -> bool>,
}

/// Runs a command on the selection.
fn run(ops: &Ops, command: &MarkdownCommand) {
    use MarkdownCommand as C;
    let (text, sel) = (ops.read)();
    let of_lines = matches!(
        command,
        C::Heading(_)
            | C::BulletList
            | C::NumberedList
            | C::TaskList
            | C::Quote
            | C::CodeBlock
            | C::ToggleTask
            | C::Indent
            | C::Outdent
    );
    if of_lines && ops.live.get() && table::touches(&text, &sel) {
        return;
    }
    if let Some(edit) = edits::command(&text, sel, command) {
        (ops.edit)(edit);
    }
}

impl MarkdownHandle {
    /// A handle for [`MarkdownEditorView::handle`].
    pub fn new() -> Self {
        Self::default()
    }

    fn ops(&self) -> Option<Ops> {
        self.0.borrow().clone()
    }

    /// Runs a command on the selection and gives the editor the focus.
    pub fn run(&self, command: MarkdownCommand) {
        if let Some(ops) = self.ops().filter(|o| !o.read_only) {
            run(&ops, &command);
            crate::input::focus(ops.node);
        }
    }

    /// Whether the caret is in a table, which [`TableCommand`]s can change then.
    pub fn in_table(&self) -> bool {
        self.ops().is_some_and(|o| {
            let (text, sel) = (o.read)();
            !o.read_only && table::inside(&text, sel.end)
        })
    }

    /// Inserts `text` in place of the selection.
    pub fn insert(&self, text: impl Into<String>) {
        if let Some(ops) = self.ops().filter(|o| !o.read_only) {
            let (_, range) = (ops.read)();
            let text = text.into();
            let caret = range.start + text.len();
            (ops.edit)(Edit {
                range,
                text,
                selection: (caret, caret),
            });
        }
    }

    /// The selection as a byte range of the text (empty: the caret).
    pub fn selection(&self) -> Range<usize> {
        self.ops().map_or(0..0, |o| (o.read)().1)
    }

    /// Selects a byte range of the text and scrolls to it. Ends outside the text or within a
    /// character move to the nearest place before.
    pub fn select(&self, range: Range<usize>) {
        if let Some(ops) = self.ops() {
            (ops.select)(range);
        }
    }

    /// Gives the editor the focus.
    pub fn focus(&self) {
        if let Some(ops) = self.ops() {
            crate::input::focus(ops.node);
        }
    }
}

type Complete = Rc<dyn Fn(&CompletionRequest) -> Vec<Completion>>;

/// What makes a text area a Markdown editor.
#[derive(Default)]
pub(crate) struct EditorExt {
    live: Option<Box<dyn Fn() -> bool>>,
    handle: Option<MarkdownHandle>,
    on_link: Option<Rc<dyn Fn(LinkTarget)>>,
    complete: Option<Complete>,
    on_image: Option<Rc<dyn Fn(ClipboardImage)>>,
    pub(crate) blocks: Option<super::blocks::Build>,
}

/// The suggestions that are shown.
#[derive(Clone)]
struct Suggestions {
    items: Rc<Vec<Completion>>,
    /// The typed part they replace.
    range: Range<usize>,
    tag: bool,
}

/// The parts of [`EditorExt`] the editor's handlers use, once its node exists.
pub(crate) struct Attached {
    ops: Ops,
    on_link: Option<Rc<dyn Fn(LinkTarget)>>,
    complete: Option<Complete>,
    on_image: Option<Rc<dyn Fn(ClipboardImage)>>,
    shown: Signal<Option<Suggestions>>,
    /// Escape was pressed: the next Tab moves the focus instead of indenting.
    tab_leaves: Cell<bool>,
}

impl EditorExt {
    pub(crate) fn styler(&self) -> Styler {
        Styler {
            blocks: self.blocks.is_some(),
            ..Default::default()
        }
    }

    /// `live` is called with whether markup is hidden, now and when that changes.
    pub(crate) fn attach(self, ops: Ops, live: impl Fn(bool) + 'static) -> Rc<Attached> {
        if let Some(on) = self.live {
            let is_live = ops.live.clone();
            deltaui_reactive::Effect::new(move || {
                let on = on();
                is_live.set(on);
                live(on);
            });
        }
        if let Some(handle) = self.handle {
            *handle.0.borrow_mut() = Some(ops.clone());
            let node = ops.node;
            on_cleanup(move || {
                // A new editor may have taken the handle over already.
                let mut held = handle.0.borrow_mut();
                if held.as_ref().is_some_and(|o| o.node == node) {
                    *held = None;
                }
            });
        }
        let attached = Rc::new(Attached {
            ops,
            on_link: self.on_link,
            complete: self.complete,
            on_image: self.on_image,
            shown: Signal::new(None),
            tab_leaves: Cell::new(false),
        });
        if attached.complete.is_some() {
            suggestions(&attached);
        }
        attached
    }
}

impl Attached {
    /// Who takes a pasted picture, if the text may change.
    pub(crate) fn image_taker(&self) -> Option<Rc<dyn Fn(ClipboardImage)>> {
        self.on_image.clone().filter(|_| !self.ops.read_only)
    }

    /// A key press; `true` if it was a command.
    pub(crate) fn key(&self, ev: &KeyboardEvent, action: bool) -> bool {
        use MarkdownCommand as C;
        let leaves = self
            .tab_leaves
            .replace(ev.key == Key::Named(NamedKey::Escape));
        if self.ops.read_only || ev.modifiers.alt() {
            return false;
        }
        let shift = ev.modifiers.shift();
        let command = match &ev.key {
            Key::Named(NamedKey::Enter) if !shift && !action => return self.enter(),
            // Any line break would end the row.
            Key::Named(NamedKey::Enter) if !action => return self.enter_row(),
            Key::Named(NamedKey::Tab) if !action && !leaves => {
                let (text, sel) = (self.ops.read)();
                if self.ops.live.get()
                    && let Some(edit) = table::tab(&text, sel.end, shift)
                {
                    self.apply(edit);
                    return true;
                }
                let start = text[..sel.start].rfind('\n').map_or(0, |i| i + 1);
                let line = text[start..].split('\n').next().unwrap_or("");
                if shift {
                    C::Outdent
                } else if text[sel.clone()].contains('\n')
                    || super::syntax::list_marker(line).is_some()
                {
                    C::Indent
                } else {
                    let caret = sel.start + 4;
                    (self.ops.edit)(Edit {
                        range: sel,
                        text: "    ".into(),
                        selection: (caret, caret),
                    });
                    return true;
                }
            }
            Key::Character(c) if action => match (c.to_lowercase().as_str(), shift) {
                ("b", false) => C::Bold,
                ("i", false) => C::Italic,
                ("e", false) => C::Code,
                ("k", false) => C::Link,
                ("l", false) => C::ToggleTask,
                ("h", true) => C::Highlight,
                ("x", true) => C::Strikethrough,
                _ => return false,
            },
            // Out of a table at the end of the text.
            Key::Named(NamedKey::ArrowDown)
                if !shift && !action && self.ops.live.get() && (self.ops.table_ends)() =>
            {
                let end = (self.ops.read)().0.len();
                self.apply(Edit {
                    range: end..end,
                    text: "\n\n".into(),
                    selection: (end + 2, end + 2),
                });
                return true;
            }
            _ => return false,
        };
        run(&self.ops, &command);
        true
    }

    /// Enter; `false` where it is a plain line break.
    pub(crate) fn enter(&self) -> bool {
        if self.enter_row() {
            return true;
        }
        let (text, sel) = (self.ops.read)();
        match edits::enter(&text, sel) {
            Some(edit) => {
                (self.ops.edit)(edit);
                true
            }
            None => false,
        }
    }

    /// Enter in a table.
    fn enter_row(&self) -> bool {
        if !self.ops.live.get() {
            return false;
        }
        let (text, sel) = (self.ops.read)();
        let edit = table::enter(&text, sel.end);
        let found = edit.is_some();
        edit.into_iter().for_each(|e| self.apply(e));
        found
    }

    /// An edit, or only a new place for the caret.
    fn apply(&self, edit: Edit) {
        if edit.range.is_empty() && edit.text.is_empty() {
            (self.ops.select)(edit.selection.0..edit.selection.1);
        } else {
            (self.ops.edit)(edit);
        }
    }

    /// A click on a link or a task's box (its place in the text).
    pub(crate) fn activate(&self, hit: super::Hit, range: Range<usize>) {
        match hit {
            super::Hit::Check => {
                if !self.ops.read_only {
                    let (text, sel) = (self.ops.read)();
                    let ticked = text.get(range.clone()).is_some_and(|m| m != "[ ]");
                    let mark = if ticked { "[ ]" } else { "[x]" };
                    (self.ops.edit)(Edit {
                        range,
                        text: mark.into(),
                        // As long as before: the caret stays.
                        selection: (sel.start, sel.end),
                    });
                }
            }
            super::Hit::Link(target, _) => match (&self.on_link, &target) {
                (Some(f), _) => f(target),
                (None, LinkTarget::Url(url)) => crate::widgets::open_url(url),
                _ => {}
            },
        }
    }

    /// After the text (`edited`) or the caret changed: shows, updates or closes suggestions.
    pub(crate) fn changed(&self, edited: bool) {
        let Some(complete) = &self.complete else {
            return;
        };
        let open = self.shown.with_untracked(Option::is_some);
        if !edited && !open {
            return;
        }
        let (text, sel) = (self.ops.read)();
        let found = (sel.is_empty() && !self.ops.read_only)
            .then(|| edits::completion_at(&text, sel.start))
            .flatten();
        let next = found.and_then(|(tag, range)| {
            let typed = text[range.clone()].to_owned();
            let items = complete(&if tag {
                CompletionRequest::Tag(typed)
            } else {
                CompletionRequest::Link(typed)
            });
            (!items.is_empty()).then(|| Suggestions {
                items: Rc::new(items),
                range,
                tag,
            })
        });
        if open || next.is_some() {
            self.shown.set(next);
        }
    }

    pub(crate) fn close_suggestions(&self) {
        // Disposed with its editor: nothing is shown any more.
        if self.shown.try_with_untracked(Option::is_some) == Some(true) {
            self.shown.set(None);
        }
    }

    fn accept(&self, index: usize) {
        let Some(s) = self.shown.get_untracked() else {
            return;
        };
        let Some(item) = s.items.get(index) else {
            return;
        };
        let (text, _) = (self.ops.read)();
        let mut new = item.insert.clone().unwrap_or_else(|| item.label.clone());
        let mut caret = s.range.start + new.len();
        if s.tag {
            new.push(' ');
            caret += 1;
        } else {
            if !text[s.range.end..].starts_with("]]") {
                new.push_str("]]");
            }
            caret += 2;
        }
        (self.ops.edit)(Edit {
            range: s.range,
            text: new,
            selection: (caret, caret),
        });
        self.shown.set(None);
        crate::input::focus(self.ops.node);
    }
}

/// How many suggestions show.
const MAX_SUGGESTIONS: usize = 8;

/// The list under the caret. The editor keeps the focus, the arrow keys choose.
fn suggestions(attached: &Rc<Attached>) {
    let shown = attached.shown;
    let open = Signal::new(false);
    let active = Signal::new(0_usize);
    deltaui_reactive::Effect::new(move || {
        let some = shown.with(Option::is_some);
        active.set(0);
        open.set_if_changed(some);
    });
    let (ops, node) = (attached.ops.clone(), attached.ops.node);
    // Weak: the layer belongs to the editor, which holds `attached`.
    let weak = Rc::downgrade(attached);
    let _ = layer_view(
        open,
        move || {
            let at = (ops.caret)().unwrap_or(Rect::ZERO);
            OverlaySpec {
                at_point: Some((at.x0, at.y1 + 4.0)),
                keep: vec![node],
                ..Default::default()
            }
        },
        Rc::new(move || {
            let keys = weak.clone();
            crate::shortcuts::capture_keys(move |key, modifiers| {
                let (Some(a), true) = (keys.upgrade(), modifiers.is_empty()) else {
                    return false;
                };
                let len = shown
                    .with_untracked(|s| s.as_ref().map_or(0, |s| s.items.len()))
                    .clamp(1, MAX_SUGGESTIONS);
                match key {
                    NamedKey::ArrowDown => active.update(|i| *i = (*i + 1) % len),
                    NamedKey::ArrowUp => active.update(|i| *i = (*i + len - 1) % len),
                    NamedKey::Enter | NamedKey::Tab => a.accept(active.get_untracked()),
                    NamedKey::Escape => shown.set(None),
                    _ => return false,
                }
                true
            });
            let weak = weak.clone();
            crate::control::dynamic(
                move || shown.get().map(|s| s.items).unwrap_or_default().to_vec(),
                move |items: Vec<Completion>| {
                    let rows: Vec<Element> = items
                        .into_iter()
                        .take(MAX_SUGGESTIONS)
                        .enumerate()
                        .map(|(i, item)| suggestion(i, item, active, weak.clone()))
                        .collect();
                    column(rows).style(|s| s.fill_width())
                },
            )
            .style(|s| {
                let t = theme();
                s.width(280.0)
                    .padding(4.0)
                    .background(t.surface)
                    .border(crate::theme::border_width(), t.border)
                    .rounded_large()
                    .shadow_of(crate::theme::shadow_medium())
                    .color(t.text)
            })
            .build()
        }),
    );
}

fn suggestion(
    index: usize,
    item: Completion,
    active: Signal<usize>,
    attached: std::rc::Weak<Attached>,
) -> Element {
    let detail = item.detail.map(|d| {
        text(d)
            .ellipsis()
            .font_size(theme().font_small())
            .style(|s| s.color(theme().text_muted))
    });
    let content = column((text(item.label).ellipsis(), detail)).build();
    interact(
        content,
        Role::ListBoxOption,
        InteractFlags {
            activate: true,
            watch: true,
            ..Default::default()
        },
        InteractState::default(),
        move |action| match action {
            InteractAction::Activate(_) => {
                if let Some(a) = attached.upgrade() {
                    a.accept(index);
                }
            }
            InteractAction::Hover(true) => active.set(index),
            _ => {}
        },
    )
    .style(move |s| {
        s.fill_width()
            .padding_xy(10.0, 6.0)
            .rounded_small()
            .when(active.get() == index, |s| {
                s.background(theme().accent.with_alpha(0.28))
            })
    })
    .build()
}

/// Draws what is behind the text of the lines in view (`over`: what is in front of it).
pub(crate) fn draw_decorations(
    p: &mut imaging::Painter<'_>,
    doc: &Doc,
    t: &Theme,
    origin: Affine,
    view: (f32, f32),
) {
    let size = f64::from(doc.styles_font_size());
    for (decor, area, boxes) in doc.decorations(view.0, view.1) {
        let shift = origin.translation();
        let area = area + shift;
        let first = boxes
            .first()
            .map(|b| Rect::new(b.x0, b.y0, b.x1, b.y1) + shift);
        let mut fill_all = |color: peniko::Color, pad: f64| {
            for b in &boxes {
                let r = Rect::new(b.x0 - pad, b.y0, b.x1 + pad, b.y1) + shift;
                p.fill(RoundedRect::from_rect(r, 3.0), color).draw();
            }
        };
        match decor {
            Decor::Block => p.fill(area, t.text.with_alpha(0.05)).draw(),
            Decor::Quote(depth) => {
                for d in 0..*depth {
                    let x = area.x0 + 2.0 + 14.0 * d as f64;
                    let bar = Rect::new(x, area.y0, x + 3.0, area.y1);
                    p.fill(bar, t.accent.with_alpha(0.5)).draw();
                }
            }
            Decor::Rule => {
                let y = area.center().y.round();
                p.fill(Rect::new(area.x0, y, area.x1, y + 1.0), t.border)
                    .draw();
            }
            Decor::Cells(head) => {
                for r in &boxes {
                    let r = Rect::new(r.x0, r.y0, r.x1, r.y1) + shift;
                    let (y0, y1) = (r.y0.round(), r.y1.round());
                    if *head {
                        p.fill(r, t.text.with_alpha(0.05)).draw();
                    }
                    for line in [
                        Rect::new(r.x0, y0, r.x1 + 1.0, y0 + 1.0),
                        Rect::new(r.x0, y1, r.x1 + 1.0, y1 + 1.0),
                        Rect::new(r.x0, y0, r.x0 + 1.0, y1),
                        Rect::new(r.x1, y0, r.x1 + 1.0, y1),
                    ] {
                        p.fill(line, t.border).draw();
                    }
                }
            }
            Decor::Code(_) => fill_all(t.text.with_alpha(0.08), 2.0),
            Decor::Mark(_) => fill_all(t.warning.with_alpha(0.3), 0.0),
            Decor::Tag(_) => fill_all(t.accent.with_alpha(0.12), 2.0),
            Decor::Bullet(_) => {
                if let Some(r) = first {
                    let dot = Circle::new(r.center(), size * 0.17);
                    p.fill(dot, t.text_muted).draw();
                }
            }
            Decor::Check(_, done) => {
                if let Some(r) = first {
                    let side = size * 0.95;
                    let c = r.center();
                    let b = Rect::from_center_size(c, (side, side));
                    let shape = RoundedRect::from_rect(b, 3.5);
                    if *done {
                        p.fill(shape, t.accent).draw();
                        let at = |x: f64, y: f64| Point::new(b.x0 + side * x, b.y0 + side * y);
                        let mut tick = BezPath::new();
                        tick.move_to(at(0.24, 0.52));
                        tick.line_to(at(0.43, 0.71));
                        tick.line_to(at(0.77, 0.32));
                        p.stroke(tick, &Stroke::new(1.8), t.on_accent).draw();
                    } else {
                        p.stroke(shape, &Stroke::new(1.4), t.text_muted).draw();
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "testing"))]
mod tests {
    use deltaui_reactive::Signal;

    use crate::testing::Harness;

    /// What an on-screen keyboard does: it changes the text around the caret itself.
    #[test]
    fn an_on_screen_keyboard_keeps_tables_whole() {
        const TEXT: &str = "| a | b |\n|---|---|\n| c | d |\n\nbelow";
        let value = Signal::new(TEXT.to_owned());
        let handle = super::MarkdownHandle::new();
        let inner = handle.clone();
        let mut h = Harness::with_size(400, 300, move || {
            crate::widgets::markdown_editor(value)
                .handle(&inner)
                .style(|s| s.fill_width().height(300.0))
        });
        let id = h.inputs()[0];
        h.focus(id);
        h.pump();
        let (_, bridge) = crate::input::text_bridge(id).expect("a field");
        let key = |h: &mut Harness, at: usize, range: std::ops::Range<usize>, new: &str| {
            handle.select(at..at);
            h.pump();
            let caret = range.start + new.len();
            (bridge.edit)(range, new, (caret, caret));
            h.pump();
        };
        // Backspace at the start of the second cell, and of the text below.
        let d = TEXT.find('d').unwrap();
        key(&mut h, d, d - 1..d, "");
        assert_eq!(value.get_untracked(), TEXT);
        let below = TEXT.find("below").unwrap();
        key(&mut h, below, below - 1..below, "");
        assert_eq!(value.get_untracked(), TEXT);
        // A pipe: the caret is behind it, not between it and its backslash.
        key(&mut h, d + 1, d + 1..d + 1, "|");
        assert_eq!(value.get_untracked(), TEXT.replace('d', "d\\|"));
        assert_eq!(handle.selection(), d + 3..d + 3);
    }

    #[test]
    fn an_on_screen_keyboards_enter_is_the_key() {
        let value = Signal::new(String::new());
        let handle = super::MarkdownHandle::new();
        let inner = handle.clone();
        let mut h = Harness::with_size(400, 300, move || {
            crate::widgets::markdown_editor(value)
                .handle(&inner)
                .style(|s| s.fill_width().height(300.0))
        });
        let id = h.inputs()[0];
        h.focus(id);
        h.pump();
        let (_, bridge) = crate::input::text_bridge(id).expect("a field");
        // The keyboard reports the whole text with a line break where its caret was.
        let mut enter = |text: &str, at: usize| {
            value.set(text.to_owned());
            h.pump();
            handle.select(at..at);
            h.pump();
            let new = format!("{}\n{}", &text[..at], &text[at..]);
            let caret = u32::try_from(at + 1).unwrap();
            crate::input::mirror_input(id, &new, (caret, caret));
            h.pump();
            value.get_untracked()
        };
        assert_eq!(enter("- a\nb", 3), "- a\n- \nb");
        let table = "| a |\n|---|\n| c |";
        assert_eq!(enter(table, table.len() - 2), format!("{table}\n|  |"));
        // Out of the empty last row.
        let with_row = format!("{table}\n|  |");
        assert_eq!(enter(&with_row, with_row.len() - 2), format!("{table}\n\n"));
        assert_eq!(enter("plain", 5), "plain\n");
        // A word it corrected with the same report.
        value.set("- teh".into());
        h.pump();
        handle.select(5..5);
        h.pump();
        (bridge.edit)(2..5, "the\n", (6, 6));
        assert_eq!(value.get_untracked(), "- the\n- ");
    }
}
