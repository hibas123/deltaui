//! Specialized text fields: password and search.

use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use deltaui_reactive::Signal;
use masonry::accesskit::{Node, Role};
use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{
    AccessCtx, AccessEvent, ChildrenIds, EventCtx, Ime, LayoutCtx, MeasureCtx, NewWidget, PaintCtx,
    PointerEvent, PointerType, PropertiesMut, PropertiesRef, RegisterCtx, TextEvent, Update,
    UpdateCtx, Widget, WidgetMut, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Axis, Circle, Point, Rect, Size};
use masonry::layout::{LayoutSize, LenReq, Length, SizeDef, UnitPoint};
use masonry::properties::{CaretColor, ContentColor, PlaceholderColor, SelectionColor};
use masonry::widgets::{HandleEnd, Label, TouchSelection};

use crate::bridge;
use crate::theme::theme;
use crate::view::{Element, View, ViewExt};
use crate::widgets::{Icon, button, icon_dynamic, place, zstack};

// --- MARK: Password widget

/// Distance between the dots, and their radius.
const ADVANCE: f64 = 10.0;
const DOT: f64 = 3.2;
/// How long a finger rests before it selects everything, and how far it may move meanwhile.
const LONG_PRESS_NS: u64 = 500_000_000;
const TOUCH_SLOP: f64 = 8.0;

/// Emitted by [`PasswordWidget`].
#[derive(Debug, Clone, PartialEq)]
pub enum PasswordAction {
    /// The password changed.
    Changed(String),
    /// Enter was pressed.
    Submitted,
    /// Where the handles and the toolbar of the touch selection belong (window coordinates), or
    /// `None` to hide them.
    TouchSelection(Option<TouchSelection>),
    /// The field gained or lost keyboard focus.
    FocusChanged(bool),
}

/// The widget behind [`password_input`] while the password is hidden. It keeps the
/// password itself and draws a dot per character, so the masking doesn't depend on fonts
/// or on the text engine. Copying and cutting are disabled, as in browsers.
pub struct PasswordWidget {
    text: Vec<char>,
    caret: usize,
    /// The other end of the selection (`== caret`: no selection).
    anchor: usize,
    placeholder: WidgetPod<Label>,
    placeholder_text: String,
    /// Whether the label currently shows the placeholder (else an invisible stand-in that
    /// keeps the line height).
    placeholder_shown: bool,
    placeholder_color: Option<masonry::peniko::Color>,
    scroll: f64,
    dragging: bool,
    /// A finger that may become a long press: where it went down, how long, whether it moved.
    touch_press: Option<(Point, u64, bool)>,
    /// The touch selection UI (handle, toolbar) is shown.
    touch_ui: bool,
    touch_menu: bool,
    touch_sent: Option<TouchSelection>,
    /// The end of the selection that stays while the other is dragged; whether the handle
    /// being dragged is the caret's.
    fixed_end: usize,
    drag_caret: bool,
}

/// Keeps the placeholder label's height while hiding it.
const INVISIBLE: &str = "\u{200B}";

impl PasswordWidget {
    fn new(text: &str, placeholder: &str) -> Self {
        let text: Vec<char> = text.chars().collect();
        let shown = text.is_empty();
        Self {
            caret: text.len(),
            anchor: text.len(),
            placeholder: WidgetPod::new(Label::new(if shown && !placeholder.is_empty() {
                placeholder
            } else {
                INVISIBLE
            })),
            placeholder_text: placeholder.to_owned(),
            placeholder_shown: shown,
            placeholder_color: None,
            text,
            scroll: 0.0,
            dragging: false,
            touch_press: None,
            touch_ui: false,
            touch_menu: false,
            touch_sent: None,
            fixed_end: 0,
            drag_caret: false,
        }
    }

    /// The label text for the current state, if it has to change.
    fn placeholder_update(&mut self) -> Option<String> {
        let show = self.text.is_empty();
        if show == self.placeholder_shown {
            return None;
        }
        self.placeholder_shown = show;
        Some(if show && !self.placeholder_text.is_empty() {
            self.placeholder_text.clone()
        } else {
            INVISIBLE.to_owned()
        })
    }

