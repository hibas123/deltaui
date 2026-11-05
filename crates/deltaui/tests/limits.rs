//! Layout and painting fixes from the launcher feedback (DELTAUI_LIMITS.md).

use std::collections::HashSet;

use deltaui::prelude::*;
use deltaui::terminal;
use deltaui::testing::Harness;
use deltaui::{AppState, app_state, on_pause, on_resume};

fn distinct_colors(h: &mut Harness) -> usize {
    h.pump();
    h.render()
        .pixels()
        .map(|p| p.0)
        .collect::<HashSet<_>>()
        .len()
}

#[test]
fn an_empty_text_input_paints_its_placeholder() {
    let with = distinct_colors(&mut Harness::with_size(300, 60, || {
        text_input(signal(String::new())).placeholder("Search apps")
    }));
    let without = distinct_colors(&mut Harness::with_size(300, 60, || {
        text_input(signal(String::new()))
    }));
    assert!(
        with > without,
        "{with} colors with a placeholder, {without} without"
    );
}

#[test]
fn an_empty_text_area_paints_its_placeholder() {
    let with = distinct_colors(&mut Harness::with_size(300, 120, || {
        text_area(signal(String::new())).placeholder("Notes")
    }));
    let without = distinct_colors(&mut Harness::with_size(300, 120, || {
        text_area(signal(String::new()))
    }));
    assert!(
        with > without,
        "{with} colors with a placeholder, {without} without"
    );
}

#[test]
fn a_zstack_gives_a_long_page_the_size_of_the_window() {
    let h = Harness::with_size(420, 420, || {
        zstack((
            spacer(),
            column((
                text("header"),
                scroll(column(
                    (0..100)
                        .map(|i| text(format!("row {i}")))
                        .collect::<Vec<_>>(),
                ))
                .style(|s| s.fill_height()),
            ))
            .style(|s| s.fill_height()),
        ))
    });
    let list = h.scrollers()[0];
    assert!(h.scroll_max(list).1 > 0.0);
    assert_eq!(h.rect_of(list).y1, 420.0);
}

#[test]
fn an_empty_column_lays_out_to_zero_size() {
    let h = Harness::with_size(100, 100, || column(()));
    drop(h);
}

#[test]
fn app_state_follows_window_focus_and_on_resume_fires_on_return() {
    let resumed = std::rc::Rc::new(std::cell::Cell::new(0));
    let paused = std::rc::Rc::new(std::cell::Cell::new(0));
    let (r, p) = (resumed.clone(), paused.clone());
    let mut h = Harness::with_size(100, 100, move || {
        on_resume({
            let r = r.clone();
            move || r.set(r.get() + 1)
        });
        on_pause({
            let p = p.clone();
            move || p.set(p.get() + 1)
        });
        spacer()
    });
    h.set_window_focus(true);
    h.pump();
    assert_eq!(app_state().get_untracked(), AppState::Foreground);
    h.set_window_focus(false);
    h.pump();
    assert_eq!(app_state().get_untracked(), AppState::Background);
    assert_eq!((resumed.get(), paused.get()), (0, 1));
    h.set_window_focus(true);
    h.pump();
    assert_eq!(app_state().get_untracked(), AppState::Foreground);
    assert_eq!((resumed.get(), paused.get()), (1, 1));
}

fn per_row(width: u32) -> usize {
    let h = Harness::with_size(width, 400, || {
        auto_grid(
            80.0,
            (0..12)
                .map(|i| text(format!("item{i}")).style(|s| s.fill_width()))
                .collect::<Vec<_>>(),
        )
        .style(|s| s.gap(0.0))
    });
    let first_y = h.rect_of(h.find_text("item0").unwrap()).y0;
    (0..12)
        .filter(|i| h.rect_of(h.find_text(&format!("item{i}")).unwrap()).y0 == first_y)
        .count()
}

#[test]
fn an_auto_grid_fits_as_many_columns_as_the_width_allows() {
    assert_eq!(per_row(340), 4);
    assert_eq!(per_row(260), 3);
}

