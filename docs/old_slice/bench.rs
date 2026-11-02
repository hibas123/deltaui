//! The gallery's Benchmark page, rebuilt on the slice: the same live data, the same sizes and the
//! same update rates (`gallery/src/pages/bench.rs`). Left out: the search field and sort controls
//! (text input), the orders table and the tree (static; no table or tree widget yet), the "cells"
//! selector (the heat map is fixed at 800 cells).

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use deltaui_reactive::{Signal, batch, effect, signal};
use masonry::kurbo::{BezPath, Line, Point, Rect, Stroke};
use masonry::peniko::Color;
use taffy::prelude::*;

use crate::build::*;
use crate::vlist::virtual_list;

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb8(r, g, b)
}
const MUTED: fn() -> Color = || rgb(150, 156, 170);
const ACCENT: fn() -> Color = || rgb(59, 130, 246);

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
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

const FIRST: [&str; 16] = ["Ada", "Grace", "Linus", "Margaret", "Ken", "Barbara", "Dennis", "Frances", "Alan", "Radia", "Edsger", "Hedy", "John", "Katherine", "Niklaus", "Sophie"];
const LAST: [&str; 16] = ["Lovelace", "Hopper", "Torvalds", "Hamilton", "Thompson", "Liskov", "Ritchie", "Allen", "Turing", "Perlman", "Dijkstra", "Lamarr", "Backus", "Johnson", "Wirth", "Wilson"];
const TEAMS: [&str; 8] = ["Platform", "Design", "Mobile", "Data", "Security", "Growth", "Support", "Infra"];
const TAGS: [&str; 10] = ["rust", "oncall", "remote", "lead", "intern", "mentor", "gpu", "web", "android", "a11y"];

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
    fn color(self) -> Color {
        match self {
            Status::Online => rgb(52, 199, 89),
            Status::Busy => rgb(255, 69, 58),
            Status::Away => rgb(255, 159, 10),
            Status::Offline => MUTED(),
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
                email: format!("{}.{}{i}@example.com", first.to_lowercase(), last.to_lowercase()),
                team: rng.pick(&TEAMS),
                tags,
                status: rng.pick(&[Status::Online, Status::Away, Status::Busy, Status::Offline]),
                score: rng.below(10_000) as u32,
            }
        })
        .collect()
}

const SERIES: usize = 8;
const POINTS: usize = 600;
const KPIS: usize = 12;
const KPI_POINTS: usize = 60;
const LOG_LINES: usize = 1000;
const LOG_VISIBLE: usize = 13;

fn palette(i: usize) -> Color {
    [rgb(0x4e, 0x79, 0xa7), rgb(0xf2, 0x8e, 0x2b), rgb(0xe1, 0x57, 0x59), rgb(0x76, 0xb7, 0xb2), rgb(0x59, 0xa1, 0x4f), rgb(0xed, 0xc9, 0x48), rgb(0xb0, 0x7a, 0xa1), rgb(0xff, 0x9d, 0xa7)][i % 8]
}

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

#[derive(Clone)]
struct LogLine {
    text: String,
    color: Color,
}

#[derive(Clone, Copy)]
struct Live {
    tick: Signal<u64>,
    series: Signal<u64>,
    kpis: Signal<u64>,
    loads: Signal<usize>,
    heat: Signal<usize>,
    log: Signal<usize>,
}

/// The live data lives in thread-local cells; the signals only announce that they changed (the
/// data are large vectors, and a signal over a `Vec` would clone them on every read).
struct Data {
    series: Vec<Vec<f64>>,
    kpis: Vec<Vec<f64>>,
    loads: Vec<f32>,
    heat: Vec<f32>,
    log: Vec<LogLine>,
}

thread_local! {
    static DATA: RefCell<Data> = RefCell::new(Data { series: vec![], kpis: vec![], loads: vec![], heat: vec![], log: vec![] });
}
fn data<R>(f: impl FnOnce(&Data) -> R) -> R {
    DATA.with(|d| f(&d.borrow()))
}

fn log_line(rng: &mut Rng, tick: &str, people: &[Person]) -> LogLine {
    let who = &people[rng.below(people.len())];
    match rng.below(6) {
        0 => LogLine { text: format!("[{tick}] {} is slow to respond", who.name), color: rgb(255, 159, 10) },
        1 => LogLine { text: format!("[{tick}] request by {} failed", who.email), color: rgb(255, 69, 58) },
        2 => LogLine { text: format!("[{tick}] {} deployed {}", who.name, who.team), color: rgb(52, 199, 89) },
        _ => LogLine { text: format!("[{tick}] {} scored {} in {}", who.name, who.score, who.team), color: rgb(220, 224, 232) },
    }
}