    /// Replaces the password (from outside); the caret moves to the end.
    pub fn set_text(this: &mut WidgetMut<'_, Self>, text: &str) {
        let chars: Vec<char> = text.chars().collect();
        if this.widget.text != chars {
            this.widget.caret = chars.len();
            this.widget.anchor = chars.len();
            this.widget.text = chars;
            if let Some(label) = this.widget.placeholder_update() {
                this.ctx
                    .mutate_child_later(&mut this.widget.placeholder, move |mut l| {
                        Label::set_text(&mut l, label)
                    });
            }
            this.ctx.request_layout();
            this.ctx.request_accessibility_update();
        }
    }

    fn selection(&self) -> std::ops::Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    fn replace_selection(&mut self, insert: &[char]) {
        let range = self.selection();
        self.text.splice(range.clone(), insert.iter().copied());
        self.caret = range.start + insert.len();
        self.anchor = self.caret;
    }

    fn move_caret(&mut self, to: usize, extend: bool) {
        self.caret = to.min(self.text.len());
        if !extend {
            self.anchor = self.caret;
        }
    }

    fn index_at(&self, x: f64, content_x0: f64) -> usize {
        let index = ((x - content_x0 + self.scroll) / ADVANCE).round().max(0.0) as usize;
        index.min(self.text.len())
    }

    fn changed(&mut self, ctx: &mut EventCtx<'_>) {
        if let Some(label) = self.placeholder_update() {
            ctx.mutate_child_later(&mut self.placeholder, move |mut l| {
                Label::set_text(&mut l, label)
            });
        }
        let text = self.text.iter().collect();
        ctx.submit_action::<PasswordAction>(PasswordAction::Changed(text));
        ctx.request_layout();
        ctx.request_accessibility_update();
        // Typing hides the touch selection UI.
        self.touch_ui = false;
        let (to_window, bounds) = (ctx.window_transform(), ctx.content_box());
        self.sync_touch(to_window, bounds, |a| {
            ctx.submit_action::<PasswordAction>(a)
        });
    }

    /// Where the touch selection UI belongs (window coordinates); `None` while hidden.
    fn touch_state(&self, to_window: Affine, bounds: Rect) -> Option<TouchSelection> {
        if !self.touch_ui {
            return None;
        }
        let selection = self.selection();
        let x = |i: usize| bounds.x0 - self.scroll + i as f64 * ADVANCE;
        let y = bounds.center().y + bounds.height() * 0.4;
        Some(TouchSelection {
            start: to_window * Point::new(x(selection.start), y),
            end: to_window * Point::new(x(selection.end), y),
            line_height: bounds.height() * 0.8,
            collapsed: selection.is_empty(),
            menu: self.touch_menu,
        })
    }

    /// Reports changes of the touch selection UI to the host.
    fn sync_touch(
        &mut self,
        to_window: Affine,
        bounds: Rect,
        mut submit: impl FnMut(PasswordAction),
    ) {
        let state = self.touch_state(to_window, bounds);
        if state != self.touch_sent {
            self.touch_sent = state.clone();
            submit(PasswordAction::TouchSelection(state));
        }
    }

    /// Starts dragging an end of the selection (the other one stays).
    pub fn touch_begin_drag(this: &mut WidgetMut<'_, Self>, end: HandleEnd) {
        let range = this.widget.selection();
        this.widget.drag_caret = range.is_empty();
        this.widget.fixed_end = match end {
            HandleEnd::Start => range.end,
            HandleEnd::End => range.start,
        };
    }

    /// Moves the dragged end to `point` (window coordinates).
    pub fn touch_drag(this: &mut WidgetMut<'_, Self>, point: Point) {
        let local = this.ctx.window_transform().inverse() * point;
        let x0 = this.ctx.content_box().x0;
        let index = this.widget.index_at(local.x, x0);
        if this.widget.drag_caret {
            this.widget.caret = index;
            this.widget.anchor = index;
        } else {
            this.widget.anchor = this.widget.fixed_end;
            this.widget.caret = index;
        }
        this.ctx.request_paint_only();
        this.ctx.request_layout();
    }

    /// Selects everything.
    pub fn touch_select_all(this: &mut WidgetMut<'_, Self>) {
        this.widget.anchor = 0;
        this.widget.caret = this.widget.text.len();
        this.widget.touch_ui = true;
        this.widget.touch_menu = true;
        this.ctx.request_paint_only();
        this.ctx.request_anim_frame();
    }

    /// Shows or hides the toolbar (a tap on the caret's handle).
    pub fn touch_toggle_menu(this: &mut WidgetMut<'_, Self>) {
        this.widget.touch_menu = !this.widget.touch_menu;
        this.ctx.request_anim_frame();
    }