#[test]
fn terminal_input_signal_suggestions_and_history() {
    let input = signal(String::new());
    let submitted = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let sub = submitted.clone();
    let mut h = Harness::with_size(400, 300, move || {
        terminal(Vec::new)
            .height_fill()
            .input(input)
            .suggestions(|typed| {
                ["help", "history"]
                    .iter()
                    .filter(|c| c.starts_with(typed))
                    .map(|c| c.to_string())
                    .collect()
            })
            .on_submit(move |c| sub.borrow_mut().push(c))
            .style(|s| s.fill_height())
    });
    h.pump();
    assert!(h.find_text("help").is_some() && h.find_text("history").is_some());
    h.click(h.find_text("help").unwrap());
    h.pump();
    assert_eq!(input.get_untracked(), "help");
    assert!(
        h.find_text("history").is_none(),
        "suggestions follow the input"
    );
    h.press_key(deltaui::NamedKey::Enter);
    h.pump();
    assert_eq!(*submitted.borrow(), ["help"]);
    assert_eq!(input.get_untracked(), "");
    h.press_key(deltaui::NamedKey::ArrowUp);
    h.pump();
    assert_eq!(input.get_untracked(), "help");
    h.press_key(deltaui::NamedKey::ArrowDown);
    h.pump();
    assert_eq!(input.get_untracked(), "");
}

fn drag_over_a_list(touch: bool, to: (f64, f64)) -> (usize, f64) {
    let events = std::rc::Rc::new(std::cell::Cell::new(0));
    let counter = events.clone();
    let mut h = Harness::with_size(300, 300, move || {
        container(scroll(column(
            (0..100)
                .map(|i| text(format!("row {i}")))
                .collect::<Vec<_>>(),
        )))
        .on_drag(move |_| counter.set(counter.get() + 1))
    });
    h.pump();
    let list = h.scrollers()[0];
    let from = (150.0, 100.0);
    if touch {
        h.touch_down(1, from);
        for i in 1..=8 {
            let f = i as f64 / 8.0;
            h.touch_move(
                1,
                (from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f),
            );
        }
        h.touch_up(1, to);
    } else {
        h.drag(from, to, 8);
    }
    h.pump();
    (events.get(), h.scroll_offset(list).1)
}

#[test]
fn a_drag_across_a_scroll_area_reaches_the_gesture_around_it() {
    for touch in [false, true] {
        let (events, scrolled) = drag_over_a_list(touch, (40.0, 100.0));
        assert!(
            events > 0,
            "touch={touch}: the horizontal drag was swallowed"
        );
        assert_eq!(scrolled, 0.0);
    }
    // Along the scroll axis a finger scrolls the list and the page does not move.
    let (events, scrolled) = drag_over_a_list(true, (150.0, 40.0));
    assert_eq!(events, 0);
    assert!(scrolled > 0.0);
}

fn red_box(offset: Signal<f64>, alpha: Signal<f32>) -> impl View {
    container(empty().style(|s| s.size(40.0, 40.0).background(deltaui::rgb(255, 0, 0))))
        .style(move |s| s.translate(offset.get(), 0.0).opacity(alpha.get()))
        .style(|s| s.size(40.0, 40.0))
}

fn pixel(h: &mut Harness, x: u32, y: u32) -> [u8; 4] {
    h.pump();
    h.render().get_pixel(x, y).0
}

#[test]
fn translate_and_opacity_move_and_fade_a_node_without_layout() {
    let (offset, alpha) = (signal(0.0), signal(1.0f32));
    let mut h = Harness::with_size(200, 100, move || {
        row((red_box(offset, alpha), spacer())).style(|s| s.padding(0.0))
    });
    let at_start = pixel(&mut h, 20, 50);
    assert_eq!(at_start[0], 255);
    offset.set(100.0);
    let moved = pixel(&mut h, 120, 50);
    assert_eq!((moved[0], moved[1]), (255, 0), "drawn at the new place");
    assert_ne!(pixel(&mut h, 20, 50), at_start, "and gone from the old one");
    alpha.set(0.5);
    let faded = pixel(&mut h, 120, 50);
    assert!(
        faded[0] > 90 && faded[0] < 200,
        "half transparent over the background: {faded:?}"
    );
    // Idle: no frames are painted.
    h.pump();
    let before = deltaui::frames_painted();
    h.pump();
    assert_eq!(deltaui::frames_painted(), before);
}

#[test]
fn a_translated_button_is_clicked_where_it_is_drawn() {
    let clicks = signal(0);
    let mut h = Harness::with_size(300, 100, move || {
        row((
            button("Go")
                .on_click(move || clicks.update(|c| *c += 1))
                .style(|s| s.translate(150.0, 0.0)),
            spacer(),
        ))
    });
    h.pump();
    let at = h.rect_of(h.find_text("Go").unwrap()).center();
    h.click_at((at.x + 150.0, at.y));
    assert_eq!(clicks.get_untracked(), 1);
    h.click_at(at);
    assert_eq!(clicks.get_untracked(), 1, "the old place is empty now");
}

