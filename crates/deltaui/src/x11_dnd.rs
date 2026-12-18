//! XDND source for X11. Winit owns the implicit button grab and the inbound
//! drop handler. A separate, short-lived X connection owns XdndSelection and
//! receives replies on an unmapped window, without consuming winit's events.
//! <https://www.freedesktop.org/wiki/Specifications/XDND/>

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::keyboard::{Key, NamedKey};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{CursorIcon, Window, WindowId};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::{Event, xproto::*};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{CURRENT_TIME, NONE};

use crate::drag_out::{DragData, EndHandler};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Point = (i16, i16);

enum Input {
    Motion(Point),
    Release,
    Cancel,
}

#[derive(Debug)]
pub(crate) enum Feedback {
    Accept(bool),
    Finished(bool),
}

pub(crate) struct Drag {
    pub id: WindowId,
    pub worker: std::thread::ThreadId,
    pub cursor: Option<CursorIcon>,
    tx: Sender<Input>,
    end: Option<EndHandler>,
}

impl Drag {
    pub fn start(
        window: &Window,
        position: kurbo::Point,
        data: DragData,
        send: impl Fn(Feedback) + Send + 'static,
    ) -> Option<Self> {
        let origin = match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Xlib(h) => h.window as u32,
            RawWindowHandle::Xcb(h) => h.window.get(),
            _ => return None,
        };
        let (tx, rx) = mpsc::channel();
        let scale = window.scale_factor();
        tx.send(Input::Motion((
            (position.x * scale).round() as i16,
            (position.y * scale).round() as i16,
        )))
        .ok()?;
        let worker = std::thread::Builder::new()
            .name("deltaui-xdnd".into())
            .spawn(move || {
                let result = Source::new(origin, data).and_then(|source| source.run(rx, &send));
                send(Feedback::Finished(result.unwrap_or(false)));
            })
            .ok()?;
        Some(Self {
            id: window.id(),
            worker: worker.thread().id(),
            cursor: Some(CursorIcon::NoDrop),
            tx,
            end: crate::drag_out::take_end(),
        })
    }

    pub fn set_accepted(&mut self, accepted: bool) {
        if self.cursor.is_some() {
            self.cursor = Some(if accepted {
                CursorIcon::Copy
            } else {
                CursorIcon::NoDrop
            });
        }
    }

    pub fn finish(self, success: bool) {
        if let Some(end) = self.end {
            deltaui_reactive::batch(|| end(success));
        }
    }

    /// Keep delivering button-up to the original widget so its gesture ends.
    /// Escape belongs to the drag, not to the app's shortcuts.
    pub fn input(&mut self, event: &WindowEvent) -> bool {
        if self.cursor.is_none() {
            return false;
        }
        let message = match event {
            WindowEvent::CursorMoved { position, .. } => {
                Input::Motion((position.x as i16, position.y as i16))
            }
            WindowEvent::Touch(touch) => {
                use winit::event::TouchPhase;
                let point = (touch.location.x as i16, touch.location.y as i16);
                match touch.phase {
                    TouchPhase::Moved => Input::Motion(point),
                    TouchPhase::Ended => {
                        let _ = self.tx.send(Input::Motion(point));
                        Input::Release
                    }
                    TouchPhase::Started | TouchPhase::Cancelled => Input::Cancel,
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => Input::Release,
            WindowEvent::KeyboardInput { event, .. }
                if event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                Input::Cancel
            }
            WindowEvent::Focused(false) | WindowEvent::Destroyed => Input::Cancel,
            _ => return false,
        };
        if !matches!(message, Input::Motion(_)) {
            self.cursor = None;
        }
        let _ = self.tx.send(message);
        matches!(event, WindowEvent::KeyboardInput { .. })
    }
}

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndAware, XdndProxy, XdndEnter, XdndLeave, XdndPosition, XdndStatus,
        XdndDrop, XdndFinished, XdndSelection, XdndTypeList, XdndActionList,
        XdndActionCopy, XdndActionPrivate, TARGETS, TIMESTAMP, UTF8_STRING,
        uri: b"text/uri-list", utf8: b"text/plain;charset=utf-8", plain: b"text/plain",
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    window: u32,
    receiver: u32,
    version: u32,
}

struct Source {
    conn: RustConnection,
    a: Atoms,
    root: u32,
    origin: u32,
    owner: u32,
    since: Timestamp,
    types: Vec<Atom>,
    files: Option<String>,
    text: Option<String>,
}

