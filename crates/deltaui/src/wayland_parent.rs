//! XDG portal parents. The desktop host registers live windows on its UI thread and
//! shuts down the private event queue before winit disconnects the display.
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Weak};

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::xdg::foreign::zv2::client::{
    zxdg_imported_v2::{self, ZxdgImportedV2},
    zxdg_importer_v2::ZxdgImporterV2,
};
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use winit::window::{UserAttentionType, Window};

use crate::window::{ParentWindowError as Error, WindowKey};

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

struct Session {
    windows: HashMap<WindowKey, Weak<Window>>,
    importer: Option<Importer>,
    // Drop last. This keeps the borrowed display valid even during unwinding.
    display: OwnedDisplayHandle,
}

pub(crate) fn register(key: WindowKey, window: &Arc<Window>, event_loop: &ActiveEventLoop) {
    SESSION.with_borrow_mut(|slot| {
        let session = slot.get_or_insert_with(|| Session {
            windows: HashMap::new(),
            importer: None,
            display: event_loop.owned_display_handle(),
        });
        session.windows.insert(key, Arc::downgrade(window));
    });
}

pub(crate) fn remove(key: WindowKey) {
    SESSION.with_borrow_mut(|slot| {
        if let Some(session) = slot {
            session.windows.remove(&key);
            if let Some(importer) = &mut session.importer {
                importer.state.parents.remove(&key);
            }
        }
    });
}

pub(crate) fn shutdown() {
    SESSION.take();
}

pub(crate) fn poll() {
    SESSION.with_borrow_mut(|slot| {
        if let Some(importer) = slot.as_mut().and_then(|session| session.importer.as_mut()) {
            let _ = importer.queue.dispatch_pending(&mut importer.state);
        }
    });
}

pub(crate) fn attach(key: WindowKey, handle: &str, modal: bool) -> Result<(), Error> {
    SESSION.with_borrow_mut(|slot| {
        let session = slot.as_mut().ok_or(Error::WindowUnavailable)?;
        let window = session
            .windows
            .get(&key)
            .and_then(Weak::upgrade)
            .ok_or(Error::WindowUnavailable)?;
        let raw = window
            .window_handle()
            .map_err(|_| Error::WindowUnavailable)?;
        let RawWindowHandle::Wayland(raw) = raw.as_raw() else {
            return Err(Error::Unsupported);
        };
        // SAFETY: the window stays alive through both round trips. We borrow its surface
        // only for set_parent_of and never take ownership of it.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), raw.surface.as_ptr().cast()) }
            .map_err(|_| Error::WindowUnavailable)?;
        let importer = match &mut session.importer {
            Some(importer) => importer,
            slot @ None => slot.insert(Importer::new(&session.display)?),
        };
        importer.attach(key, id, handle)?;
        if modal {
            // winit implements this with xdg_activation_v1 on Wayland.
            window.request_user_attention(Some(UserAttentionType::Informational));
        }
        Ok(())
    })
}

struct Importer {
    conn: Connection,
    queue: EventQueue<State>,
    proxy: ZxdgImporterV2,
    state: State,
}

impl Importer {
    fn new(owner: &OwnedDisplayHandle) -> Result<Self, Error> {
        let display = owner
            .display_handle()
            .map_err(|_| Error::WindowUnavailable)?;
        let RawDisplayHandle::Wayland(display) = display.as_raw() else {
            return Err(Error::Unsupported);
        };
        // SAFETY: all windows of the one winit event loop share this display.
        // Session owns the display until after this backend and all its proxies drop.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, queue) =
            registry_queue_init::<State>(&conn).map_err(|_| Error::ConnectionFailed)?;
        let proxy = globals.bind(&queue.handle(), 1..=1, ());
        globals.destroy();
        Ok(Self {
            conn,
            queue,
            proxy: proxy.map_err(|_| Error::ProtocolUnavailable)?,
            state: State::default(),
        })
    }

    fn attach(&mut self, key: WindowKey, id: ObjectId, handle: &str) -> Result<(), Error> {
        let surface = WlSurface::from_id(&self.conn, id).map_err(|_| Error::WindowUnavailable)?;
        let imported = Import(self.proxy.import_toplevel(
            handle.to_owned(),
            &self.queue.handle(),
            key,
        ));
        // There is no success event. Wait for 'destroyed' before using an unknown
        // import, then check again in case the export expired while binding.
        self.check(&imported)?;
        imported.0.set_parent_of(&surface);
        self.check(&imported)?;
        self.state.parents.insert(key, imported);
        Ok(())
    }

    fn check(&mut self, imported: &Import) -> Result<(), Error> {
        self.queue
            .roundtrip(&mut self.state)
            .map_err(|_| Error::ConnectionFailed)?;
        if self.state.rejected.take().as_ref() == Some(&imported.0) {
            return Err(Error::ParentUnavailable);
        }
        Ok(())
    }
}

impl Drop for Importer {
    fn drop(&mut self) {
        self.state.parents.clear();
        self.proxy.destroy();
        let _ = self.conn.flush();
    }
}

struct Import(ZxdgImportedV2);

impl Drop for Import {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

#[derive(Default)]
struct State {
    parents: HashMap<WindowKey, Import>,
    rejected: Option<ZxdgImportedV2>,
}

delegate_noop!(State: ignore ZxdgImporterV2);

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

impl Dispatch<ZxdgImportedV2, WindowKey> for State {
    fn event(
        state: &mut Self,
        proxy: &ZxdgImportedV2,
        event: zxdg_imported_v2::Event,
        key: &WindowKey,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_imported_v2::Event::Destroyed = event {
            if state
                .parents
                .get(key)
                .is_some_and(|parent| parent.0 == *proxy)
            {
                state.parents.remove(key);
            } else if proxy.is_alive() {
                // The only other live import is the one awaiting a round trip.
                state.rejected = Some(proxy.clone());
            }
        }
    }
}
