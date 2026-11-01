//! Benchmark: a dense dashboard with a lot of data, for hunting performance problems. Only in
//! builds with the `bench` feature (`cargo run -p gallery --features bench`).
//!
//! Everything is sized by the controls at the top: the rows of the big list, the cells of the
//! heat map, and how often the live data changes. With live updates on, every tick rewrites the
//! charts, the KPI tiles, the heat map, the list's load bars and the event log at once.

use super::*;
use deltaui::masonry::kurbo::{BezPath, Line, Point, Rect, Stroke};
use std::collections::HashSet;
use std::rc::Rc;

/// A small xorshift generator: every run sees the same data.
#[derive(Clone, Copy)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// In `0.0..1.0`.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

const FIRST: [&str; 16] = [
    "Ada",
    "Grace",
    "Linus",
    "Margaret",
    "Ken",
    "Barbara",
    "Dennis",
    "Frances",
    "Alan",
    "Radia",
    "Edsger",
    "Hedy",
    "John",
    "Katherine",
    "Niklaus",
    "Sophie",
];
const LAST: [&str; 16] = [
    "Lovelace", "Hopper", "Torvalds", "Hamilton", "Thompson", "Liskov", "Ritchie", "Allen",
    "Turing", "Perlman", "Dijkstra", "Lamarr", "Backus", "Johnson", "Wirth", "Wilson",
];
const TEAMS: [&str; 8] = [
    "Platform", "Design", "Mobile", "Data", "Security", "Growth", "Support", "Infra",
];
const TAGS: [&str; 10] = [
    "rust", "oncall", "remote", "lead", "intern", "mentor", "gpu", "web", "android", "a11y",
];
const PRODUCTS: [&str; 8] = [
    "Keyboard",
    "Monitor",
    "Laptop",
    "Headset",
    "Dock",
    "Webcam",
    "Chair",
    "Desk lamp",
];

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Online,
    Away,
    Busy,
    Offline,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Status::Online => "online",
            Status::Away => "away",
            Status::Busy => "busy",
            Status::Offline => "offline",
        }
    }
}

#[derive(Clone, PartialEq)]
struct Person {
    name: String,
    email: String,
    team: &'static str,
    tags: Vec<&'static str>,
    status: Status,
    score: u32,
}

fn make_people(count: usize) -> Vec<Person> {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    (0..count)
        .map(|i| {
            let (first, last) = (rng.pick(&FIRST), rng.pick(&LAST));
            let tags = (0..rng.below(4)).map(|_| rng.pick(&TAGS)).collect();
            Person {
                name: format!("{first} {last}"),
                email: format!(
                    "{}.{}{i}@example.com",
                    first.to_lowercase(),
                    last.to_lowercase()
                ),
                team: rng.pick(&TEAMS),
                tags,
                status: rng.pick(&[Status::Online, Status::Away, Status::Busy, Status::Offline]),
                score: rng.below(10_000) as u32,
            }
        })
        .collect()
}

#[derive(Clone, PartialEq)]
struct Order {
    id: u32,
    customer: String,
    product: &'static str,
    quantity: u32,
    cents: u64,
    status: &'static str,
}

fn make_orders(count: usize) -> Vec<Order> {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    (0..count)
        .map(|i| {
            let quantity = 1 + rng.below(20) as u32;
            Order {
                id: 100_000 + i as u32,
                customer: format!("{} {}", rng.pick(&FIRST), rng.pick(&LAST)),
                product: rng.pick(&PRODUCTS),
                quantity,
                cents: quantity as u64 * (500 + rng.below(50_000) as u64),
                status: rng.pick(&["paid", "shipped", "refunded", "open", "cancelled"]),
            }
        })
        .collect()
}

/// Children of a tree path: eight per level, five levels deep.
fn tree_children(path: &String) -> Vec<String> {
    if path.matches('/').count() >= 5 {
        return Vec::new();
    }
    (0..8).map(|i| format!("{path}/node {i}")).collect()
}

