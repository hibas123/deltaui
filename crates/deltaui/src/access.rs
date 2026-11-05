//! The connection to the platform's screen reader API for a desktop or Android window:
//! AccessKit's winit adapter (Windows, macOS, Android) or its AT-SPI adapter (Linux).
//! The platform asks for things from another thread; they arrive as [`Msg`] through the event
//! loop, where `desktop.rs` answers them with a tree built by `a11y.rs`.

use accesskit::{ActionRequest, TreeUpdate};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

/// What the platform asked for.
#[derive(Debug)]
pub(crate) enum Msg {
    /// A screen reader connected and wants the whole tree.
    InitialTree,
    Action(ActionRequest),
    Deactivated,
}

#[cfg(not(all(unix, not(any(target_os = "macos", target_os = "android")))))]
mod platform {
    use super::*;

    pub(crate) struct Access(accesskit_winit::Adapter);

    impl Access {
        pub(crate) fn new<T: From<accesskit_winit::Event> + Send + 'static>(
            event_loop: &ActiveEventLoop,
            window: &Window,
            proxy: EventLoopProxy<T>,
        ) -> Self {
            Access(accesskit_winit::Adapter::with_event_loop_proxy(
                event_loop, window, proxy,
            ))
        }

        pub(crate) fn update_if_active(&mut self, f: impl FnOnce() -> TreeUpdate) {
            self.0.update_if_active(f);
        }

        pub(crate) fn process_event(&mut self, window: &Window, event: &WindowEvent) {
            self.0.process_event(window, event);
        }
    }

    pub(crate) fn msg_of(e: accesskit_winit::Event) -> (WindowId, Msg) {
        let m = match e.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => Msg::InitialTree,
            accesskit_winit::WindowEvent::ActionRequested(r) => Msg::Action(r),
            accesskit_winit::WindowEvent::AccessibilityDeactivated => Msg::Deactivated,
        };
        (e.window_id, m)
    }
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
mod platform {
    use super::*;
    use accesskit::{ActionHandler, ActivationHandler, DeactivationHandler, Rect};
    use accesskit_unix::Adapter;

    struct Handlers<T: From<(WindowId, Msg)> + Send + 'static> {
        window: WindowId,
        proxy: EventLoopProxy<T>,
    }

    impl<T: From<(WindowId, Msg)> + Send + 'static> Handlers<T> {
        fn send(&self, m: Msg) {
            let _ = self.proxy.send_event((self.window, m).into());
        }
    }

    impl<T: From<(WindowId, Msg)> + Send + 'static> ActivationHandler for Handlers<T> {
        fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
            self.send(Msg::InitialTree);
            None
        }
    }

    impl<T: From<(WindowId, Msg)> + Send + 'static> ActionHandler for Handlers<T> {
        fn do_action(&mut self, request: ActionRequest) {
            self.send(Msg::Action(request));
        }
    }

    impl<T: From<(WindowId, Msg)> + Send + 'static> DeactivationHandler for Handlers<T> {
        fn deactivate_accessibility(&mut self) {
            self.send(Msg::Deactivated);
        }
    }

    pub(crate) struct Access(Adapter);

    impl Access {
        pub(crate) fn new<T: From<(WindowId, Msg)> + Send + 'static>(
            _: &ActiveEventLoop,
            window: &Window,
            proxy: EventLoopProxy<T>,
        ) -> Self {
            let h = || Handlers {
                window: window.id(),
                proxy: proxy.clone(),
            };
            Access(Adapter::new(h(), h(), h()))
        }

        pub(crate) fn update_if_active(&mut self, f: impl FnOnce() -> TreeUpdate) {
            self.0.update_if_active(f);
        }

        pub(crate) fn process_event(&mut self, window: &Window, event: &WindowEvent) {
            let bounds = || {
                let outer_pos = window.outer_position().unwrap_or_default().cast::<f64>();
                let outer = window.outer_size().cast::<f64>();
                let inner_pos = window.inner_position().unwrap_or_default().cast::<f64>();
                let inner = window.inner_size().cast::<f64>();
                (
                    Rect::from_origin_size((outer_pos.x, outer_pos.y), (outer.width, outer.height)),
                    Rect::from_origin_size((inner_pos.x, inner_pos.y), (inner.width, inner.height)),
                )
            };
            match event {
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    let (outer, inner) = bounds();
                    self.0.set_root_window_bounds(outer, inner);
                }
                WindowEvent::Focused(f) => self.0.update_window_focus_state(*f),
                _ => {}
            }
        }
    }
}

pub(crate) use platform::Access;
#[cfg(not(all(unix, not(any(target_os = "macos", target_os = "android")))))]
pub(crate) use platform::msg_of;
