//! Carousels and a zoomable image viewer.

use std::rc::Rc;
use std::time::Duration;

use crate::layout::UnitPoint;
use accesskit::Role;
use deltaui_reactive::{Signal, StoredValue, interval_while};
use kurbo::{Affine, Point, Rect, Size, Vec2};
use peniko::Color;

use crate::theme::theme;
use crate::view::{AnyView, Element, View, ViewExt};
use crate::widgets::ImageSource;
use crate::widgets::{
    Icon, InteractAction, InteractFlags, InteractState, NavKey, button, canvas, column, container,
    empty, icon, interact, modal, place, row, zstack,
};

// --- MARK: Carousel

/// Slides shown one at a time with previous/next buttons, dots and arrow-key navigation.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let photos: Vec<ImageSource> = todo!();
/// ui! {
///     carousel(photos.len(), move |i| { let p = photos[i].clone(); image(move || p.clone()) }, height: 240.0)
///         .autoplay(Duration::from_secs(5))
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let photos: Vec<ImageSource> = todo!();
/// carousel(photos.len(), move |i| {
///     let photo = photos[i].clone();
///     image(move || photo.clone())
/// })
///     .height(240.0)
///     .autoplay(Duration::from_secs(5))
/// # }; }
/// ```
pub fn carousel<V: View + 'static>(
    count: usize,
    slide: impl Fn(usize) -> V + 'static,
) -> CarouselView {
    CarouselView {
        mods: Default::default(),
        count,
        slide: Rc::new(move |i| slide(i).into_any()),
        index: None,
        autoplay: None,
        height: 240.0,
        looping: true,
    }
}

/// A carousel; see [`carousel`].
pub struct CarouselView {
    count: usize,
    slide: Rc<dyn Fn(usize) -> AnyView>,
    index: Option<Signal<usize>>,
    autoplay: Option<Duration>,
    height: f64,
    looping: bool,
    mods: crate::view::Mods,
}

impl CarouselView {
    /// Controls the shown slide from outside (default: the carousel keeps its own).
    pub fn index(mut self, index: Signal<usize>) -> Self {
        self.index = Some(index);
        self
    }

    /// Moves on by itself every `period`; a manual change restarts the wait.
    pub fn autoplay(mut self, period: Duration) -> Self {
        self.autoplay = Some(period);
        self
    }

    /// Height of the slide area (default 240).
    pub fn height(mut self, height: f64) -> Self {
        self.height = height;
        self
    }

    /// Stops at the first and last slide instead of wrapping around.
    pub fn no_loop(mut self) -> Self {
        self.looping = false;
        self
    }
}