#[test]
fn a_tinted_image_keeps_its_shape_and_takes_the_color() {
    // Left half opaque red, right half transparent.
    let mut pixels = Vec::new();
    for _y in 0..20 {
        for x in 0..20 {
            pixels.extend_from_slice(if x < 10 {
                &[255, 0, 0, 255]
            } else {
                &[0, 0, 0, 0]
            });
        }
    }
    let tint = signal(deltaui::rgb(0, 255, 255));
    let source = ImageSource::from_rgba8(20, 20, pixels);
    let mut h = Harness::with_size(20, 20, move || {
        image(move || source.clone())
            .fit(Fit::Stretch)
            .tint_with(move || tint.get())
    });
    let inside = pixel(&mut h, 4, 10);
    assert_eq!(
        (inside[0], inside[1], inside[2]),
        (0, 255, 255),
        "the opaque part is cyan"
    );
    let outside = pixel(&mut h, 15, 10);
    assert_ne!(
        (outside[1], outside[2]),
        (255, 255),
        "the transparent part stays background"
    );
    tint.set(deltaui::rgb(255, 0, 255));
    let changed = pixel(&mut h, 4, 10);
    assert_eq!(
        (changed[0], changed[1], changed[2]),
        (255, 0, 255),
        "a new color repaints"
    );
}

#[test]
fn text_glow_colors_pixels_outside_the_glyphs() {
    let build = |glow: bool| {
        move || {
            container(text("HELLO").style(move |s| {
                let s = s.color(deltaui::rgb(255, 255, 255));
                if glow {
                    s.text_glow(8.0, deltaui::rgb(0, 255, 255))
                } else {
                    s
                }
            }))
            .style(|s| s.padding(20.0))
        }
    };
    let mut plain = Harness::with_size(160, 80, build(false));
    let mut glowing = Harness::with_size(160, 80, build(true));
    let rect = glowing.rect_of(glowing.find_text("HELLO").unwrap());
    glowing.pump();
    plain.pump();
    let (with, without) = (glowing.render(), plain.render());
    let outside = |x: u32, y: u32| {
        let (x, y) = (f64::from(x), f64::from(y));
        x < rect.x0 || x >= rect.x1 || y < rect.y0 || y >= rect.y1
    };
    let glowed = with
        .enumerate_pixels()
        .filter(|(x, y, p)| outside(*x, *y) && *p != without.get_pixel(*x, *y))
        .count();
    assert!(
        glowed > 50,
        "only {glowed} pixels outside the text's box changed"
    );
}

#[test]
fn removing_a_pull_to_refresh_area_during_the_settle_does_not_panic() {
    let page = signal(0);
    let mut h = Harness::with_size(300, 300, move || {
        dynamic(
            move || page.get(),
            move |p| {
                if p == 0 {
                    scroll(column((
                        button("Open").on_click(move || page.set(1)),
                        container(text("filler")).style(|s| s.height(1000.0)),
                    )))
                    .pull_to_refresh(|| {}, || false)
                    .into_any()
                } else {
                    text("Other page").into_any()
                }
            },
        )
    });
    h.pump();
    let at = h.center_of(h.find_text("Open").unwrap());
    h.touch_down(1, at);
    h.touch_up(1, at);
    h.pump_settled();
    // Let the settle animation tick a few times after the area is gone.
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.pump();
    }
    assert!(h.find_text("Other page").is_some());
}

#[test]
fn a_dynamic_keeps_its_grid_cell_when_it_rebuilds() {
    let mode = signal(0);
    let mut h = Harness::with_size(300, 200, move || {
        grid([Track::Percent(100.0)], [Track::Percent(100.0)])
            .cell(
                0,
                0,
                dynamic(
                    move || mode.get(),
                    |m| {
                        canvas(move |_, _| {
                            let _ = m;
                        })
                        .style(|s| s.fill_width().fill_height())
                    },
                )
                .style(|s| s.fill_width().fill_height()),
            )
            .cell(0, 0, text("on top"))
    });
    h.pump();
    let top = |h: &Harness| h.rect_of(h.find_tag("canvas")[0]).y0;
    assert_eq!(top(&h), 0.0);
    mode.set(1);
    h.pump();
    assert_eq!(top(&h), 0.0, "the rebuilt layer moved out of its cell");
}

#[test]
fn a_sized_async_image_keeps_its_size() {
    let pixels = vec![255u8; 56 * 56 * 4];
    let source = deltaui::ImageSource::from_rgba8(56, 56, pixels);
    let mut h = Harness::with_size(300, 100, move || {
        let source = source.clone();
        row((
            image_async(move || async move { Ok(source) }).style(|s| s.size(28.0, 28.0)),
            text("label"),
        ))
    });
    h.pump();
    h.pump();
    let label = h.rect_of(h.find_text("label").unwrap());
    assert!(
        label.x0 < 40.0,
        "the label starts at {}, so the image took its pixel size",
        label.x0
    );
}