impl Source {
    fn new(origin: u32, data: DragData) -> Result<Self> {
        let (conn, _) = x11rb::connect(None)?;
        let a = Atoms::new(&conn)?.reply()?;
        let root = conn.get_geometry(origin)?.reply()?.root;
        let owner = conn.generate_id()?;
        conn.create_window(
            0,
            owner,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?
        .check()?;

        let files = crate::dnd_paths::uri_list(&data.materialize());
        let text = data.text;
        let mut types = Vec::new();
        if files.is_some() {
            types.push(a.uri);
        }
        if text.is_some() {
            types.extend([a.UTF8_STRING, a.utf8, a.plain]);
        }
        if types.is_empty() {
            return Err("empty XDND offer".into());
        }
        // We send one XChangeProperty per payload. Fail before offering it
        // if it would require an incremental (INCR) transfer.
        let limit = conn.maximum_request_bytes().saturating_sub(32);
        if files.iter().chain(&text).any(|s| s.len() > limit) {
            return Err("XDND payload exceeds X server request limit".into());
        }
        // Obtain an X server timestamp, not a local wall-clock timestamp.
        conn.change_property32(
            PropMode::REPLACE,
            owner,
            a.XdndActionList,
            AtomEnum::ATOM,
            &[a.XdndActionCopy],
        )?
        .check()?;
        let Event::PropertyNotify(event) = conn.wait_for_event()? else {
            return Err("no XDND selection timestamp".into());
        };
        let since = event.time;
        conn.change_property32(
            PropMode::REPLACE,
            owner,
            a.XdndTypeList,
            AtomEnum::ATOM,
            &types,
        )?;
        conn.set_selection_owner(owner, a.XdndSelection, since)?;
        if conn.get_selection_owner(a.XdndSelection)?.reply()?.owner != owner {
            return Err("could not own XdndSelection".into());
        }
        Ok(Self {
            conn,
            a,
            root,
            origin,
            owner,
            since,
            types,
            files,
            text,
        })
    }

    fn property(&self, window: u32, key: Atom, kind: AtomEnum) -> Option<u32> {
        let reply = self
            .conn
            .get_property(false, window, key, kind, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        reply.value32()?.next()
    }

    /// Descend through window-manager frames at the actual event coordinates.
    /// Never re-query a pointer that might have moved since button release.
    fn locate(&self, (x, y): Point) -> Result<(Option<Target>, Point)> {
        let p = self
            .conn
            .translate_coordinates(self.origin, self.root, x, y)?
            .reply()?;
        let point = (p.dst_x, p.dst_y);
        let mut window = p.child;
        for _ in 0..64 {
            if window == self.origin {
                break;
            }
            let at_root = window == NONE;
            if at_root {
                window = self.root;
            }
            let proxy = |id| self.property(id, self.a.XdndProxy, AtomEnum::WINDOW);
            let receiver = proxy(window)
                .filter(|&id| id != NONE && proxy(id) == Some(id))
                .unwrap_or(window);
            if let Some(version) = self.property(receiver, self.a.XdndAware, AtomEnum::ATOM)
                && version >= 3
            {
                return Ok((
                    Some(Target {
                        window,
                        receiver,
                        version: version.min(5),
                    }),
                    point,
                ));
            }
            if at_root {
                break;
            }
            let child = self
                .conn
                .translate_coordinates(self.root, window, point.0, point.1)?
                .reply()?
                .child;
            if child == NONE {
                break;
            }
            window = child;
        }
        Ok((None, point))
    }

    fn message(&self, target: Target, kind: Atom, fields: [u32; 4]) -> Result<()> {
        let [b, c, d, e] = fields;
        let event = ClientMessageEvent::new(32, target.window, kind, [self.owner, b, c, d, e]);
        self.conn
            .send_event(false, target.receiver, EventMask::NO_EVENT, event)?;
        self.conn.flush()?;
        Ok(())
    }

    fn enter(&self, t: Target) -> Result<()> {
        let mut fields = [0; 4];
        fields[0] = t.version << 24 | u32::from(self.types.len() > 3);
        for (field, atom) in fields[1..].iter_mut().zip(&self.types) {
            *field = *atom;
        }
        self.message(t, self.a.XdndEnter, fields)
    }

    fn selection(&self, r: SelectionRequestEvent) -> Result<()> {
        if r.owner != self.owner || r.selection != self.a.XdndSelection {
            return Ok(());
        }
        let prop = if r.property == NONE {
            r.target
        } else {
            r.property
        };
        let a = &self.a;
        let ok = if r.time != CURRENT_TIME && (r.time.wrapping_sub(self.since) as i32) < 0 {
            false
        } else if r.target == a.TARGETS {
            let mut types = self.types.clone();
            types.extend([a.TARGETS, a.TIMESTAMP]);
            self.conn
                .change_property32(PropMode::REPLACE, r.requestor, prop, AtomEnum::ATOM, &types)?
                .check()
                .is_ok()
        } else if r.target == a.TIMESTAMP {
            self.conn
                .change_property32(
                    PropMode::REPLACE,
                    r.requestor,
                    prop,
                    AtomEnum::INTEGER,
                    &[self.since],
                )?
                .check()
                .is_ok()
        } else if self.types.contains(&r.target) {
            let bytes = if r.target == a.uri {
                &self.files
            } else {
                &self.text
            };
            let bytes = bytes.as_deref().unwrap_or_default().as_bytes();
            self.conn
                .change_property8(PropMode::REPLACE, r.requestor, prop, r.target, bytes)?
                .check()
                .is_ok()
        } else {
            false
        };
        let notify = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: r.time,
            requestor: r.requestor,
            selection: r.selection,
            target: r.target,
            property: if ok { prop } else { NONE },
        };
        self.conn
            .send_event(false, r.requestor, EventMask::NO_EVENT, notify)?;
        self.conn.flush()?;
        Ok(())
    }
}

struct Hover {
    target: Target,
    sent: Option<Point>,
    point: Point,
    waiting: bool,
    accepted: bool,
}

impl Source {
    fn leave(&self, hover: Option<Hover>) {
        if let Some(h) = hover {
            let _ = self.message(h.target, self.a.XdndLeave, [0; 4]);
        }
    }

