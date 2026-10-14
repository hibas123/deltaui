//! Desktop backend: masonry_winit (Wayland, X11 not targeted, Windows, macOS).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use masonry::core::{ErasedAction, WidgetId};
use masonry::dpi::LogicalSize;
use masonry::peniko::Color;
use masonry_winit::app::{
    AppDriver, DriverCtx, EventLoop, MasonryState, MasonryUserEvent, NewWindow, WindowId,
};
use masonry_winit::winit::window::Window;
use nativegui_reactive::{Owner, run_tasks, set_wake_handler, untrack};

use crate::app::{App, Error};
use crate::bridge;
use crate::theme::{self, theme_with};
use crate::view::View;

/// Marker action used to wake the event loop for async work.
#[derive(Debug)]
struct Wake;

pub(crate) fn run<V: View>(app: App, root: impl FnOnce() -> V) -> Result<(), Error> {
    let event_loop = EventLoop::with_user_event().build().map_err(Error::new)?;
    let window_id = WindowId::next();

    // Wake-ups may come from any thread; only one is kept in flight at a time.
    let wake_pending = Arc::new(AtomicBool::new(false));
    let proxy = Mutex::new(event_loop.create_proxy());
    let pending = wake_pending.clone();
    set_wake_handler(move || {
        if !pending.swap(true, Ordering::AcqRel) {
            let _ = proxy
                .lock()
                .unwrap()
                .send_event(MasonryUserEvent::AsyncAction(window_id, Box::new(Wake)));
        }
    });

    let owner = Owner::new_root();
    let root_widget = owner.with(|| crate::shortcuts::wrap_root(root().build().widget));
    let root_id = root_widget.id();

    let attributes = Window::default_attributes()
        .with_title(app.title)
        .with_inner_size(LogicalSize::new(app.size.0, app.size.1));
    let window = NewWindow::new_with_id(window_id, attributes, root_widget.erased())
        .with_base_color(theme_with(|t| t.background));

    let driver = Driver {
        root_id,
        fonts: app.fonts,
        owner,
        wake_pending,
        background: theme_with(|t| t.background),
    };
    // Flush anything queued while building (ops, tasks) once the loop runs.
    nativegui_reactive::UiDispatcher::current().dispatch(|| {});

    masonry_winit::app::run_with(
        event_loop,
        vec![window],
        driver,
        theme::default_properties(),
    )
    .map_err(Error::new)
}

struct Driver {
    root_id: WidgetId,
    fonts: Vec<&'static [u8]>,
    owner: Owner,
    wake_pending: Arc<AtomicBool>,
    background: Color,
}

impl Driver {
    fn flush(&mut self, window_id: WindowId, ctx: &mut DriverCtx<'_>) {
        run_tasks();
        bridge::apply_ops(ctx.render_root(window_id));
        let background = untrack(|| theme_with(|t| t.background));
        if background != self.background {
            self.background = background;
            *ctx.window(window_id).base_color() = background;
            ctx.window(window_id).handle().request_redraw();
        }
    }
}

impl AppDriver for Driver {
    fn on_action(
        &mut self,
        window_id: WindowId,
        ctx: &mut DriverCtx<'_>,
        widget_id: WidgetId,
        action: ErasedAction,
    ) {
        bridge::dispatch_action(widget_id, &*action, ctx.render_root(window_id));
        self.flush(window_id, ctx);
    }

    fn on_async_action(&mut self, window_id: WindowId, ctx: &mut DriverCtx<'_>, _: ErasedAction) {
        self.wake_pending.store(false, Ordering::Release);
        self.flush(window_id, ctx);
    }

    fn on_start(&mut self, state: &mut MasonryState) {
        // Apply everything queued while building (e.g. property stacks) before the first frame.
        run_tasks();
        for root in state.roots() {
            for font in &self.fonts {
                crate::fonts::register_font(root, font);
            }
            bridge::apply_ops(root);
            // Keys pressed while nothing is focused reach the shortcut handlers.
            root.set_focus_fallback(Some(self.root_id));
        }
    }

    fn on_close_requested(&mut self, _: WindowId, ctx: &mut DriverCtx<'_>) {
        self.owner.dispose();
        ctx.exit();
    }
}