    /// Replaces the selection with `text` (paste).
    pub fn touch_paste(this: &mut WidgetMut<'_, Self>, text: &str) {
        let chars: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
        this.widget.replace_selection(&chars);
        this.widget.touch_ui = false;
        if let Some(label) = this.widget.placeholder_update() {
            this.ctx
                .mutate_child_later(&mut this.widget.placeholder, move |mut l| {
                    Label::set_text(&mut l, label)
                });
        }
        let text = this.widget.text.iter().collect();
        this.ctx
            .submit_action::<PasswordAction>(PasswordAction::Changed(text));
        this.ctx.request_layout();
        this.ctx.request_accessibility_update();
        this.ctx.request_anim_frame();
    }
}

impl Widget for PasswordWidget {
    type Action = PasswordAction;

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        let x0 = ctx.content_box().x0;
        match event {
            PointerEvent::Down(e) => {
                ctx.request_focus();
                ctx.capture_pointer();
                let touch = e.pointer.pointer_type == PointerType::Touch;
                let at = ctx.local_position(e.state.position);
                self.touch_ui = false;
                self.touch_press = None;
                if e.state.count >= 2 {
                    self.anchor = 0;
                    self.caret = self.text.len();
                    if touch {
                        self.touch_ui = true;
                        self.touch_menu = true;
                    }
                } else {
                    let index = self.index_at(at.x, x0);
                    self.move_caret(index, e.state.modifiers.shift());
                    if touch {
                        // Dragging a finger doesn't select; a long press selects everything.
                        self.touch_press = Some((at, 0, false));
                        ctx.request_anim_frame();
                    } else {
                        self.dragging = true;
                    }
                }
                ctx.request_paint_only();
            }
            PointerEvent::Move(e) if self.dragging => {
                let x = ctx.local_position(e.current.position).x;
                let index = self.index_at(x, x0);
                self.move_caret(index, true);
                ctx.request_paint_only();
            }
            PointerEvent::Move(e) if e.pointer.pointer_type == PointerType::Touch => {
                let at = ctx.local_position(e.current.position);
                if let Some(press) = &mut self.touch_press
                    && (at - press.0).hypot() > TOUCH_SLOP
                {
                    press.2 = true;
                }
            }
            PointerEvent::Up(e) => {
                self.dragging = false;
                if e.pointer.pointer_type == PointerType::Touch
                    && let Some((_, elapsed, moved)) = self.touch_press.take()
                    && !moved
                    && elapsed < LONG_PRESS_NS
                {
                    // A tap: the caret's handle.
                    self.touch_ui = true;
                    self.touch_menu = false;
                    ctx.request_anim_frame();
                }
            }
            PointerEvent::Cancel(_) => {
                self.dragging = false;
                self.touch_press = None;
            }
            _ => {}
        }
        let (to_window, bounds) = (ctx.window_transform(), ctx.content_box());
        self.sync_touch(to_window, bounds, |a| {
            ctx.submit_action::<PasswordAction>(a)
        });
    }

    fn on_anim_frame(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, interval: u64) {
        if let Some((_, elapsed, moved)) = &mut self.touch_press {
            if *moved {
                self.touch_press = None;
            } else {
                *elapsed += interval;
                if *elapsed >= LONG_PRESS_NS {
                    // A long press selects everything (a word means nothing in dots).
                    crate::haptics::haptic(crate::haptics::Haptic::LongPress);
                    self.touch_press = None;
                    self.anchor = 0;
                    self.caret = self.text.len();
                    self.touch_ui = true;
                    self.touch_menu = true;
                    ctx.request_paint_only();
                } else {
                    ctx.request_anim_frame();
                }
            }
        }
        if self.touch_ui || self.touch_sent.is_some() {
            let (to_window, bounds) = (ctx.window_transform(), ctx.content_box());
            self.sync_touch(to_window, bounds, |a| {
                ctx.submit_action::<PasswordAction>(a)
            });
            if self.touch_ui {
                ctx.request_anim_frame();
            }
        }
    }

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        match event {
            TextEvent::Keyboard(key) if key.state == KeyState::Down => {
                let m = key.modifiers;
                let action = if cfg!(target_os = "macos") {
                    m.meta()
                } else {
                    m.ctrl()
                };
                let shift = m.shift();
                let len = self.text.len();
                match &key.key {
                    Key::Named(NamedKey::Backspace) => {
                        if self.caret == self.anchor {
                            self.anchor = if action {
                                0
                            } else {
                                self.caret.saturating_sub(1)
                            };
                        }
                        self.replace_selection(&[]);
                        self.changed(ctx);
                    }
                    Key::Named(NamedKey::Delete) => {
                        if self.caret == self.anchor {
                            self.anchor = if action {
                                len
                            } else {
                                (self.caret + 1).min(len)
                            };
                        }
                        self.replace_selection(&[]);
                        self.changed(ctx);
                    }
                    Key::Named(NamedKey::ArrowLeft) => {
                        let to = if action {
                            0
                        } else if !shift && self.caret != self.anchor {
                            self.selection().start
                        } else {
                            self.caret.saturating_sub(1)
                        };
                        self.move_caret(to, shift);
                    }
                    Key::Named(NamedKey::ArrowRight) => {
                        let to = if action {
                            len
                        } else if !shift && self.caret != self.anchor {
                            self.selection().end
                        } else {
                            self.caret + 1
                        };
                        self.move_caret(to, shift);
                    }
                    Key::Named(NamedKey::Home) => self.move_caret(0, shift),
                    Key::Named(NamedKey::End) => self.move_caret(len, shift),
                    Key::Named(NamedKey::Enter) => {
                        ctx.submit_action::<PasswordAction>(PasswordAction::Submitted);
                    }
                    Key::Character(c) if action && c.eq_ignore_ascii_case("a") => {
                        self.anchor = 0;
                        self.caret = len;
                    }
                    // No copying passwords out.
                    Key::Character(c)
                        if action
                            && (c.eq_ignore_ascii_case("c") || c.eq_ignore_ascii_case("x")) => {}
                    Key::Character(c) if !action && !m.alt() => {
                        let chars: Vec<char> = c.chars().filter(|c| !c.is_control()).collect();
                        if chars.is_empty() {
                            return;
                        }
                        self.replace_selection(&chars);
                        self.changed(ctx);
                    }
                    _ => return,
                }
                ctx.set_handled();
                ctx.request_paint_only();
            }
            TextEvent::ClipboardPaste(text) => {
                let chars: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
                self.replace_selection(&chars);
                self.changed(ctx);
                ctx.set_handled();
            }
            TextEvent::Ime(Ime::Commit(text)) => {
                let chars: Vec<char> = text.chars().collect();
                self.replace_selection(&chars);
                self.changed(ctx);
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn on_access_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &AccessEvent,
    ) {
        if event.action == masonry::accesskit::Action::Focus {
            ctx.request_focus();
        }
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, props: &mut PropertiesMut<'_>, event: &Update) {
        if let Update::FocusChanged(focused) = event {
            ctx.request_paint_only();
            ctx.submit_action::<PasswordAction>(PasswordAction::FocusChanged(*focused));
            if !focused && self.touch_ui {
                self.touch_ui = false;
                let (to_window, bounds) = (ctx.window_transform(), ctx.content_box());
                self.sync_touch(to_window, bounds, |a| {
                    ctx.submit_action::<PasswordAction>(a)
                });
            }
        }
        // The placeholder label takes the theme's placeholder color.
        let color = props.get::<PlaceholderColor>(ctx.property_cache()).color;
        if self.placeholder_color != Some(color) {
            self.placeholder_color = Some(color);
            ctx.mutate_child_later(&mut self.placeholder, move |mut l| {
                l.insert_prop(ContentColor::new(color));
            });
        }
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.placeholder);
    }

    fn property_changed(&mut self, ctx: &mut UpdateCtx<'_>, _: TypeId) {
        ctx.request_paint_only();
    }

    fn measure(
        &mut self,
        ctx: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        axis: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        // As tall as a line of text (the placeholder's), 200 px wide unless told otherwise.
        let placeholder = ctx.compute_length(
            &mut self.placeholder,
            len_req.into(),
            LayoutSize::maybe(axis.cross(), cross_length),
            axis,
            cross_length,
        );
        match (axis, len_req) {
            (Axis::Vertical, _) => placeholder.max(Length::px(DOT * 2.0)),
            (Axis::Horizontal, LenReq::FitContent(space)) => space.min(Length::px(200.0)),
            (Axis::Horizontal, _) => Length::px(200.0),
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, size: Size) {
        let placeholder = ctx.compute_size(&mut self.placeholder, SizeDef::fit(size), size.into());
        ctx.run_layout(&mut self.placeholder, placeholder);
        ctx.place_child(
            &mut self.placeholder,
            Point::new(0.0, (size.height - placeholder.height) / 2.0),
        );
        ctx.set_clip_path(size.to_rect());
        // Keep the caret visible.
        let caret_x = self.caret as f64 * ADVANCE;
        if caret_x - self.scroll > size.width - ADVANCE {
            self.scroll = caret_x - size.width + ADVANCE;
        } else if caret_x < self.scroll {
            self.scroll = caret_x;
        }
    }

    fn paint(
        &mut self,
        ctx: &mut PaintCtx<'_>,
        props: &PropertiesRef<'_>,
        painter: &mut Painter<'_>,
    ) {
        let cache = ctx.property_cache();
        let text_color = props.get_inherited::<ContentColor>(cache).color;
        let caret_color = props.get::<CaretColor>(cache).color;
        let selection_color = props.get::<SelectionColor>(cache).color;
        let bounds = ctx.content_box();
        let y = bounds.center().y;
        let start = bounds.x0 - self.scroll;
        let selection = self.selection();
        if !selection.is_empty() {
            let rect = Rect::new(
                start + selection.start as f64 * ADVANCE,
                bounds.y0,
                start + selection.end as f64 * ADVANCE,
                bounds.y1,
            );
            painter.fill(rect, selection_color).draw();
        }
        for i in 0..self.text.len() {
            let center = Point::new(start + (i as f64 + 0.5) * ADVANCE, y);
            painter.fill(Circle::new(center, DOT), text_color).draw();
        }
        if ctx.is_focus_target() {
            let x = (start + self.caret as f64 * ADVANCE).round() + 0.5;
            let height = (bounds.height() * 0.8).max(DOT * 4.0);
            let caret = Rect::new(x - 0.75, y - height / 2.0, x + 0.75, y + height / 2.0);
            painter.fill(caret, caret_color).draw();
        }
    }

    fn accessibility_role(&self) -> Role {
        Role::PasswordInput
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        // Screen readers announce the length, never the text.
        node.set_value(std::iter::repeat_n('•', self.text.len()).collect::<String>());
        node.add_action(masonry::accesskit::Action::Focus);
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.placeholder.id()])
    }
}