    fn accepts(&self, action: Atom) -> bool {
        action == self.a.XdndActionCopy || action == self.a.XdndActionPrivate
    }

    fn run(self, rx: Receiver<Input>, send: &impl Fn(Feedback)) -> Result<bool> {
        let a = &self.a;
        let mut hover: Option<Hover> = None;
        let mut position = (0, 0);
        let mut pending = false;
        let mut released = false;
        let mut dropped = false;
        let mut deadline = None;
        let mut time = self.since;
        loop {
            // Keep at most one XdndPosition outstanding per target. Replies
            // from an earlier target must not authorize the current drop.
            while let Some(event) = self.conn.poll_for_event()? {
                match event {
                    Event::SelectionClear(_) | Event::Error(_) => return Ok(false),
                    Event::SelectionRequest(request) => self.selection(request)?,
                    Event::PropertyNotify(p) if p.window == self.owner => time = p.time,
                    Event::ClientMessage(m) if m.window == self.owner && m.format == 32 => {
                        let Some(h) = &mut hover else { continue };
                        let fields = m.data.as_data32();
                        if fields[0] != h.target.window {
                            continue;
                        }
                        if !dropped && h.waiting && m.type_ == a.XdndStatus {
                            h.waiting = false;
                            let accepted = fields[1] & 1 != 0 && self.accepts(fields[4]);
                            if h.accepted != accepted {
                                h.accepted = accepted;
                                send(Feedback::Accept(accepted));
                            }
                        } else if dropped && m.type_ == a.XdndFinished {
                            return Ok(h.target.version < 5
                                || (fields[1] & 1 != 0 && self.accepts(fields[2])));
                        }
                    }
                    _ => {}
                }
            }

            if deadline.is_some_and(|end| Instant::now() >= end) {
                if !dropped {
                    self.leave(hover);
                }
                return Ok(false);
            }
            if pending {
                let (target, point) = self.locate(position)?;
                if hover.as_ref().map(|h| h.target) != target {
                    self.leave(hover.take());
                    send(Feedback::Accept(false));
                    if let Some(t) = target {
                        self.enter(t)?;
                        hover = Some(Hover {
                            target: t,
                            sent: None,
                            point,
                            waiting: false,
                            accepted: false,
                        });
                    }
                }
                pending = false;
                if let Some(h) = &mut hover {
                    h.point = point;
                }
            }
            if let Some(h) = &mut hover
                && !h.waiting
                && h.sent != Some(h.point)
            {
                let (x, y) = h.point;
                let packed = ((x as u16 as u32) << 16) | y as u16 as u32;
                self.message(
                    h.target,
                    a.XdndPosition,
                    [0, packed, time, a.XdndActionCopy],
                )?;
                h.sent = Some(h.point);
                h.waiting = true;
            }
            if released && !dropped {
                let Some(h) = &hover else { return Ok(false) };
                if !h.waiting {
                    if !h.accepted {
                        self.leave(hover);
                        return Ok(false);
                    }
                    self.message(h.target, a.XdndDrop, [0, time, 0, 0])?;
                    dropped = true;
                    deadline = Some(Instant::now() + Duration::from_secs(8));
                }
            }

            // Sleep between X replies, waking immediately for pointer input.
            let first = match rx.recv_timeout(Duration::from_millis(8)) {
                Ok(input) => input,
                Err(RecvTimeoutError::Disconnected) => return Ok(false),
                Err(RecvTimeoutError::Timeout) => continue,
            };
            for input in std::iter::once(first).chain(rx.try_iter()) {
                match input {
                    Input::Cancel => {
                        self.leave(hover);
                        return Ok(false);
                    }
                    Input::Motion(p) => {
                        position = p;
                        pending = true;
                    }
                    Input::Release => {
                        released = true;
                        deadline = Some(Instant::now() + Duration::from_millis(1500));
                        // Refresh the server timestamp and validate the window
                        // beneath the last motion before committing the drop.
                        self.conn
                            .change_property32(
                                PropMode::REPLACE,
                                self.owner,
                                a.XdndActionList,
                                AtomEnum::ATOM,
                                &[a.XdndActionCopy],
                            )?
                            .check()?;
                        pending = true;
                    }
                }
            }
        }
    }
}