impl Live {
    fn step(self, rng: &mut Rng, people: &[Person]) {
        batch(|| {
            let tick = self.tick.get_untracked() + 1;
            self.tick.set(tick);
            DATA.with(|d| {
                let d = &mut *d.borrow_mut();
                d.series.iter_mut().for_each(|s| step(rng, s));
                d.kpis.iter_mut().for_each(|s| step(rng, s));
                for _ in 0..d.loads.len() / 50 + 1 {
                    let i = rng.below(d.loads.len().max(1));
                    if let Some(l) = d.loads.get_mut(i) {
                        *l = rng.unit() as f32;
                    }
                }
                for _ in 0..d.heat.len() / 10 + 1 {
                    let i = rng.below(d.heat.len().max(1));
                    if let Some(h) = d.heat.get_mut(i) {
                        *h = rng.unit() as f32;
                    }
                }
                if !people.is_empty() {
                    let missing = LOG_LINES.saturating_sub(d.log.len());
                    let backfill: Vec<_> = (0..missing).map(|n| log_line(rng, &format!("-{}", missing - n), people)).collect();
                    d.log.splice(0..0, backfill);
                    d.log.push(log_line(rng, &tick.to_string(), people));
                    if d.log.len() > LOG_LINES {
                        let extra = d.log.len() - LOG_LINES;
                        d.log.drain(..extra);
                    }
                }
            });
            // Announce what changed (every signal is a counter).
            self.series.update(|v| *v += 1);
            self.kpis.update(|v| *v += 1);
            self.loads.update(|v| *v += 1);
            self.heat.update(|v| *v += 1);
            self.log.update(|v| *v += 1);
        });
    }
}

fn card_pad(child: N, pad: f32) -> N {
    card(child).pad(pad)
}

fn kpi_tile(live: Live, i: usize) -> N {
    let names = ["Requests", "Latency", "Errors", "CPU", "Memory", "Disk", "Users", "Sessions", "Queue", "Cache hits", "Builds", "Deploys"];
    let last = move || {
        drop(live.kpis.get());
        data(|d| d.kpis[i].last().copied().unwrap_or(0.0))
    };
    let delta = move || {
        drop(live.kpis.get());
        data(|d| {
            let s = &d.kpis[i];
            s[s.len() - 1] - s[s.len() - 2]
        })
    };
    let spark = canvas(
        130.0,
        32.0,
        move |p, size| {
            let rect = Rect::from_origin_size(Point::ZERO, size).inset(-2.0);
            data(|d| {
                p.stroke(polyline(&d.kpis[i], rect), &Stroke::new(1.5), palette(i)).draw();
            });
        },
        move || drop(live.kpis.get()),
    );
    let header = row([
        label(names[i]).color(MUTED()).size(130.0 - 70.0, 18.0).clip(),
        boxed(label("").text_fn(move || format!("{:+.1}%", delta() * 100.0)).size_text(12.0)).pad_xy(6.0, 2.0).radius(8.0).bg(rgb(52, 58, 72)),
    ])
    .gap(6.0);
    let body = col([header, label("").text_fn(move || format!("{:.0}", last() * 10_000.0)).size_text(22.0), spark, progress(130.0, move || Some(last()))]).gap(4.0);
    card_pad(body, 10.0).width(150.0 + 22.0)
}

fn chart(live: Live) -> N {
    let draw = move |p: &mut masonry::imaging::Painter<'_>, size: masonry::kurbo::Size| {
        p.fill_rect(Rect::from_origin_size(Point::ZERO, size), rgb(24, 27, 34));
        let thin = Stroke::new(1.0);
        for i in 1..10 {
            let y = size.height * i as f64 / 10.0;
            p.stroke(Line::new((0.0, y), (size.width, y)), &thin, rgb(58, 64, 80)).draw();
        }
        let rect = Rect::from_origin_size(Point::ZERO, size).inset(-8.0);
        let line = Stroke::new(1.5);
        data(|d| {
            for (i, s) in d.series.iter().enumerate() {
                p.stroke(polyline(s, rect), &line, palette(i)).draw();
            }
        });
    };
    card_pad(col([label(format!("{SERIES} series × {POINTS} points")), canvas(900.0, 240.0, draw, move || drop(live.series.get()))]).gap(6.0), 8.0)
}

