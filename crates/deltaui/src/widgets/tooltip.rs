//! Tooltips: a hint shown below a view while the pointer rests on it or it has keyboard
//! focus.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use deltaui_reactive::{Signal, StoredValue, timeout};

use crate::theme::theme;
use crate::tree::*;
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt, bind};
use crate::widgets::overlay::{OverlaySpec, Side, layer_view};
use crate::widgets::{container, text};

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
    // Cool down once nothing was shown for a while (also when the widget that warmed it up is
    // gone by then: the state is the app's, not the widget's).
    deltaui_reactive::spawn_detached(async move {
        deltaui_reactive::sleep(WARM_FOR).await;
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
    /// Whether there is anything to show (an empty text shows no tooltip at all).
    has_content: Rc<dyn Fn() -> bool>,
    mods: crate::view::Mods,
}

pub(crate) fn tooltip<V>(inner: V, label: impl IntoText) -> Tooltip<V> {
    let label = label.into_text();
    let (content, description, has_content): (Rc<dyn Fn() -> AnyView>, _, Rc<dyn Fn() -> bool>) =
        match label {
            TextSource::Static(s) => {
                let shown = s.clone();
                let any = !s.is_empty();
                (
                    Rc::new(move || {
                        text(shown.to_string())
                            .font_small()
                            .wrap()
                            .style(|s| s.max_width(320.0))
                            .into_any()
                    }),
                    Some(TextSource::Static(s)),
                    Rc::new(move || any),
                )
            }
            TextSource::Dynamic(f) => {
                let f: Rc<dyn Fn() -> String> = Rc::from(f);
                let (shown, described, probe) = (f.clone(), f.clone(), f);
                (
                    Rc::new(move || {
                        let shown = shown.clone();
                        text(move || shown())
                            .font_small()
                            .wrap()
                            .style(|s| s.max_width(320.0))
                            .into_any()
                    }),
                    Some(TextSource::Dynamic(Box::new(move || described()))),
                    Rc::new(move || !probe().is_empty()),
                )
            }
        };
    Tooltip {
        mods: Default::default(),
        inner,
        content,
        description,
        has_content,
    }
}

pub(crate) fn tooltip_view<V, T: View>(inner: V, content: impl Fn() -> T + 'static) -> Tooltip<V> {
    Tooltip {
        mods: Default::default(),
        inner,
        content: Rc::new(move || content().into_any()),
        description: None,
        has_content: Rc::new(|| true),
    }
}

impl<V> Tooltip<V> {
    /// Opens only while `when` is true (content that is sometimes empty would open as an empty
    /// pill).
    pub(crate) fn only_when(mut self, when: impl Fn() -> bool + 'static) -> Self {
        let before = self.has_content;
        self.has_content = Rc::new(move || before() && when());
        self
    }
}

impl<V: View> crate::view::Widget for Tooltip<V> {
    fn build_node(self) -> Element {
        let child = self.inner.build();
        let node = child.id;
        match self.description {
            Some(TextSource::Static(s)) => with_tree(|t| t.set_label(node, Some(Rc::from(&*s)))),
            Some(TextSource::Dynamic(f)) => {
                let initial = bind(f, move |d: String| {
                    with_tree(|t| {
                        if t.exists(node) {
                            t.set_label(node, Some(Rc::from(d.as_str())))
                        }
                    })
                });
                with_tree(|t| t.set_label(node, Some(Rc::from(initial.as_str()))));
            }
            None => {}
        }

        let has_content = self.has_content;
        let open = Signal::new(false);
        // Pointer over it, pressed since it entered, focus reached it by keyboard.
        let hovered = StoredValue::new(false);
        let pressed = StoredValue::new(false);
        let keyboard_focus = StoredValue::new(false);
        let generation = StoredValue::new(0u64);
        let update = Rc::new(move || {
            // (The node can outlive the view that owned these values.)
            if open.is_disposed() {
                return;
            }
            let want = has_content()
                && ((hovered.get_value() && !pressed.get_value()) || keyboard_focus.get_value());
            let g = generation.update_value(|g| {
                *g += 1;
                *g
            });
            if want {
                if !open.get_untracked() {
                    let warm = WARM.with(|w| w.get().0);
                    timeout(if warm { WARM_DELAY } else { DELAY }, move || {
                        if !open.is_disposed() && generation.get_value() == g {
                            open.set(true);
                            set_warm(true);
                        }
                    });
                }
            } else if open.get_untracked() {
                open.set(false);
                set_warm(true);
            }
        });
        with_tree(|t| {
            let mut h = t.handlers_mut(node);
            let u = update.clone();
            let prev_hover = h.hover.take();
            h.hover = Some(Rc::new(move |hov| {
                if let Some(p) = &prev_hover {
                    p(hov);
                }
                if open.is_disposed() {
                    return;
                }
                hovered.update_value(|v| *v = hov);
                if !hov {
                    pressed.update_value(|p| *p = false);
                }
                u();
            }));
            let u = update.clone();
            h.focus_within = Some(Rc::new(move |f| {
                if open.is_disposed() {
                    return;
                }
                // Focus moved by code after a touch (a drawer focusing its first item) isn't
                // keyboard focus either.
                let after_touch = with_tree(|t| {
                    t.exists(node) && t.window_of(node).is_some_and(|w| t.win(w).touch)
                });
                let by_keyboard = f && !pressed.get_value() && !after_touch;
                keyboard_focus.update_value(|k| *k = by_keyboard);
                u();
            }));
            let u = update.clone();
            let prev = h.observe.take();
            h.observe = Some(Rc::new(move |e: &Ptr| {
                if let Some(p) = &prev {
                    p(e);
                }
                if e.phase == Phase::Down && !open.is_disposed() {
                    pressed.update_value(|p| *p = true);
                    u();
                }
                false
            }));
        });

        let content = self.content;
        // The layer lives as long as this view; its placeholder element isn't needed.
        let _ = layer_view(
            open,
            move || OverlaySpec {
                anchor: Some(node),
                placement: Some((Side::Below, 6.0, true)),
                passive: true,
                ..Default::default()
            },
            Rc::new(move || {
                container(content())
                    .style(|s| {
                        let t = theme();
                        s.padding_xy(crate::space(8.0), crate::space(4.0))
                            .background(t.surface)
                            .border(crate::theme::border_width(), t.border)
                            .rounded_small()
                            .shadow_of(crate::theme::shadow_small())
                            .color(t.text)
                    })
                    .build()
            }),
        );
        child
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget impl[V: View] Tooltip<V>);
