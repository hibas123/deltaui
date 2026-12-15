//! Standalone counterparts to benchmarks/html_compare/index.html.

use deltaui::low_level::with_tree;
use deltaui::prelude::*;
use wasm_bindgen::{JsValue, closure::Closure};

#[derive(Clone, Copy)]
enum Scenario {
    Inventory(usize),
    Messages,
    Forms,
    #[cfg(feature = "html-bench-tiles")]
    VirtualForms,
    #[cfg(feature = "html-bench-tiles")]
    FormTiles,
    #[cfg(feature = "html-bench-tiles")]
    RetainedForms(bool),
    LiveTiles,
}

pub fn run_if_requested() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let search = window.location().search().unwrap_or_default();
    let scenario = search.trim_start_matches('?').split('&').find_map(|part| {
        match part.strip_prefix("compare=")? {
            "inventory" => Some(Scenario::Inventory(250)),
            "inventory-large" => Some(Scenario::Inventory(2500)),
            "messages" => Some(Scenario::Messages),
            "forms" => Some(Scenario::Forms),
            #[cfg(feature = "html-bench-tiles")]
            "forms-virtual" => Some(Scenario::VirtualForms),
            #[cfg(feature = "html-bench-tiles")]
            "forms-tiles" => Some(Scenario::FormTiles),
            #[cfg(feature = "html-bench-tiles")]
            "forms-retained-live" => Some(Scenario::RetainedForms(false)),
            #[cfg(feature = "html-bench-tiles")]
            "forms-retained" => Some(Scenario::RetainedForms(true)),
            "live-tiles" => Some(Scenario::LiveTiles),
            _ => None,
        }
    });
    let Some(scenario) = scenario else {
        return false;
    };
    let mut theme = Theme::light();
    theme.background = rgb(241, 245, 249);
    theme.text = rgb(21, 32, 52);
    theme.scrollbar.thumb = Some(if search.split('&').any(|p| p == "bars=on") {
        rgba(30, 80, 145, 115)
    } else {
        Color::TRANSPARENT
    });
    deltaui::set_theme(theme);
    deltaui::App::new("HTML comparison")
        .run(move || {
            page(
                scenario,
                search.split('&').any(|part| {
                    matches!(
                        part,
                        "quad=on"
                            | "quad=off"
                            | "quad=subpixel"
                            | "quad=layers"
                            | "quad=mixed"
                            | "quad=single"
                    )
                }),
                search.split('&').any(|part| part == "livecards=on"),
            )
        })
        .unwrap();
    true
}

