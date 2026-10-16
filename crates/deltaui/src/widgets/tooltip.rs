//! Tooltips: a hint shown below a view while the pointer rests on it or it has keyboard
//! focus.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use deltaui_reactive::{Signal, StoredValue, timeout};
use masonry::accesskit::Role;
use masonry::core::NewWidget;

use crate::bridge::{self, LazyId, bind_widget};
use crate::theme::theme;
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::overlay::{FloatingLayer, LayerRoot, Placement, Side, layer_view, window_rect};
use crate::widgets::{
    InteractAction, InteractFlags, InteractState, InteractWidget, container, text,
};

/// How long the pointer has to rest before a tooltip shows.
const DELAY: Duration = Duration::from_millis(600);
/// Moving from one tooltip to the next shows the next one almost immediately.
const WARM_DELAY: Duration = Duration::from_millis(60);
const WARM_FOR: Duration = Duration::from_millis(500);

thread_local! {
    /// A tooltip is shown or was hidden moments ago.
    static WARM: Cell<(bool, u64)> = const { Cell::new((false, 0)) };
}

fn set_warm(warm: bool) {
    let generation = WARM.with(|w| {
        let (_, generation) = w.get();
        w.set((warm, generation + 1));
        generation + 1
    });
    if !warm {
        return;
    }
    // Cool down once nothing was shown for a while.
    timeout(WARM_FOR, move || {
        WARM.with(|w| {
            if w.get().1 == generation {
                w.set((false, generation));
            }
        })
    });
}

/// A view with a tooltip; see [`ViewExt::tooltip`](crate::ViewExt::tooltip).
pub struct Tooltip<V> {
    inner: V,
    content: Rc<dyn Fn() -> AnyView>,
    description: Option<TextSource>,
}

pub(crate) fn tooltip<V>(inner: V, label: impl IntoText) -> Tooltip<V> {
    let label = label.into_text();
    let (content, description): (Rc<dyn Fn() -> AnyView>, _) = match label {
        TextSource::Static(s) => {
            let shown = s.clone();
            (
                Rc::new(move || text(shown.to_string()).font_small().into_any()),
                Some(TextSource::Static(s)),
            )
        }
        TextSource::Dynamic(f) => {
            let f: Rc<dyn Fn() -> String> = Rc::from(f);
            let (shown, described) = (f.clone(), f);
            (
                Rc::new(move || {
                    let shown = shown.clone();
                    text(move || shown()).font_small().into_any()
                }),
                Some(TextSource::Dynamic(Box::new(move || described()))),
            )
        }
    };
    Tooltip {
        inner,
        content,
        description,
    }
}

pub(crate) fn tooltip_view<V, T: View>(inner: V, content: impl Fn() -> T + 'static) -> Tooltip<V> {
    Tooltip {
        inner,
        content: Rc::new(move || content().into_any()),
        description: None,
    }
}

impl<V: View> View for Tooltip<V> {
    fn build(self) -> Element {
        let child = self.inner.build();
        let id = LazyId::new();
        let description = match self.description {
            Some(TextSource::Static(s)) => Some(s.to_string()),
            Some(TextSource::Dynamic(f)) => Some(bind_widget::<InteractWidget, _>(
                &id,
                f,
                |w, description| {
                    InteractWidget::set_state(
                        w,
                        InteractState {
                            description: Some(description),
                            ..InteractState::default()
                        },
                    )
                },
            )),
            None => None,
        };
        let widget = NewWidget::new(InteractWidget::new(
            child.widget,
            Role::GenericContainer,
            InteractFlags {
                watch: true,
                ..InteractFlags::default()
            },
            InteractState {
                description,
                ..InteractState::default()
            },
        ));
        let widget_id = widget.id();
        id.set(widget_id);

        let open = Signal::new(false);
        // Pointer over it, pressed since it entered, focus reached it by keyboard.
        let hovered = StoredValue::new(false);
        let pressed = StoredValue::new(false);
        let keyboard_focus = StoredValue::new(false);
        let generation = StoredValue::new(0u64);
        let update = move || {
            let want = (hovered.get_value() && !pressed.get_value()) || keyboard_focus.get_value();
            let g = generation.update_value(|g| {
                *g += 1;
                *g
            });
            if want {
                if !open.get_untracked() {
                    let warm = WARM.with(|w| w.get().0);
                    timeout(if warm { WARM_DELAY } else { DELAY }, move || {
                        if generation.get_value() == g {
                            open.set(true);
                            set_warm(true);
                        }
                    });
                }
            } else if open.get_untracked() {
                open.set(false);
                set_warm(true);
            }
        };
        bridge::on_typed_action::<InteractAction>(widget_id, move |action| {
            match action {
                InteractAction::Hover(h) => {
                    hovered.update_value(|v| *v = *h);
                    if !h {
                        pressed.update_value(|p| *p = false);
                    }
                }
                InteractAction::Press => pressed.update_value(|p| *p = true),
                InteractAction::FocusWithin(f) => {
                    let by_keyboard = *f && !pressed.get_value();
                    keyboard_focus.update_value(|k| *k = by_keyboard);
                }
                _ => return,
            }
            update();
        });

        let content = self.content;
        // The layer lives as long as this view; its placeholder element isn't needed.
        let _ = layer_view(
            open,
            move |element, tree| {
                let anchor = window_rect(tree, widget_id)?;
                let mut placement = Placement::new(anchor, Side::Below);
                placement.center = true;
                placement.gap = 6.0;
                let layer = FloatingLayer::new(element.widget, placement)
                    .passive()
                    .role(Role::Tooltip);
                Some(LayerRoot::new(layer.into_root()))
            },
            Rc::new(move || {
                container(content())
                    .style(|s| {
                        let t = theme();
                        s.padding_xy(crate::space(8.0), crate::space(4.0))
                            .background(t.surface)
                            .border(1.0, t.border)
                            .radius(theme().radius_small())
                            .shadow(
                                0.0,
                                2.0,
                                8.0,
                                masonry::peniko::Color::BLACK.with_alpha(0.25),
                            )
                            .color(t.text)
                    })
                    .build()
            }),
        );
        Element::new(widget)
    }
}