// --- MARK: Password view

/// A password field bound to `value`: shows dots, with a button to reveal the text.
///
/// ```ignore
/// ui! {
///     password_input(password, placeholder: "Password", on_submit: log_in)
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// password_input(password).placeholder("Password").on_submit(log_in)
/// ```
pub fn password_input(value: Signal<String>) -> PasswordInputView {
    PasswordInputView {
        value,
        placeholder: None,
        on_submit: None,
        toggle: true,
    }
}

type Submit = Rc<RefCell<Option<Box<dyn FnMut(String)>>>>;

/// A password field; see [`password_input`].
pub struct PasswordInputView {
    value: Signal<String>,
    placeholder: Option<String>,
    on_submit: Option<Box<dyn FnMut(String)>>,
    toggle: bool,
}

impl PasswordInputView {
    /// Hint text shown while the field is empty.
    pub fn placeholder(mut self, text: impl crate::view::IntoText) -> Self {
        self.placeholder = Some(text.into_text().get());
        self
    }

    /// Called with the password when the user presses Enter.
    pub fn on_submit(mut self, f: impl FnMut(String) + 'static) -> Self {
        self.on_submit = Some(Box::new(f));
        self
    }

    /// Hides the show/hide button (default: shown).
    pub fn without_toggle(mut self) -> Self {
        self.toggle = false;
        self
    }
}