fn page(scenario: Scenario, quad_comparison: bool, _live_cards: bool) -> impl View {
    let (title, body, tick) = match scenario {
        Scenario::Inventory(count) => (
            "Inventory",
            virtual_list(move || count, inventory_row).build(),
            None,
        ),
        Scenario::Messages => ("Messages", virtual_list(|| 1000, message_row).build(), None),
        Scenario::Forms => (
            "Account settings",
            scroll(column((0..40).map(form_section).collect::<Vec<_>>()).style(|s| s.gap(0.0)))
                .build(),
            None,
        ),
        #[cfg(feature = "html-bench-tiles")]
        Scenario::VirtualForms => (
            "Account settings",
            virtual_list(|| 40, form_section).build(),
            None,
        ),
        #[cfg(feature = "html-bench-tiles")]
        Scenario::FormTiles => ("Account settings", form_tiles().build(), None),
        #[cfg(feature = "html-bench-tiles")]
        Scenario::RetainedForms(cached) => {
            if cached {
                register_tile_stats(deltaui::low_level::bench_raster_cache_stats);
            }
            let rows = (0..40)
                .map(move |i| retained_form(i, cached, _live_cards && matches!(i, 2 | 5)))
                .collect::<Vec<_>>();
            (
                "Account settings",
                scroll(column(rows).style(|s| s.gap(0.0))).build(),
                None,
            )
        }
        Scenario::LiveTiles => {
            let tiles = (0..96).map(|i| signal((i * 13) % 100)).collect::<Vec<_>>();
            let body = live_tiles(&tiles).build();
            ("Live metrics", body, Some(tiles))
        }
    };
    let viewport = body.id();
    let mut last_tick = 0;
    let step = Closure::<dyn FnMut(f64, u32) -> f64>::new(move |offset, target_tick| {
        if let Some(tiles) = &tick {
            let changed = last_tick < target_tick;
            while last_tick < target_tick {
                last_tick += 1;
                batch(|| {
                    for j in 0..24 {
                        let i = (last_tick as usize * 7 + j) % tiles.len();
                        tiles[i].set((i * 13 + last_tick as usize * 3) % 100);
                    }
                });
            }
            if changed {
                spawn_local(async {});
            }
            return f64::from(last_tick);
        }
        let (moved, actual) = with_tree(|tree| {
            if !tree.exists(viewport) {
                return (false, 0.0);
            }
            let moved = tree.scroll_to(viewport, 0.0, offset);
            (moved, tree.scroll_offset(viewport).1)
        });
        if moved {
            // This call came directly from JS, outside the host's input pump.
            spawn_local(async {});
        }
        actual
    });
    let frames = Closure::<dyn Fn() -> f64>::new(|| deltaui::frames_painted() as f64);
    let window = web_sys::window().unwrap();
    js_sys::Reflect::set(
        &window,
        &JsValue::from_str("__comparisonStep"),
        step.as_ref(),
    )
    .unwrap();
    // The standalone benchmark page owns the callback for the lifetime of the tab.
    step.forget();
    js_sys::Reflect::set(
        &window,
        &JsValue::from_str("__comparisonDraws"),
        frames.as_ref(),
    )
    .unwrap();
    frames.forget();
    #[cfg(feature = "html-bench-tiles")]
    if quad_comparison {
        let stats = Closure::<dyn Fn() -> js_sys::Array>::new(|| {
            let (total, direct, render_ms) = deltaui::low_level::bench_quad_stats();
            [total as f64, direct as f64, render_ms]
                .into_iter()
                .map(JsValue::from_f64)
                .collect()
        });
        js_sys::Reflect::set(
            &window,
            &JsValue::from_str("__comparisonQuadStats"),
            stats.as_ref(),
        )
        .unwrap();
        stats.forget();
        let fallbacks = Closure::<dyn Fn() -> js_sys::Object>::new(|| {
            let counts = js_sys::Object::new();
            for (reason, count) in deltaui::low_level::bench_quad_fallbacks() {
                js_sys::Reflect::set(&counts, &reason.into(), &JsValue::from_f64(count as f64))
                    .unwrap();
            }
            counts
        });
        js_sys::Reflect::set(&window, &"__quadFallbacks".into(), fallbacks.as_ref()).unwrap();
        fallbacks.forget();
    }
    let heading = place(UnitPoint::LEFT, text(title).font_size(18.0).bold()).style(|s| {
        s.height(48.0)
            .padding_xy(12.0, 0.0)
            .fill_width()
            .background(Color::WHITE)
    });
    let heading = if quad_comparison {
        cached_scroll_section(heading)
            .style(|s| s.height(48.0).fill_width().background(Color::WHITE))
            .build()
    } else {
        heading.build()
    };
    column((heading, body.flex(1.0).style(|s| s.fill_width())))
        .style(|s| s.gap(0.0).fill_width().fill_height())
}

fn inventory_row(i: usize) -> impl View {
    let stock = (i * 17) % 100;
    let category = ["Accessories", "Office", "Hardware", "Supplies"][i % 4];
    let status = if stock < 25 { "Low stock" } else { "In stock" };
    container(
        row((
            center(text(format!("{:02}", i % 100)).font_size(13.0).bold()).style(|s| {
                s.size(38.0, 38.0)
                    .radius(9.0)
                    .background(rgb(219, 234, 254))
                    .color(rgb(29, 78, 216))
            }),
            column((
                text(format!("Item {:04}", i + 1)).font_size(15.0).bold(),
                text(format!("{category} · SKU-{:05}", 10000 + i)).font_size(12.0),
                container(empty().style(move |s| {
                    s.size(stock as f64, 4.0)
                        .background(rgb(37, 99, 235))
                        .radius(2.0)
                }))
                .style(|s| {
                    s.size(100.0, 4.0)
                        .background(rgb(226, 232, 240))
                        .radius(2.0)
                }),
            ))
            .flex(1.0)
            .style(|s| s.gap(3.0)),
            container(text(status).font_size(12.0)).style(move |s| {
                s.padding_xy(7.0, 3.0)
                    .radius(10.0)
                    .background(if stock < 25 {
                        rgb(254, 243, 199)
                    } else {
                        rgb(220, 252, 231)
                    })
            }),
        ))
        .align(Align::Center)
        .style(|s| {
            s.gap(10.0)
                .height(72.0)
                .fill_width()
                .padding_xy(10.0, 0.0)
                .radius(10.0)
                .border(1.0, rgb(226, 232, 240))
                .background(Color::WHITE)
        }),
    )
    .style(|s| {
        s.height(80.0)
            .fill_width()
            .padding_each(4.0, 12.0, 4.0, 12.0)
    })
}