fn person_row(i: usize, people: Signal<Rc<Vec<Person>>>, live: Live, starred: Signal<HashSet<usize>>) -> N {
    let person = deltaui_reactive::memo(move || people.with(|p| p.get(i).cloned()));
    let field = move |f: fn(&Person) -> String| move || person.with(|p| p.as_ref().map(f).unwrap_or_default());
    let load = move || {
        drop(live.loads.get());
        data(|d| d.loads.get(i).map(|&v| v as f64))
    };
    let is_starred = move || starred.with(|s| s.contains(&i));
    let toggle = move || {
        starred.update(|s| {
            if !s.remove(&i) {
                s.insert(i);
            }
        })
    };
    let initial = person.with_untracked(|p| p.as_ref().map(|p| p.name[..1].to_string()).unwrap_or_default());
    let avatar = col([label(initial)]).size(32.0, 32.0).align(AlignItems::CENTER).style(|s| s.justify_content = JustifyContent::CENTER).radius(16.0).bg(palette(i));
    let names = col([label("").text_fn(field(|p| p.name.clone())).clip(), label("").text_fn(field(|p| p.email.clone())).color(MUTED()).clip()]).gap(2.0).grow(1.0);
    let tags = person.with_untracked(|p| p.as_ref().map(|p| p.tags.clone()).unwrap_or_default());
    let status = move || person.with(|p| p.as_ref().map(|p| p.status));
    let meta = row([
        row(tags.into_iter().map(chip).collect::<Vec<_>>()).gap(4.0),
        label("").text_fn(field(|p| p.team.to_string())).color(MUTED()).width(70.0).clip(),
        label("").text_fn(move || status().map_or("", Status::label).to_string()).color_fn(move || status().map_or(MUTED(), Status::color)).width(56.0).clip(),
    ])
    .gap(10.0);
    let star = boxed(label("★")).pad_xy(6.0, 4.0).radius(6.0).bg(rgb(52, 58, 72)).hover_bg(rgb(70, 78, 98)).bg_fn(move || if is_starred() { ACCENT() } else { rgb(52, 58, 72) }).on_click(toggle);
    let r = row([avatar, names, meta, progress(90.0, load), label("").text_fn(field(|p| p.score.to_string())).width(44.0).clip(), star]).gap(10.0).pad_xy(10.0, 6.0).fill_width();
    if i % 2 == 1 { r.bg(rgb(30, 33, 41)) } else { r }
}

fn heat_map(live: Live, n: usize) -> N {
    let columns = (n as f64).sqrt().ceil().max(1.0) as usize * 2;
    let cells: Vec<_> = (0..n)
        .map(|i| {
            let cell = spacer(0.0, 12.0).radius(2.0).bg_fn(move || {
                drop(live.heat.get());
                let v = data(|d| d.heat.get(i).copied().unwrap_or(0.0));
                ACCENT().with_alpha(0.1 + 0.9 * v)
            });
            ((i % columns) as u16, (i / columns) as u16, 1u16, 1u16, cell)
        })
        .collect();
    grid(columns, cells).gap(2.0).width(900.0)
}

fn terminal(live: Live) -> N {
    let lines: Vec<N> = (0..LOG_VISIBLE)
        .map(|i| {
            let get = move |f: fn(&LogLine) -> LogLine| {
                drop(live.log.get());
                data(|d| d.log.get((d.log.len().saturating_sub(LOG_VISIBLE)) + i).map(f))
            };
            label("")
                .text_fn(move || get(|l| l.clone()).map(|l| l.text).unwrap_or_default())
                .color_fn(move || get(|l| l.clone()).map(|l| l.color).unwrap_or(MUTED()))
                .size_text(13.0)
        })
        .collect();
    let header = boxed(label("events").color(MUTED()).size_text(12.0)).pad_xy(10.0, 6.0).bg(rgb(30, 33, 41));
    let body = col(lines).gap(2.0).pad(8.0);
    col([header.fill_width(), body]).gap(0.0).size(900.0, 220.0).bg(rgb(18, 20, 26)).radius(6.0).clip()
}

/// The page and what drives its live data.
pub struct BenchPage {
    pub root: N,
    live_on: Signal<bool>,
    rate: Signal<u64>,
    people: Signal<Rc<Vec<Person>>>,
    live: Live,
    rng: RefCell<Rng>,
    next: std::cell::Cell<Option<Instant>>,
}