impl View for PasswordInputView {
    fn build(self) -> Element {
        let value = self.value;
        let revealed = Signal::new(false);
        let placeholder = self.placeholder.unwrap_or_default();
        let on_submit: Submit = Rc::new(RefCell::new(self.on_submit));
        // Set when the user toggles: the replacing field takes the focus.
        let focus_next = Rc::new(Cell::new(false));

        let focus_field = focus_next.clone();
        let field = crate::control::dynamic(
            move || revealed.get(),
            move |shown: bool| {
                let element = if shown {
                    let submit = on_submit.clone();
                    let mut input = crate::widgets::text_input(value).on_submit(move |text| {
                        if let Some(f) = submit.borrow_mut().as_mut() {
                            f(text);
                        }
                    });
                    if !placeholder.is_empty() {
                        input = input.placeholder(placeholder.clone());
                    }
                    input.build()
                } else {
                    hidden_field(value, &placeholder, on_submit.clone())
                };
                if focus_field.take() {
                    let id = element.id();
                    bridge::queue_focus(id);
                    if shown {
                        // Continue typing at the end, like in the hidden field.
                        bridge::queue_when_exists(id, move |tree| {
                            tree.edit_widget(
                                id,
                                Box::new(|mut w| {
                                    let mut input = w.downcast::<masonry::widgets::TextInput>();
                                    let mut area =
                                        masonry::widgets::TextInput::text_mut(&mut input);
                                    let end = area.widget.text().to_string().len();
                                    masonry::widgets::TextArea::select_byte_range(
                                        &mut area, end, end,
                                    );
                                }),
                            );
                        });
                    }
                }
                element
                    .style(|s| s.fill_width().padding_each(6.0, 38.0, 6.0, 10.0))
                    .into_any()
            },
        );
        if !self.toggle {
            return field.build();
        }
        let toggle = button(icon_dynamic(move || {
            if revealed.get() {
                Icon::EyeOff
            } else {
                Icon::Eye
            }
        }))
        .on_click(move || {
            focus_next.set(true);
            revealed.update(|r| *r = !*r);
        })
        .style(|s| {
            s.padding(4.0)
                .background(masonry::peniko::Color::TRANSPARENT)
                .border_color(masonry::peniko::Color::TRANSPARENT)
                .color(theme().text_muted)
                .hovered(|s| s.background(theme().control_hover))
        })
        .tooltip(move || {
            if revealed.get() {
                crate::i18n::ui("hide_password").get()
            } else {
                crate::i18n::ui("show_password").get()
            }
        });
        zstack((
            field.style(|s| s.fill_width()),
            place(UnitPoint::RIGHT, toggle).style(|s| s.padding_each(0.0, 4.0, 0.0, 0.0)),
        ))
        .style(|s| s.fill_width())
        .build()
    }
}

