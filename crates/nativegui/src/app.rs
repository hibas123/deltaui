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

use crate::theme::{self, theme_with};
use crate::view::View;
use crate::{Theme, bridge};

/// Marker action used to wake the event loop for async work.
#[derive(Debug)]
struct Wake;

/// Window configuration for [`App`].
pub struct App {
    title: String,
    size: (f64, f64),
}

impl App {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            size: (800.0, 600.0),
        }
    }

    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.size = (width, height);
        self
    }

    /// Sets the initial theme (it can be changed later with [`set_theme`](crate::set_theme)).
    pub fn theme(self, theme: Theme) -> Self {
        crate::set_theme(theme);
        self
    }

    /// Builds the root component and runs the event loop until the window is closed.
    pub fn run<V: View>(
        self,
        root: impl FnOnce() -> V,
    ) -> Result<(), masonry_winit::winit::error::EventLoopError> {
        // Headless screenshot mode, e.g. for docs and CI:
        // `NATIVEGUI_SCREENSHOT=out.png cargo run --example todo --features testing`
        #[cfg(feature = "testing")]
        if let Ok(path) = std::env::var("NATIVEGUI_SCREENSHOT") {
            let mut harness =
                crate::testing::Harness::with_size(self.size.0 as u32, self.size.1 as u32, root);
            if let Ok(script) = std::env::var("NATIVEGUI_SCRIPT") {
                harness.run_script(&script);
            }
            harness
                .render()
                .save(&path)
                .expect("failed to save screenshot");
            return Ok(());
        }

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
            .with_base_color(theme_with(|t| t.background));

        let driver = Driver {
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
    }
}

struct Driver {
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
            bridge::apply_ops(root);
        }
    }

    fn on_close_requested(&mut self, _: WindowId, ctx: &mut DriverCtx<'_>) {
        self.owner.dispose();
        ctx.exit();
    }
}