impl BenchPage {
    pub fn new(live_on_at_start: bool) -> Self {
        let live_on = signal(live_on_at_start);
        let rate = signal(16u64);
        let count = signal(10_000usize);
        let starred = signal(HashSet::<usize>::new());
        let mut rng = Rng(7);
        DATA.with(|d| {
            let d = &mut *d.borrow_mut();
            d.series = (0..SERIES).map(|_| walk(&mut rng, POINTS)).collect();
            d.kpis = (0..KPIS).map(|_| walk(&mut rng, KPI_POINTS)).collect();
        });
        let live = Live { tick: signal(0), series: signal(0), kpis: signal(0), loads: signal(0), heat: signal(0), log: signal(0) };
        let people = signal(Rc::new(Vec::<Person>::new()));
        effect(move || {
            let all = make_people(count.get());
            let mut rng = Rng(11);
            DATA.with(|d| d.borrow_mut().loads = (0..all.len()).map(|_| rng.unit() as f32).collect());
            people.set(Rc::new(all));
            live.loads.update(|v| *v += 1);
        });
        let mut hr = Rng(13);
        DATA.with(|d| d.borrow_mut().heat = (0..800).map(|_| hr.unit() as f32).collect());

        let seg = |name: &'static str, on: Rc<dyn Fn() -> bool>, set: Rc<dyn Fn()>| {
            boxed(label(name)).pad_xy(12.0, 6.0).radius(6.0).bg_fn(move || if on() { rgb(59, 90, 200) } else { rgb(52, 58, 72) }).hover_bg(rgb(70, 78, 98)).on_click(move || set())
        };
        let controls = card_pad(
            wrap(
                [
                    row([seg("Live", Rc::new(move || live_on.get()), Rc::new(move || live_on.update(|v| *v = !*v)))]).gap(8.0),
                    row((0..3).map(|k| {
                        let (ms, name) = [(16u64, "16 ms"), (100, "100 ms"), (500, "500 ms")][k];
                        seg(name, Rc::new(move || rate.get() == ms), Rc::new(move || rate.set(ms)))
                    }).collect::<Vec<_>>()).gap(4.0),
                    row((0..3).map(|k| {
                        let (n, name) = [(1_000usize, "1k rows"), (10_000, "10k"), (100_000, "100k")][k];
                        seg(name, Rc::new(move || count.get() == n), Rc::new(move || count.set(n)))
                    }).collect::<Vec<_>>()).gap(4.0),
                    label("").text_fn(move || format!("tick {}", live.tick.get())).color(MUTED()),
                ],
                12.0,
            ),
            14.0,
        );
        let tiles = wrap((0..KPIS).map(|i| kpi_tile(live, i)).collect::<Vec<_>>(), 12.0);
        let list = virtual_list(900.0, 420.0, 46.0, move || people.with(|p| p.len()), move |i| person_row(i, people, live, starred));
        let people_card = card_pad(
            col([
                wrap([label("People"), label("").text_fn(move || format!("{} of {} shown, {} starred", people.with(|p| p.len()), people.with(|p| p.len()), starred.with(|s| s.len()))).color(MUTED())], 12.0),
                list,
            ])
            .gap(8.0),
            8.0,
        );
        let heat = card_pad(col([label("Heat map: 800 reactive cells"), heat_map(live, 800)]).gap(6.0), 8.0);
        let log = col([label(format!("Event log (last {LOG_LINES} lines)")), terminal(live)]).gap(6.0);
        let page = col([controls, tiles, chart(live), people_card, heat, log]).gap(16.0).pad(16.0).align(AlignItems::STRETCH);
        let root = scroll(page);
        Self { root, live_on, rate, people, live, rng: RefCell::new(Rng(17)), next: std::cell::Cell::new(None) }
    }

    /// Runs the live step if it is due; returns whether it ran and when to call again (None while live is off).
    pub fn tick(&self, now: Instant) -> (bool, Option<Instant>) {
        if !self.live_on.get_untracked() {
            self.next.set(None);
            return (false, None);
        }
        let period = Duration::from_millis(self.rate.get_untracked());
        let due = self.next.get().unwrap_or(now);
        if now >= due {
            let people = self.people.get_untracked();
            self.live.step(&mut self.rng.borrow_mut(), &people);
            self.next.set(Some(now + period));
            return (true, Some(now + period));
        }
        (false, Some(due))
    }
}