/// The masked field, bound to `value`.
fn hidden_field(value: Signal<String>, placeholder: &str, on_submit: Submit) -> Element {
    // What the widget reported last: writing that back would undo edits made since.
    let reported = Rc::new(RefCell::new(value.get_untracked()));
    let widget = NewWidget::new(PasswordWidget::new(&reported.borrow(), placeholder));
    let widget_id = widget.id();
    let reported_bind = reported.clone();
    bridge::bind(
        move || value.get(),
        move |text: String| {
            if *reported_bind.borrow() != text {
                *reported_bind.borrow_mut() = text.clone();
                bridge::queue_edit::<PasswordWidget>(widget_id, move |mut w| {
                    PasswordWidget::set_text(&mut w, &text)
                });
            }
        },
    );
    let touch: Signal<Option<TouchSelection>> = Signal::new(None);
    bridge::on_typed_action::<PasswordAction>(widget_id, move |action| match action {
        PasswordAction::Changed(text) => {
            *reported.borrow_mut() = text.clone();
            value.set_if_changed(text.clone());
        }
        PasswordAction::Submitted => {
            if let Some(f) = on_submit.borrow_mut().as_mut() {
                f(value.get_untracked());
            }
        }
        PasswordAction::TouchSelection(state) => touch.set_if_changed(state.clone()),
        // The keyboard offers no predictions or suggestions for a password.
        PasswordAction::FocusChanged(focused) => crate::ime::set_password(*focused),
    });
    // Handles and a toolbar for touch: a password can be pasted into, not copied out of.
    use crate::widgets::touch_selection::{Ops, attach_ops};
    attach_ops(
        touch,
        Ops {
            begin_drag: Rc::new(move |end| {
                bridge::queue_edit::<PasswordWidget>(widget_id, move |mut w| {
                    PasswordWidget::touch_begin_drag(&mut w, end)
                })
            }),
            drag: Rc::new(move |point| {
                bridge::queue_edit::<PasswordWidget>(widget_id, move |mut w| {
                    PasswordWidget::touch_drag(&mut w, point)
                })
            }),
            toggle_menu: Rc::new(move || {
                bridge::queue_edit::<PasswordWidget>(widget_id, |mut w| {
                    PasswordWidget::touch_toggle_menu(&mut w)
                })
            }),
            select_all: Rc::new(move || {
                bridge::queue_edit::<PasswordWidget>(widget_id, |mut w| {
                    PasswordWidget::touch_select_all(&mut w)
                })
            }),
            copy: None,
            cut: None,
            paste: Some(Rc::new(move |text| {
                bridge::queue_edit::<PasswordWidget>(widget_id, move |mut w| {
                    PasswordWidget::touch_paste(&mut w, &text)
                })
            })),
        },
    );
    Element::new(widget)
}