fn message_row(i: usize) -> impl View {
    let name = ["Ada", "Grace", "Linus", "Alan"][i % 4];
    row((
        center(text(name[..1].to_owned()).font_size(13.0).bold()).style(|s| {
            s.size(32.0, 32.0)
                .radius(16.0)
                .background(rgb(219, 234, 254))
        }),
        column((
            text(format!("{name} · Conversation {}", i + 1))
                .font_size(14.0)
                .bold(),
            text("The latest update is ready to review.").font_size(12.0),
        ))
        .flex(1.0)
        .style(|s| s.gap(3.0)),
        text(format!("{:02}:{:02}", i % 24, (i * 7) % 60)).font_size(12.0),
    ))
    .align(Align::Center)
    .style(|s| {
        s.height(56.0)
            .fill_width()
            .gap(10.0)
            .padding_xy(12.0, 0.0)
            .border_each(0.0, 0.0, 1.0, 0.0, rgb(226, 232, 240))
            .background(Color::WHITE)
    })
}

fn form_section(index: usize) -> impl View {
    container(form_card(index)).style(|s| {
        s.height(200.0)
            .fill_width()
            .padding_each(4.0, 12.0, 4.0, 12.0)
    })
}

#[cfg(feature = "html-bench-tiles")]
fn retained_form(index: usize, cached: bool, live: bool) -> impl View {
    let child = form_card(index);
    let section = if cached {
        cached_scroll_section(child)
    } else {
        container(child).clip()
    };
    section.style(move |s| {
        s.height(200.0)
            .fill_width()
            .padding_each(4.0, 12.0, 4.0, 12.0)
            .background(if live {
                Color::TRANSPARENT
            } else {
                theme().background
            })
    })
}

fn form_card(index: usize) -> impl View {
    let account = index + 1;
    let name = signal(format!("User {account:02}"));
    let email = signal(format!("u{account:02}@example.com"));
    let role = signal(index % 3);
    let volume = signal(((index * 17) % 101) as f64);
    let notified = signal(index.is_multiple_of(2));

    column((
        text(format!("Account {account:02}")).font_size(15.0).bold(),
        uniform_grid(2, 2)
            .cell(
                0,
                0,
                field("Name", text_input(name).style(|s| s.height(32.0))),
            )
            .cell(
                1,
                0,
                field(
                    "Email",
                    text_input(email)
                        .kind(InputKind::Email)
                        .style(|s| s.height(32.0)),
                ),
            )
            .cell(
                0,
                1,
                field(
                    "Role",
                    dropdown(role, DropdownOption::indexed(["Viewer", "Editor", "Admin"]))
                        .style(|s| s.height(32.0)),
                ),
            )
            .cell(
                1,
                1,
                field(
                    "Volume",
                    slider(volume, 0.0..=100.0)
                        .step(1.0)
                        .style(|s| s.height(32.0)),
                ),
            )
            .style(|s| s.height(112.0).gap(8.0).fill_width()),
        checkbox(notified, "Email notifications"),
    ))
    .style(|s| {
        s.height(192.0)
            .fill_width()
            .padding(10.0)
            .gap(8.0)
            .radius(10.0)
            .border(1.0, rgb(226, 232, 240))
            .background(Color::WHITE)
    })
}

