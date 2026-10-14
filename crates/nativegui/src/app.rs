use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use masonry::core::{ErasedAction, WidgetId};
use masonry::dpi::LogicalSize;
use masonry::peniko::Color;
use masonry::theme::default_property_set;
use masonry_winit::app::{
    AppDriver, DriverCtx, EventLoop, MasonryUserEvent, NewWindow, WindowId,
};
use masonry_winit::winit::window::Window;
use nativegui_reactive::{Owner, run_tasks, set_wake_handler};

use crate::bridge;
use crate::view::View;

/// Marker action used to wake the event loop for async work.
#[derive(Debug)]
struct Wake;

/// Window configuration for [`App`].
pub struct App {
    title: String,
    size: (f64, f64),
    background: Color,
}

impl App {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            size: (800.0, 600.0),
            background: Color::from_rgb8(0x18, 0x18, 0x1b),
        }
    }

    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.size = (width, height);
        self
    }

    pub fn background(mut self, color: Color) -> Self {
        self.background = color;
        self
    }

    /// Builds the root component and runs the event loop until the window is closed.
    pub fn run<V: View>(self, root: impl FnOnce() -> V) -> Result<(), masonry_winit::winit::error::EventLoopError> {
        let event_loop = EventLoop::with_user_event().build()?;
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
        let element = owner.with(|| root().build());

        let attributes = Window::default_attributes()
            .with_title(self.title)
            .with_inner_size(LogicalSize::new(self.size.0, self.size.1));
        let window = NewWindow::new_with_id(window_id, attributes, element.widget)
            .with_base_color(self.background);

        let driver = Driver {
            owner,
            wake_pending,
        };
        // Flush anything queued while building (ops, tasks) once the loop runs.
        nativegui_reactive::UiDispatcher::current().dispatch(|| {});

        masonry_winit::app::run_with(event_loop, vec![window], driver, default_property_set())
    }
}

struct Driver {
    owner: Owner,
    wake_pending: Arc<AtomicBool>,
}

impl Driver {
    fn flush(&mut self, window_id: WindowId, ctx: &mut DriverCtx<'_>) {
        run_tasks();
        bridge::apply_ops(ctx.render_root(window_id));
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
        bridge::dispatch_action(widget_id, &*action);
        self.flush(window_id, ctx);
    }

    fn on_async_action(&mut self, window_id: WindowId, ctx: &mut DriverCtx<'_>, _: ErasedAction) {
        self.wake_pending.store(false, Ordering::Release);
        self.flush(window_id, ctx);
    }

    fn on_close_requested(&mut self, _: WindowId, ctx: &mut DriverCtx<'_>) {
        self.owner.dispose();
        ctx.exit();
    }
}