const SERIES: usize = 8;
const POINTS: usize = 600;
const KPIS: usize = 12;
const KPI_POINTS: usize = 60;
const LOG_LINES: usize = 1000;
const ORDERS: usize = 20_000;

fn palette(i: usize) -> Color {
    [
        rgb(0x4e, 0x79, 0xa7),
        rgb(0xf2, 0x8e, 0x2b),
        rgb(0xe1, 0x57, 0x59),
        rgb(0x76, 0xb7, 0xb2),
        rgb(0x59, 0xa1, 0x4f),
        rgb(0xed, 0xc9, 0x48),
        rgb(0xb0, 0x7a, 0xa1),
        rgb(0xff, 0x9d, 0xa7),
    ][i % 8]
}

/// A random walk of `len` points in `0.0..1.0`.
fn walk(rng: &mut Rng, len: usize) -> Vec<f64> {
    let mut v = rng.unit();
    (0..len)
        .map(|_| {
            v = (v + (rng.unit() - 0.5) * 0.08).clamp(0.0, 1.0);
            v
        })
        .collect()
}

fn step(rng: &mut Rng, series: &mut Vec<f64>) {
    let last = series.last().copied().unwrap_or(0.5);
    series.remove(0);
    series.push((last + (rng.unit() - 0.5) * 0.08).clamp(0.0, 1.0));
}