impl crate::view::Widget for CarouselView {
    fn build_node(self) -> Element {
        let count = self.count.max(1);
        let index = self.index.unwrap_or_else(|| Signal::new(0));
        let looping = self.looping;
        // Bumped by manual changes, so autoplay starts its wait over.
        let restart = Signal::new(0u32);
        let go = move |to: isize| {
            let next = if looping {
                to.rem_euclid(count as isize) as usize
            } else {
                to.clamp(0, count as isize - 1) as usize
            };
            index.set_if_changed(next);
            restart.update(|r| *r = r.wrapping_add(1));
        };
        if let Some(period) = self.autoplay.filter(|_| count > 1) {
            interval_while(
                move || {
                    restart.get();
                    true
                },
                period,
                move || {
                    let next = (index.get_untracked() + 1) % count;
                    index.set_if_changed(next);
                },
            );
        }

        let slide = self.slide;
        let height = self.height;
        let content =
            crate::control::dynamic(move || index.get().min(count - 1), move |i| slide(i))
                .style(move |s| s.fill_width().height(height));

        let round = |glyph: Icon, label: crate::i18n::Tr, on_click: Box<dyn Fn()>| {
            button(icon(glyph))
                .on_click(on_click)
                .style(|s| {
                    s.padding(6.0)
                        .min_height(0.0)
                        .radius(999.0)
                        .background(Color::from_rgba8(0, 0, 0, 120))
                        .border_color(Color::TRANSPARENT)
                        .color(Color::WHITE)
                        .when_hovered(|s| s.background(Color::from_rgba8(0, 0, 0, 170)))
                })
                .label(label.clone())
                .tooltip(label)
        };
        let mut layers: Vec<AnyView> = vec![content.into_any()];
        if count > 1 {
            layers.push(
                place(
                    UnitPoint::LEFT,
                    crate::control::show(
                        move || looping || index.get() > 0,
                        move || {
                            round(
                                Icon::ChevronLeft,
                                crate::i18n::ui("previous"),
                                Box::new(move || go(index.get_untracked() as isize - 1)),
                            )
                        },
                    ),
                )
                .style(|s| s.padding_each(0.0, 0.0, 0.0, 8.0))
                .into_any(),
            );
            layers.push(
                place(
                    UnitPoint::RIGHT,
                    crate::control::show(
                        move || looping || index.get() + 1 < count,
                        move || {
                            round(
                                Icon::ChevronRight,
                                crate::i18n::ui("next"),
                                Box::new(move || go(index.get_untracked() as isize + 1)),
                            )
                        },
                    ),
                )
                .style(|s| s.padding_each(0.0, 8.0, 0.0, 0.0))
                .into_any(),
            );
            let dots: Vec<AnyView> = (0..count)
                .map(|i| {
                    container(empty())
                        .style(move |s| {
                            let current = index.get() == i;
                            s.size(if current { 18.0 } else { 8.0 }, 8.0)
                                .rounded_small()
                                .background(if current {
                                    Color::WHITE
                                } else {
                                    Color::from_rgba8(255, 255, 255, 140)
                                })
                        })
                        .on_tap(move |_| go(i as isize))
                        .into_any()
                })
                .collect();
            layers.push(
                place(
                    UnitPoint::BOTTOM,
                    row(dots).style(|s| {
                        s.gap(6.0)
                            .padding_xy(10.0, 6.0)
                            .radius(999.0)
                            .background(Color::from_rgba8(0, 0, 0, 90))
                    }),
                )
                .style(|s| s.padding_each(0.0, 0.0, 10.0, 0.0))
                .into_any(),
            );
        }
        let stage = zstack(layers).style(|s| {
            s.fill_width()
                .rounded_large()
                .background(theme().input_background)
        });
        // Arrow keys move through the slides while the carousel has the focus.
        interact(
            stage.build(),
            Role::Group,
            InteractFlags {
                focusable: true,
                nav_keys: true,
                ..InteractFlags::default()
            },
            InteractState {
                label: Some(crate::i18n::ui("carousel").get()),
                ..InteractState::default()
            },
            move |action| {
                if let InteractAction::Nav(nav) = action {
                    let at = index.get_untracked() as isize;
                    match nav {
                        NavKey::Left => go(at - 1),
                        NavKey::Right => go(at + 1),
                        NavKey::Home => go(0),
                        NavKey::End => go(count as isize - 1),
                        _ => {}
                    }
                }
            },
        )
        .style(|s| {
            s.fill_width()
                .border(crate::theme::border_width(), Color::TRANSPARENT)
                .when_focused(|s| s.border_color(theme().focus))
        })
        .build()
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget CarouselView);

// --- MARK: Image viewer

const MAX_ZOOM: f64 = 16.0;

crate::view::element_view!(
    /// What [`image_viewer`] returns.
    ImageViewerView
);

/// A zoomable, pannable image: drag to pan, pinch or Ctrl+wheel to zoom, double-click to
/// zoom in or back out, and buttons for +, − and fit. The image starts fitted into the view.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let photo: Signal<ImageSource> = todo!();
/// ui! {
///     image_viewer(move || photo.get(), style: { size: (640.0, 420.0) })
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let photo: Signal<ImageSource> = todo!();
/// image_viewer(move || photo.get()).style(|s| s.size(640.0, 420.0))
/// # }; }
/// ```
pub fn image_viewer(source: impl Fn() -> ImageSource + 'static) -> ImageViewerView {
    ImageViewerView::new(move || {
        let source = Rc::new(source);
        let zoom = Signal::new(1.0f64);
        let offset = Signal::new(Vec2::ZERO);
        // The size the canvas last drew at, for the gesture math.
        let area = StoredValue::new(Size::new(1.0, 1.0));

        // The image's size in view pixels at zoom 1 (fitted).
        let fitted = {
            let source = source.clone();
            move || {
                let (w, h) = source.as_ref()().size();
                let a = area.get_value();
                let fit = (a.width / w.max(1) as f64).min(a.height / h.max(1) as f64);
                Size::new(w as f64 * fit, h as f64 * fit)
            }
        };
        // Keeps the image covering the view along each axis it is larger than.
        let clamp = {
            let fitted = fitted.clone();
            move |zoom: f64, offset: Vec2| {
                let a = area.get_value();
                let f = fitted();
                let limit = |image: f64, view: f64| ((image * zoom - view) / 2.0).max(0.0);
                Vec2::new(
                    offset
                        .x
                        .clamp(-limit(f.width, a.width), limit(f.width, a.width)),
                    offset
                        .y
                        .clamp(-limit(f.height, a.height), limit(f.height, a.height)),
                )
            }
        };
        // Zooms by `factor` keeping the point `at` (view coordinates) fixed.
        let zoom_at = {
            let clamp = clamp.clone();
            move |factor: f64, at: Point| {
                let a = area.get_value();
                let old = zoom.get_untracked();
                let new = (old * factor).clamp(1.0, MAX_ZOOM);
                let ratio = new / old;
                let from_center = Vec2::new(at.x - a.width / 2.0, at.y - a.height / 2.0);
                let moved = from_center - (from_center - offset.get_untracked()) * ratio;
                deltaui_reactive::batch(|| {
                    zoom.set(new);
                    offset.set(if new <= 1.0 {
                        Vec2::ZERO
                    } else {
                        clamp(new, moved)
                    });
                });
            }
        };
        let center_zoom = {
            let zoom_at = zoom_at.clone();
            move |factor: f64| {
                let a = area.get_value();
                zoom_at(factor, Point::new(a.width / 2.0, a.height / 2.0));
            }
        };

        let draw_source = source.clone();
        let surface = canvas(move |p, size| {
            area.update_value(|a| *a = size);
            let rect = Rect::from_origin_size(Point::ZERO, size);
            p.fill_rect(rect, theme().input_background);
            let image = draw_source();
            let (w, h) = image.size();
            let fit = (size.width / w.max(1) as f64).min(size.height / h.max(1) as f64);
            let scale = fit * zoom.get();
            let origin = Vec2::new(
                size.width / 2.0 - w as f64 * scale / 2.0,
                size.height / 2.0 - h as f64 * scale / 2.0,
            ) + offset.get();
            p.with_clip(rect, |p| {
                p.image(
                    image.brush(),
                    Affine::translate(origin) * Affine::scale(scale),
                )
            });
        });
        let drag_clamp = clamp.clone();
        let wheel_zoom = zoom_at.clone();
        let tap_zoom = zoom_at.clone();
        let gestures = surface
            .on_drag(move |d| {
                let moved = offset.get_untracked() + d.delta;
                offset.set(drag_clamp(zoom.get_untracked(), moved));
            })
            .on_pinch(move |e| wheel_zoom(e.scale, e.center))
            .on_tap(move |t| {
                if t.count >= 2 {
                    if zoom.get_untracked() > 1.01 {
                        zoom.set(1.0);
                        offset.set(Vec2::ZERO);
                    } else {
                        tap_zoom(2.5, t.position);
                    }
                }
            });

        let tool = |label: crate::view::AnyView, tip: crate::i18n::Tr, on_click: Box<dyn Fn()>| {
            button(label)
                .on_click(on_click)
                .style(|s| {
                    s.padding_xy(10.0, 4.0)
                        .min_height(0.0)
                        .background(Color::from_rgba8(0, 0, 0, 140))
                        .border_color(Color::TRANSPARENT)
                        .color(Color::WHITE)
                        .when_hovered(|s| s.background(Color::from_rgba8(0, 0, 0, 190)))
                })
                .label(tip.clone())
                .tooltip(tip)
        };
        let (zoom_in, zoom_out) = (center_zoom.clone(), center_zoom);
        let toolbar = row((
            tool(
                "−".into_any(),
                crate::i18n::ui("zoom_out"),
                Box::new(move || zoom_out(1.0 / 1.5)),
            ),
            tool(
                crate::i18n::ui("fit").into_any(),
                crate::i18n::ui("fit_to_view"),
                Box::new(move || {
                    deltaui_reactive::batch(|| {
                        zoom.set(1.0);
                        offset.set(Vec2::ZERO);
                    })
                }),
            ),
            tool(
                "+".into_any(),
                crate::i18n::ui("zoom_in"),
                Box::new(move || zoom_in(1.5)),
            ),
        ))
        .style(|s| s.gap(4.0));
        zstack((
            // The canvas has no size of its own: it is the whole viewer.
            gestures.style(|s| s.fill_width().fill_height()),
            place(UnitPoint::BOTTOM, toolbar).style(|s| s.padding_each(0.0, 0.0, 10.0, 0.0)),
        ))
        .style(|s| s.fill_width().height(360.0).rounded_large())
        .build()
    })
}

crate::view::element_view!(
    /// What [`lightbox`] returns.
    LightboxView
);

/// An image viewer in a dialog: click outside or press Escape to close.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let photo: Signal<ImageSource> = todo!();
/// # let open = signal(false);
/// ui! {
///     lightbox(open, move || photo.get())
/// }
/// # }; }
/// ```
///
/// Without the macro:
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let photo: Signal<ImageSource> = todo!();
/// # let open = signal(false);
/// lightbox(open, move || photo.get())
/// # }; }
/// ```
pub fn lightbox(open: Signal<bool>, source: impl Fn() -> ImageSource + 'static) -> LightboxView {
    LightboxView::new(move || {
        let source = Rc::new(source);
        crate::view::View::build(modal(open, move || {
            let source = source.clone();
            let window = crate::window::current_window_handle();
            // 760 x 480 px, or what a smaller window has room for.
            column((image_viewer(move || source()),)).style(move |s| {
                s.size(
                    crate::window::fit_width(window, 760.0, 16.0),
                    crate::window::fit_height(window, 480.0, 16.0),
                )
                .padding(8.0)
            })
        }))
    })
}