// --- MARK: Search field

/// A search field bound to `query`: a magnifier, a clear button while there's text, and
/// Escape to clear. [`on_search`](SearchFieldView::on_search) runs after typing pauses.
///
/// ```ignore
/// ui! {
///     search_field(query, placeholder: "Search…", on_search: move |q| run_search(q))
/// }
/// ```
///
/// Without the macro:
///
/// ```ignore
/// search_field(query).placeholder("Search…").on_search(move |q| run_search(q))
/// ```
pub fn search_field(query: Signal<String>) -> SearchFieldView {
    SearchFieldView {
        query,
        placeholder: crate::view::IntoText::into_text(crate::i18n::ui("search")),
        on_search: None,
        delay: std::time::Duration::from_millis(250),
    }
}

/// A search field; see [`search_field`].
pub struct SearchFieldView {
    query: Signal<String>,
    placeholder: crate::view::TextSource,
    on_search: Option<Rc<dyn Fn(String)>>,
    delay: std::time::Duration,
}

impl SearchFieldView {
    /// Hint text (default: "Search").
    pub fn placeholder(mut self, text: impl crate::view::IntoText) -> Self {
        self.placeholder = text.into_text();
        self
    }

    /// Called with the query once typing pauses, and right away on Enter or clearing.
    pub fn on_search(mut self, f: impl Fn(String) + 'static) -> Self {
        self.on_search = Some(Rc::new(f));
        self
    }

    /// How long typing has to pause before [`on_search`](Self::on_search) (default 250 ms).
    pub fn debounce(mut self, delay: std::time::Duration) -> Self {
        self.delay = delay;
        self
    }
}

impl View for SearchFieldView {
    fn build(self) -> Element {
        let query = self.query;
        let on_search = self.on_search;
        // Last query reported, so Enter after the debounce doesn't report twice.
        let reported = Rc::new(RefCell::new(query.get_untracked()));
        let report = {
            let reported = reported.clone();
            let on_search = on_search.clone();
            Rc::new(move |text: String| {
                if *reported.borrow() != text {
                    *reported.borrow_mut() = text.clone();
                    if let Some(f) = &on_search {
                        f(text);
                    }
                }
            })
        };
        if on_search.is_some() {
            let settled = deltaui_reactive::debounced(self.delay, move || query.get());
            let report = report.clone();
            deltaui_reactive::Effect::new(move || {
                let text = settled.get();
                deltaui_reactive::untrack(|| report(text));
            });
        }
        let (submit, clear) = (report.clone(), report);
        let input = crate::widgets::text_input(query)
            .placeholder(self.placeholder)
            .on_submit(move |text| submit(text))
            .on_cancel(move || {
                query.set(String::new());
                clear(String::new());
            })
            .style(|s| s.fill_width().padding_each(6.0, 32.0, 6.0, 32.0));
        let clear_button = crate::control::show(
            move || query.with(|q| !q.is_empty()),
            move || {
                button(crate::widgets::icon(Icon::Close))
                    .on_click(move || query.set(String::new()))
                    .style(|s| {
                        s.padding(3.0)
                            .background(masonry::peniko::Color::TRANSPARENT)
                            .border_color(masonry::peniko::Color::TRANSPARENT)
                            .color(theme().text_muted)
                            .hovered(|s| s.background(theme().control_hover))
                    })
                    .label(crate::i18n::ui("clear"))
                    .tooltip(crate::i18n::ui("clear"))
            },
        );
        zstack((
            input,
            place(
                UnitPoint::LEFT,
                crate::widgets::icon(Icon::Search).style(|s| s.color(theme().text_muted)),
            )
            .style(|s| s.padding_each(0.0, 0.0, 0.0, 10.0)),
            place(UnitPoint::RIGHT, clear_button).style(|s| s.padding_each(0.0, 5.0, 0.0, 0.0)),
        ))
        .style(|s| s.fill_width())
        .build()
    }
}
