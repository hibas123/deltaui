//! File drops on Wayland.
//!
//! winit doesn't implement Wayland drag and drop. We attach to winit's own Wayland
//! connection (libwayland, shared `wl_display`), create a `wl_data_device` on a separate
//! event queue, and accept `text/uri-list` offers on our windows' surfaces.

use std::collections::HashMap;
use std::io::Read;
use std::os::fd::AsFd;
use std::path::PathBuf;

use masonry_winit::winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use masonry_winit::winit::window::Window;
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, event_created_child};

use crate::files::DroppedFile;
use crate::window::WindowKey;

const URI_LIST: &str = "text/uri-list";

/// Hover changes found while dispatching (drops are delivered asynchronously).
pub(crate) enum DndEvent {
    Hover(WindowKey, bool),
}

pub(crate) struct WaylandDnd {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
    _device: WlDataDevice,
}

struct State {
    conn: Connection,
    surfaces: HashMap<ObjectId, WindowKey>,
    /// Mime types announced per offer.
    mimes: HashMap<ObjectId, Vec<String>>,
    /// The offer currently hovering one of our windows.
    current: Option<(WlDataOffer, WindowKey)>,
    events: Vec<DndEvent>,
    dispatcher: nativegui_reactive::UiDispatcher,
}

impl WaylandDnd {
    /// Attaches to the Wayland connection of `window`. `None` when not running on Wayland.
    pub(crate) fn new(window: &Window) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) = window.display_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the display belongs to winit and outlives the event loop (and us).
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<State>(&conn).ok()?;
        let qh = queue.handle();
        let manager: WlDataDeviceManager = globals.bind(&qh, 1..=3, ()).ok()?;
        let seat: WlSeat = globals.bind(&qh, 1..=1, ()).ok()?;
        let device = manager.get_data_device(&seat, &qh, ());
        let state = State {
            conn: conn.clone(),
            surfaces: HashMap::new(),
            mimes: HashMap::new(),
            current: None,
            events: Vec::new(),
            dispatcher: nativegui_reactive::UiDispatcher::current(),
        };
        let _ = conn.flush();
        Some(Self {
            conn,
            queue,
            state,
            _device: device,
        })
    }

    /// Accept drops on `window`'s surface for window `key`.
    pub(crate) fn add_window(&mut self, window: &Window, key: WindowKey) {
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Wayland(handle) = handle.as_raw() else {
            return;
        };
        // SAFETY: the pointer is a live wl_surface owned by winit.
        let id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), handle.surface.as_ptr().cast()) };
        if let Ok(id) = id {
            self.state.surfaces.insert(id, key);
        }
    }

    pub(crate) fn forget_windows(&mut self) {
        self.state.surfaces.clear();
    }

    /// Handles queued Wayland events (winit reads the socket; we dispatch our queue).
    pub(crate) fn poll(&mut self) -> Vec<DndEvent> {
        let _ = self.queue.dispatch_pending(&mut self.state);
        let _ = self.conn.flush();
        std::mem::take(&mut self.state.events)
    }
}

/// Parses a `text/uri-list` into local paths.
fn parse_uri_list(list: &str) -> Vec<PathBuf> {
    list.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|uri| uri.strip_prefix("file://"))
        // `file://host/path`: drop the (usually empty or localhost) host part.
        .map(|rest| rest.find('/').map_or(rest, |i| &rest[i..]))
        .map(|path| PathBuf::from(percent_decode(path)))
        .collect()
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl State {
    fn finish_drop(&mut self) {
        let Some((offer, key)) = self.current.take() else {
            return;
        };
        self.events.push(DndEvent::Hover(key, false));
        self.mimes.remove(&offer.id());
        let Ok((mut reader, writer)) = std::io::pipe() else {
            offer.destroy();
            return;
        };
        offer.receive(URI_LIST.into(), writer.as_fd());
        drop(writer);
        let _ = self.conn.flush();
        // The source writes the data asynchronously; read it off the UI thread.
        let (conn, dispatcher) = (self.conn.clone(), self.dispatcher.clone());
        std::thread::spawn(move || {
            let mut list = String::new();
            let _ = reader.read_to_string(&mut list);
            if offer.version() >= 3 {
                offer.finish();
            }
            offer.destroy();
            let _ = conn.flush();
            let paths = parse_uri_list(&list);
            dispatcher.dispatch(move || {
                let files = paths.into_iter().map(DroppedFile::from_path).collect();
                crate::files::deliver(key, files);
            });
        });
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: <WlSeat as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlDataDeviceManager, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlDataDeviceManager,
        _: <WlDataDeviceManager as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(
        state: &mut Self,
        offer: &WlDataOffer,
        event: wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event {
            state.mimes.entry(offer.id()).or_default().push(mime_type);
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::DataOffer { id } => {
                state.mimes.insert(id.id(), Vec::new());
            }
            wl_data_device::Event::Enter {
                serial,
                surface,
                id,
                ..
            } => {
                let Some(offer) = id else { return };
                let key = state.surfaces.get(&surface.id()).copied();
                let has_files = state
                    .mimes
                    .get(&offer.id())
                    .is_some_and(|m| m.iter().any(|m| m == URI_LIST));
                match key {
                    Some(key) if has_files => {
                        offer.accept(serial, Some(URI_LIST.into()));
                        if offer.version() >= 3 {
                            offer.set_actions(DndAction::Copy, DndAction::Copy);
                        }
                        state.events.push(DndEvent::Hover(key, true));
                        state.current = Some((offer, key));
                    }
                    _ => offer.accept(serial, None),
                }
            }
            wl_data_device::Event::Leave => {
                if let Some((offer, key)) = state.current.take() {
                    state.events.push(DndEvent::Hover(key, false));
                    state.mimes.remove(&offer.id());
                    offer.destroy();
                }
            }
            wl_data_device::Event::Drop => state.finish_drop(),
            wl_data_device::Event::Selection { id } => {
                // Clipboard offers: not ours to handle.
                if let Some(offer) = id
                    && state.current.as_ref().is_none_or(|(o, _)| *o != offer)
                {
                    state.mimes.remove(&offer.id());
                    offer.destroy();
                }
            }
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_uri_lists() {
        let list = "# comment\r\nfile:///home/ada/My%20Notes.txt\r\nfile://localhost/tmp/a%C3%A4.png\r\nhttps://example.com/x\r\n";
        assert_eq!(
            parse_uri_list(list),
            [
                PathBuf::from("/home/ada/My Notes.txt"),
                PathBuf::from("/tmp/aä.png")
            ]
        );
    }
}