/// A polyline through `values` (in `0.0..1.0`) across `rect`.
fn polyline(values: &[f64], rect: Rect) -> BezPath {
    let mut path = BezPath::new();
    let dx = rect.width() / (values.len().max(2) - 1) as f64;
    for (i, v) in values.iter().enumerate() {
        let p = Point::new(rect.x0 + i as f64 * dx, rect.y1 - v * rect.height());
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path
}

fn money(cents: u64) -> String {
    format!("{}.{:02} €", cents / 100, cents % 100)
}

/// The live data: rewritten on every tick.
#[derive(Clone, Copy)]
struct Live {
    tick: Signal<u64>,
    series: Signal<Vec<Vec<f64>>>,
    kpis: Signal<Vec<Vec<f64>>>,
    loads: Signal<Vec<f32>>,
    heat: Signal<Vec<f32>>,
    log: Signal<Vec<TerminalLine>>,
}

impl Live {
    fn new() -> Self {
        let mut rng = Rng(7);
        Live {
            tick: signal(0),
            series: signal((0..SERIES).map(|_| walk(&mut rng, POINTS)).collect()),
            kpis: signal((0..KPIS).map(|_| walk(&mut rng, KPI_POINTS)).collect()),
            loads: signal(Vec::new()),
            heat: signal(Vec::new()),
            log: signal(Vec::new()),
        }
    }

    fn step(self, rng: &mut Rng, people: &[Person]) {
        batch(|| {
            let tick = self.tick.get_untracked() + 1;
            self.tick.set(tick);
            self.series
                .update(|all| all.iter_mut().for_each(|s| step(rng, s)));
            self.kpis
                .update(|all| all.iter_mut().for_each(|s| step(rng, s)));
            // A fiftieth of the rows and a tenth of the cells change per tick.
            self.loads.update(|loads| {
                for _ in 0..loads.len() / 50 + 1 {
                    let i = rng.below(loads.len().max(1));
                    if let Some(l) = loads.get_mut(i) {
                        *l = rng.unit() as f32;
                    }
                }
            });
            self.heat.update(|heat| {
                for _ in 0..heat.len() / 10 + 1 {
                    let i = rng.below(heat.len().max(1));
                    if let Some(h) = heat.get_mut(i) {
                        *h = rng.unit() as f32;
                    }
                }
            });
            if !people.is_empty() {
                self.log.update(|log| {
                    // The log is full from the first tick on: a page that keeps growing for the
                    // first LOG_LINES ticks (16 s) gets slower and bigger while it is measured.
                    let missing = LOG_LINES.saturating_sub(log.len());
                    let backfill: Vec<_> = (0..missing)
                        .map(|n| log_line(rng, &format!("-{}", missing - n), people))
                        .collect();
                    log.splice(0..0, backfill);
                    log.push(log_line(rng, &tick.to_string(), people));
                    if log.len() > LOG_LINES {
                        log.drain(..log.len() - LOG_LINES);
                    }
                });
            }
        });
    }
}

/// One random line of the event log.
fn log_line(rng: &mut Rng, tick: &str, people: &[Person]) -> TerminalLine {
    let who = &people[rng.below(people.len())];
    match rng.below(6) {
        0 => TerminalLine::warning(format!("[{tick}] {} is slow to respond", who.name)),
        1 => TerminalLine::error(format!("[{tick}] request by {} failed", who.email)),
        2 => TerminalLine::success(format!("[{tick}] {} deployed {}", who.name, who.team)),
        _ => TerminalLine::output(format!(
            "[{tick}] {} scored {} in {}",
            who.name, who.score, who.team
        )),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    None,
    Name,
    Score,
}

fn kpi_tile(live: Live, i: usize) -> impl View {
    let names = [
        "Requests",
        "Latency",
        "Errors",
        "CPU",
        "Memory",
        "Disk",
        "Users",
        "Sessions",
        "Queue",
        "Cache hits",
        "Builds",
        "Deploys",
    ];
    let last = move || live.kpis.with(|k| k[i].last().copied().unwrap_or(0.0));
    let delta = move || {
        live.kpis.with(|k| {
            let s = &k[i];
            s[s.len() - 1] - s[s.len() - 2]
        })
    };
    let spark = move |p: &mut deltaui::masonry::imaging::Painter<'_>,
                      size: deltaui::masonry::kurbo::Size| {
        let rect = Rect::from_origin_size(Point::ZERO, size).inset(-2.0);
        live.kpis.with(|k| {
            p.stroke(polyline(&k[i], rect), &Stroke::new(1.5), palette(i))
                .draw();
        });
    };
    ui! {
        card(style: { padding: 10.0 }) {
            column(align: Align::Start) {
                style { gap: 4.0, width: 150.0 },
                row(align: Align::Center) {
                    style { gap: 6.0, fill_width },
                    text(names[i], style: { color: theme().text_muted }).clip(),
                    spacer(),
                    badge(move || format!("{:+.1}%", delta() * 100.0)),
                },
                text(move || format!("{:.0}", last() * 10_000.0)).font_size(22.0).bold(),
                deltaui::canvas(spark, style: { size: (130.0, 32.0) }),
                progress(move || Some(last())),
            }
        }
    }
}

fn chart(live: Live) -> impl View {
    let draw = move |p: &mut deltaui::masonry::imaging::Painter<'_>,
                     size: deltaui::masonry::kurbo::Size| {
        let t = theme();
        p.fill_rect(
            Rect::from_origin_size(Point::ZERO, size),
            t.input_background,
        );
        let thin = Stroke::new(1.0);
        for i in 1..10 {
            let y = size.height * i as f64 / 10.0;
            p.stroke(Line::new((0.0, y), (size.width, y)), &thin, t.border)
                .draw();
        }
        let rect = Rect::from_origin_size(Point::ZERO, size).inset(-8.0);
        let line = Stroke::new(1.5);
        live.series.with(|all| {
            for (i, s) in all.iter().enumerate() {
                p.stroke(polyline(s, rect), &line, palette(i)).draw();
            }
        });
    };
    ui! {
        card(style: { padding: 8.0 }) {
            column {
                style { gap: 6.0 },
                text("{SERIES} series × {POINTS} points").bold(),
                deltaui::canvas(draw, style: { size: (cap(900.0), 240.0) }),
            }
        }
    }
}

fn person_row(
    i: usize,
    people: Signal<Rc<Vec<Person>>>,
    shown: Memo<Vec<usize>>,
    live: Live,
    starred: Signal<HashSet<usize>>,
    phone: bool,
) -> impl View {
    let id = memo(move || shown.with(|s| s.get(i).copied()));
    let person = memo(move || id.get().and_then(|id| people.with(|p| p.get(id).cloned())));
    let field = move |f: fn(&Person) -> String| {
        move || person.with(|p| p.as_ref().map(f).unwrap_or_default())
    };
    let load = move || {
        let id = id.get()?;
        live.loads.with(|l| l.get(id).map(|&v| v as f64))
    };
    let is_starred = move || id.get().is_some_and(|id| starred.with(|s| s.contains(&id)));
    let toggle = move || {
        if let Some(id) = id.get_untracked() {
            starred.update(|s| {
                if !s.remove(&id) {
                    s.insert(id);
                }
            });
        }
    };
    let tags = move || person.with(|p| p.as_ref().map(|p| p.tags.clone()).unwrap_or_default());
    let status = move || person.with(|p| p.as_ref().map(|p| p.status));
    ui! {
        row(align: Align::Center) {
            style {
                gap: 10.0,
                padding_xy: (10.0, 6.0),
                fill_width,
                when(i % 2 == 1) { background: theme().surface },
            },
            dynamic(field(|p| p.name.clone()), |name| avatar(name).size(32.0)),
            column(align: Align::Start, flex: 1.0) {
                style { gap: 2.0 },
                text(field(|p| p.name.clone())).bold().clip(),
                text(field(|p| p.email.clone()), style: { color: theme().text_muted }).clip(),
            },
            // A phone has no room for the tags, the team and the status.
            show(move || !phone, move || ui! {
                row(align: Align::Center) {
                    style { gap: 10.0 },
                    dynamic(tags, |tags| {
                        row(tags.into_iter().map(chip).collect::<Vec<_>>()).style(|s| s.gap(4.0))
                    }),
                    text(field(|p| p.team.to_string()), style: { width: 70.0, color: theme().text_muted }).clip(),
                    text(move || status().map_or("", Status::label), style: {
                        width: 56.0,
                        color: match status() {
                            Some(Status::Online) => theme().success,
                            Some(Status::Busy) => theme().danger,
                            Some(Status::Away) => theme().warning,
                            _ => theme().text_muted,
                        },
                    }),
                }
            }),
            progress(load, style: { width: if phone { 56.0 } else { 90.0 } }),
            text(field(|p| p.score.to_string()), style: { width: 44.0 }),
            button(svg_icon(ICON_STAR).style(|s| s.size(16.0, 16.0)),
                on_click: toggle,
                style: move |s| s.padding_xy(6.0, 4.0).when(is_starred(), primary_style),
            ),
        }
    }
}

fn orders_table(rows: Signal<Vec<Order>>, selected: Signal<Vec<Order>>, phone: bool) -> impl View {
    // On a phone the fixed columns shrink and two of them go, so the customer keeps some room.
    let width = |wide: f64, narrow: f64| if phone { narrow } else { wide };
    let mut table = table(move || rows.get()).column(
        table_column("Order", |o: &Order| text(format!("#{}", o.id)))
            .width(width(80.0, 64.0))
            .sort_by_key(|o: &Order| o.id),
    );
    table = table.column(
        table_column("Customer", |o: &Order| text(o.customer.clone()).clip())
            .sort_by_key(|o: &Order| o.customer.clone()),
    );
    if !phone {
        table = table
            .column(
                table_column("Product", |o: &Order| text(o.product).clip())
                    .width(100.0)
                    .sort_by_key(|o: &Order| o.product),
            )
            .column(
                table_column("Qty", |o: &Order| text(o.quantity.to_string()))
                    .width(60.0)
                    .sort_by_key(|o: &Order| o.quantity),
            );
    }
    table
        .column(
            table_column("Total", |o: &Order| text(money(o.cents)).clip())
                .width(width(100.0, 76.0))
                .sort_by_key(|o: &Order| o.cents),
        )
        .column(
            table_column("Status", |o: &Order| badge(o.status))
                .width(width(90.0, 72.0))
                .sort_by_key(|o: &Order| o.status),
        )
        .multi_selection(selected)
        .style(|s| s.height(380.0).width(cap(680.0)))
}

fn heat_map(live: Live, cells: Signal<usize>) -> impl View {
    dynamic(
        move || cells.get(),
        move |n| {
            let columns = (n as f64).sqrt().ceil().max(1.0) as usize * 2;
            let rows = n.div_ceil(columns);
            let mut grid = uniform_grid(columns, rows);
            for i in 0..n {
                let cell = container(empty()).style(move |s| {
                    let v = live.heat.with(|h| h.get(i).copied().unwrap_or(0.0));
                    s.height(12.0)
                        .radius(2.0)
                        .background(theme().accent.with_alpha(0.1 + 0.9 * v))
                });
                grid = grid.cell((i % columns) as u16, (i / columns) as u16, cell);
            }
            grid.style(move |s| s.width(cap(900.0)).gap(2.0))
        },
    )
}

/// Whether the live data starts on: the benchmarks switch it on from outside.
fn live_by_default() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.location().search().ok())
            .is_some_and(|q| q.contains("live") && !q.contains("live=0"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // `DELTAUI_LIVE=0` keeps the data off (to tell the cost of a frame from that of a tick).
        match std::env::var("DELTAUI_LIVE") {
            Ok(v) => v != "0",
            Err(_) => std::env::var_os("DELTAUI_BENCH").is_some(),
        }
    }
}

pub fn bench() -> impl View {
    let visible = crate::page_visible(crate::Page::Bench);
    // `scripts/bench-desktop.py bench` (`DELTAUI_BENCH`) measures it with the live data on, and
    // `scripts/perf.py` does with `DELTAUI_LIVE` (Android) or `?live` in the URL (web).
    let live_on = signal(live_by_default());
    let rate = signal(16u64);
    let count = signal(10_000usize);
    let cells = signal(800usize);
    let query = signal(String::new());
    let sort = signal(Sort::None);
    let starred = signal(HashSet::<usize>::new());
    let live = Live::new();

    let people = signal(Rc::new(Vec::<Person>::new()));
    effect(move || {
        let all = make_people(count.get());
        let mut rng = Rng(11);
        live.loads
            .set((0..all.len()).map(|_| rng.unit() as f32).collect());
        people.set(Rc::new(all));
    });
    effect(move || {
        let n = cells.get();
        let mut rng = Rng(13);
        live.heat.set((0..n).map(|_| rng.unit() as f32).collect());
    });
    // Filtering and sorting go over every row, on every keystroke (after the debounce).
    let shown = memo(move || {
        let query = query.get().to_lowercase();
        let sort = sort.get();
        people.with(|all| {
            let mut ids: Vec<usize> = (0..all.len())
                .filter(|&i| {
                    let p = &all[i];
                    query.is_empty()
                        || p.name.to_lowercase().contains(&query)
                        || p.team.to_lowercase().contains(&query)
                        || p.tags.iter().any(|t| t.contains(query.as_str()))
                })
                .collect();
            match sort {
                Sort::None => {}
                Sort::Name => ids.sort_by(|&a, &b| all[a].name.cmp(&all[b].name)),
                Sort::Score => ids.sort_by_key(|&i| std::cmp::Reverse(all[i].score)),
            }
            ids
        })
    });

    // One timer per rate; only the chosen one runs, and only while the page is visible.
    let rng = std::cell::RefCell::new(Rng(17));
    let rng = Rc::new(rng);
    for period in [16u64, 100, 500] {
        let visible = visible.clone();
        let rng = rng.clone();
        interval_while(
            move || visible() && live_on.get() && rate.get() == period,
            Duration::from_millis(period),
            move || people.with_untracked(|p| live.step(&mut rng.borrow_mut(), p)),
        );
    }

    let order_rows = make_orders(ORDERS);
    let order_rows = signal(order_rows);
    let selected_orders = signal(Vec::<Order>::new());
    let phone = use_window().size().width < crate::NARROW;
    let orders_table = orders_table(order_rows, selected_orders, phone);
    let tiles: Vec<_> = (0..KPIS).map(|i| kpi_tile(live, i).into_any()).collect();

    ui! {
        page("Benchmark",
            "A dense dashboard for finding performance problems: thousands of widgets, big lists, a table, a tree, charts and a log, all fed by live data. Turn on live updates and watch the FPS counter in the sidebar.") {
            column {
                style { gap: 16.0, fill_width },
                card {
                    wrap(gap: 12.0) {
                        row(align: Align::Center) {
                            style { gap: 8.0 },
                            switch(live_on),
                            text("Live updates"),
                        },
                        segmented(rate, [(16u64, "16 ms"), (100, "100 ms"), (500, "500 ms")]),
                        segmented(count, [
                            (1_000usize, "1k rows"),
                            (10_000, "10k"),
                            (100_000, "100k"),
                        ]),
                        segmented(cells, [
                            (0usize, "No cells"),
                            (800, "800"),
                            (3_000, "3000"),
                        ]),
                        text("tick {live.tick}", style: { color: theme().text_muted }),
                    }
                },
                wrap(gap: 12.0) { ..tiles },
                chart(live),
                card(style: { padding: 8.0 }) {
                    column {
                        style { gap: 8.0, fill_width },
                        wrap(gap: 12.0) {
                            text("People").bold(),
                            search_field(query).style(|s| s.width(cap(240.0))),
                            segmented(sort, [
                                (Sort::None, "Unsorted"),
                                (Sort::Name, "Name"),
                                (Sort::Score, "Score"),
                            ]),
                            text("{shown.with(|s| s.len())} of {people.with(|p| p.len())} shown, {starred.with(|s| s.len())} starred",
                                style: { color: theme().text_muted }),
                        },
                        virtual_list(
                            move || shown.with(|s| s.len()),
                            move |i| person_row(i, people, shown, live, starred, phone),
                            style: { size: (cap(900.0), 420.0) },
                        ),
                    }
                },
                wrap(gap: 16.0) {
                    card(style: { padding: 8.0 }) {
                        column {
                            style { gap: 6.0 },
                            text("{ORDERS} orders").bold(),
                            orders_table,
                            text("{selected_orders.with(|s| s.len())} selected", style: { color: theme().text_muted }),
                        }
                    },
                    card(style: { padding: 8.0 }) {
                        column {
                            style { gap: 6.0 },
                            text("Tree, 8 children per level").bold(),
                            tree(
                                || (0..20).map(|i| format!("root {i}")).collect(),
                                tree_children,
                                |path: &String| text(path.rsplit('/').next().unwrap_or(path).to_string()),
                                has_children: |path: &String| path.matches('/').count() < 5,
                                style: { height: 380.0, width: cap(260.0) },
                            ),
                        }
                    },
                },
                card(style: { padding: 8.0 }) {
                    column {
                        style { gap: 6.0 },
                        text("Heat map: {cells} reactive cells").bold(),
                        heat_map(live, cells),
                    }
                },
                column {
                    style { gap: 6.0, width: cap(900.0) },
                    text("Event log (last {LOG_LINES} lines)").bold(),
                    terminal(move || live.log.get())
                        .title("events")
                        .height(220.0),
                },
            }
        }
    }
}