#[cfg(feature = "html-bench-tiles")]
fn register_tile_stats(stats: impl Fn() -> (u64, u64, usize) + 'static) {
    let read = Closure::<dyn Fn() -> js_sys::Array>::new(move || {
        let (hits, misses, bytes) = stats();
        [hits as f64, misses as f64, bytes as f64]
            .into_iter()
            .map(JsValue::from_f64)
            .collect()
    });
    js_sys::Reflect::set(
        &web_sys::window().unwrap(),
        &JsValue::from_str("__comparisonTileStats"),
        read.as_ref(),
    )
    .unwrap();
    read.forget();
}

#[cfg(feature = "html-bench-tiles")]
fn form_tiles() -> impl View {
    use std::{
        cell::{Cell, RefCell},
        collections::VecDeque,
        rc::Rc,
    };

    // Keep an explicit memory bound for cached RGBA8 pixels.
    const BUDGET: usize = 48 * 1024 * 1024;
    let window = web_sys::window().unwrap();
    let width = window
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0)
        .round()
        .max(1.0) as u32;
    let ratio = window.device_pixel_ratio().max(1.0);
    let cache = Rc::new(RefCell::new(VecDeque::<(usize, ImageSource, usize)>::new()));
    let counts = Rc::new(Cell::new((0_u32, 0_u32)));
    register_tile_stats({
        let cache = cache.clone();
        let counts = counts.clone();
        move || {
            let (hits, misses) = counts.get();
            let bytes = cache
                .borrow()
                .iter()
                .map(|(.., bytes)| bytes)
                .sum::<usize>();
            (u64::from(hits), u64::from(misses), bytes)
        }
    });
    virtual_list(
        || 40,
        move |i| {
            let source = {
                let mut cache = cache.borrow_mut();
                let (hits, misses) = counts.get();
                if let Some(position) = cache.iter().position(|(index, ..)| *index == i) {
                    counts.set((hits + 1, misses));
                    let entry = cache.remove(position).unwrap();
                    let source = entry.1.clone();
                    cache.push_back(entry);
                    source
                } else {
                    counts.set((hits, misses + 1));
                    let (source, bytes) = rasterize_form_section(i, width, ratio);
                    if bytes <= BUDGET {
                        let mut used: usize = cache.iter().map(|(.., bytes)| bytes).sum();
                        while used + bytes > BUDGET {
                            used -= cache.pop_front().unwrap().2;
                        }
                        cache.push_back((i, source.clone(), bytes));
                    }
                    source
                }
            };
            image(move || source.clone()).style(|s| s.height(200.0).fill_width())
        },
    )
}

#[cfg(feature = "html-bench-tiles")]
fn rasterize_form_section(index: usize, width: u32, ratio: f64) -> (ImageSource, usize) {
    use deltaui::imaging::record::Scene;

    let owner = Owner::new_root();
    let root = owner.with(|| form_section(index).build());
    let mut scene = Scene::new();
    with_tree(|tree| {
        let win = tree.new_window(root.id(), (width as f32, 200.0), ratio, rgb(241, 245, 249));
        tree.frame_into(win, ratio, &mut scene);
        tree.close_window(win);
    });
    owner.dispose();
    let w = (f64::from(width) * ratio).round() as u32;
    let h = (200.0 * ratio).round() as u32;
    let pixels = deltaui::low_level::bench_raster(&scene, w, h);
    let bytes = pixels.len();
    (ImageSource::from_rgba8(w, h, pixels), bytes)
}

fn live_tiles(tiles: &[Signal<usize>]) -> impl View {
    column(
        tiles
            .chunks(8)
            .enumerate()
            .map(|(r, values)| {
                row(values
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(c, value)| {
                        column((
                            text(format!("Metric {}", r * 8 + c + 1)).font_size(10.0),
                            text(move || format!("{:02}", value.get()))
                                .font_size(15.0)
                                .bold(),
                        ))
                        .flex(1.0)
                        .style(move |s| {
                            s.min_width(0.0)
                                .height(44.0)
                                .gap(1.0)
                                .padding_xy(3.0, 4.0)
                                .radius(6.0)
                                .background(if value.get() >= 50 {
                                    rgb(219, 234, 254)
                                } else {
                                    Color::WHITE
                                })
                        })
                    })
                    .collect::<Vec<_>>())
                .style(|s| s.fill_width().gap(4.0))
            })
            .collect::<Vec<_>>(),
    )
    .style(|s| s.padding(8.0).gap(4.0).fill_width())
}
