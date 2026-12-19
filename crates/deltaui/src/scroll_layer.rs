//! Retained tiles for scroll areas.
//!
//! The content of a big scroll area is cut into tiles, full width and about half a viewport
//! high. Each is rendered once into a texture of its own; while nothing below the area changes,
//! a frame draws the tiles that cover the viewport as images at the scroll offset and leaves the
//! area's children alone: no walk over the content, no replay of its paths. The GPU renderer
//! (`render::gpu`) owns the textures; this side decides which tiles exist, when they are out of
//! date and which one to render next (one per frame, so a scroll never stalls on a rebuild).
//!
//! A tile is out of date when anything below its scroll area is written (`Tree::note_dirty`
//! reports every node write). That drops all the tiles of the area, so an area that keeps
//! changing (an animation, a ticking value) waits longer and longer before it is tiled again:
//! it costs what it did without tiles. Rows a virtual list builds or drops are no change, only
//! its [`realized`](Tree::scroll_layer_realized) range matters (a tile is rendered only where
//! the rows exist), and rows that come back into that range [`damage`](Tree::scroll_layer_damage)
//! the tiles they overlap, since their data may have changed while they did not exist.
//!
//! On by default (`DELTAUI_SCROLL_LAYER=0` turns them off, `layers=off` in the address of the
//! web build); only the GPU renderer has tiles.
#![cfg_attr(
    all(target_arch = "wasm32", not(feature = "web-gpu")),
    allow(dead_code)
)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use imaging::ExternalImage;
use imaging::record::Scene;
use kurbo::{Affine, Rect, Vec2};
use peniko::ImageAlphaType;
use taffy::NodeId;

use crate::tree::{Tree, WinId};

/// Wider tiles are not made (a texture has a size limit).
const MAX_SIDE: u32 = 8192;
/// Areas smaller than this (logical pixels, either side) are drawn as they are.
/// Logical pixels around a tile whose content is painted into it (ink beyond a box).
const INK_MARGIN: f64 = 8.0;
/// How long an area is left alone after one inside it wanted tiles.
const NESTED_FRAMES: u64 = 30;
const MIN_AREA: f64 = 200.0;
/// Frames the content has to stay unchanged before tiles are rendered.
const STABLE_FRAMES: u32 = 6;
/// The most frames an area that keeps changing waits.
const MAX_WAIT: u32 = 60;
/// Tiles that were dropped within this many frames of rendering them count as wasted.
const CHURN_FRAMES: u64 = 30;
/// How long the writes in a new row's subtree count as part of building it.
const FRESH_FRAMES: u64 = 4;
/// An area that was not painted for this many frames gives its tiles back.
const IDLE_FRAMES: u64 = 120;
/// A node whose content changed this often within `HOT_WINDOW` frames is drawn live, above the
/// tiles, instead of in them (a ticking number, a progress bar): its changes then cost the tiles
/// nothing.
const HOT_CHANGES: u32 = 3;
const HOT_WINDOW: u64 = 60;
/// A live node that did not change for this many frames goes back into the tiles.
const HOT_IDLE: u64 = 600;
/// The most live nodes an area has.
const MAX_HOT: usize = 64;
/// A live node is at most this part of the viewport high: a bigger one is the area itself.
const HOT_MAX_SHARE: f64 = 0.5;
/// How far the ink of a box with a shadow (or of a subtree that draws outside its boxes) reaches.
const GLOW: f64 = 60.0;
/// The furthest (device px) a scroll area is tiled to: tiles count in `u32` pixels.
const MAX_COORD: f64 = (1u64 << 30) as f64;
/// The most nodes whose place a frame's layout changes compare: beyond, the area is redrawn.
const MAX_CAPTURED: usize = 8192;
/// The texture memory the tiles of all areas may hold (rendering more makes room first, or
/// leaves the area drawn live): on a phone memory is dear.
#[cfg(target_os = "android")]
const TILE_BUDGET: usize = 64 << 20;
#[cfg(not(target_os = "android"))]
const TILE_BUDGET: usize = 128 << 20;

#[cfg(any(test, feature = "testing"))]
thread_local! {
    static FORCED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Tiles on or off whatever the environment says (`None`: as the environment says), for tests.
#[cfg(any(test, feature = "testing"))]
pub(crate) fn force(on: Option<bool>) {
    FORCED.set(on);
}

/// Set where there is no point in tiles: the host asked not to have them, or its renderer can't
/// make them.
static OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// No tiles from now on (the web build reads the choice from the address, which has no
/// environment; the renderers that are not the GPU one call it too).
pub(crate) fn disable() {
    OFF.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// On unless `DELTAUI_SCROLL_LAYER=0` (or the host turned them off).
pub(crate) fn enabled() -> bool {
    #[cfg(any(test, feature = "testing"))]
    if let Some(on) = FORCED.get() {
        return on;
    }
    if OFF.load(std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("DELTAUI_SCROLL_LAYER").is_ok_and(|v| v == "0"))
}

/// A tile for the host to render into a texture before the frame.
pub(crate) struct Build {
    pub(crate) scene: Scene,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// The identity of the image the frame draws for it.
    pub(crate) data_id: ExternalImage,
    win: WinId,
    area: NodeId,
    index: u32,
}

struct Tile {
    brush: imaging::ImageBrush,
    data_id: ExternalImage,
    /// The host has rendered it.
    ready: bool,
    frame: u64,
}

struct Area {
    win: WinId,
    generation: u64,
    seen: u64,
    stable: u32,
    /// The frames the content has to be unchanged before tiles are rendered.
    wait: u32,
    last_used: u64,
    last_shown: u32,
    /// The frame the last tile was rendered in.
    last_build: u64,
    /// Which way the offset moved last.
    heading: std::cmp::Ordering,
    /// Viewport size (device pixels) and scale the tiles were made for.
    shape: (u32, u32, u64),
    tile_height: u32,
    /// The tiles the viewport shows, the first and the last.
    view: (u32, u32),
    /// Where the paint changed lately (logical pixels from the area's top, the frame): a tile
    /// there waits for it to settle, the rest of the area does not.
    busy: Vec<(f64, f64, u64)>,
    /// The frame an area inside it last asked for tiles of its own (see `note_nested`).
    nested: u64,
    tiles: BTreeMap<u32, Tile>,
    /// The content (logical pixels, from the area's origin) that exists, for a virtual list.
    realized: Option<(f64, f64)>,
    /// The renderer can't make tiles.
    disabled: bool,
    /// What happened to it since the statistics were last taken.
    counts: Counts,
    /// Nodes drawn live above the tiles (the tiles leave them out), with the frame they last
    /// changed in.
    hot: HashMap<NodeId, u64>,
    /// Nodes that changed lately: how often since when (see `HOT_CHANGES`).
    candidates: HashMap<NodeId, (u32, u64)>,
}

/// Where a node is in a scroll area's content (logical pixels from the area's origin).
#[derive(Clone, Copy, PartialEq)]
struct Geo {
    /// Its box.
    rect: Rect,
    /// What its paint and that of its subtree can cover.
    reach: Rect,
}

/// The layout changes of a frame in one area, compared once the layout is done: what changed
/// place or size is redrawn, the rest of the tiles stay.
#[derive(Default)]
struct Pending {
    /// The nodes written to (or the nested scroll area around them).
    writes: Vec<NodeId>,
    /// Where the nodes that may move were before, and their parent then.
    old: HashMap<NodeId, (Geo, NodeId)>,
    /// The parents whose children are all in `old`.
    watched: HashSet<NodeId>,
    /// Not to be told apart: the whole area changed.
    full: bool,
}

impl Area {
    fn new(win: WinId, frame: u64) -> Self {
        Self {
            win,
            generation: 0,
            seen: 0,
            stable: 0,
            wait: STABLE_FRAMES,
            last_used: frame,
            last_shown: 0,
            last_build: 0,
            heading: std::cmp::Ordering::Equal,
            shape: (0, 0, 0),
            tile_height: 0,
            view: (0, 0),
            busy: Vec::new(),
            nested: 0,
            tiles: BTreeMap::new(),
            realized: None,
            disabled: false,
            counts: Counts::default(),
            hot: HashMap::new(),
            candidates: HashMap::new(),
        }
    }
}

/// What the tiles did since the statistics were last taken.
#[derive(Clone, Copy, Default)]
pub(crate) struct Counts {
    /// Frames that drew their scroll area from tiles.
    pub(crate) from_tiles: u32,
    /// Frames whose scroll area was drawn from its children.
    pub(crate) live: u32,
    /// Frames drawn from tiles, with the children painted where a tile was missing.
    pub(crate) mixed: u32,
    /// Tiles rendered.
    pub(crate) rendered: u32,
    /// Times the content below a tiled area changed.
    pub(crate) changes: u32,
}

#[derive(Default)]
pub(crate) struct ScrollLayers {
    pub(crate) counts: Counts,
    /// How many writes that drop tiles are still to be printed with a backtrace
    /// (`DELTAUI_SCROLL_LAYER_TRACE=<n>`, for finding what keeps an area from being tiled).
    trace: u32,
    trace_left: u32,
    trace_seen: u32,
    areas: HashMap<NodeId, Area>,
    builds: Vec<Build>,
    /// Textures to give back, by the identity of their image.
    retired: Vec<(WinId, ExternalImage)>,
    frame: u64,
    /// Rows a virtual list built lately, by the frame they were built in: the writes of their
    /// first frames (effects that run once the row is in the tree) are no change to the tiles.
    fresh: Vec<(NodeId, u64)>,
    /// The tree is being painted for a tile: its own writes are no change.
    painting: bool,
    /// A virtual list is building or dropping rows.
    pub(crate) virtualizing: bool,
    /// Layout changes to compare after the layout, by area.
    pending: HashMap<NodeId, Pending>,
    /// The area whose live nodes painting leaves out: a tile of it, or the bands of it painted
    /// around its tiles, is being painted.
    pub(crate) skip_hot: Option<NodeId>,
}

/// The image a tile is drawn as: a handle the GPU renderer binds the tile's texture to.
fn placeholder(width: u32, height: u32) -> (imaging::ImageBrush, ExternalImage) {
    let image = ExternalImage::new(width, height, ImageAlphaType::AlphaPremultiplied);
    (imaging::ImageBrush::new(image.clone()), image)
}

impl ScrollLayers {
    fn retire_all(&mut self, id: NodeId) {
        if let Some(area) = self.areas.get_mut(&id) {
            for tile in std::mem::take(&mut area.tiles).into_values() {
                self.retired.push((area.win, tile.data_id.clone()));
            }
        }
    }

    /// Something below `id` changed: its tiles are out of date.
    fn changed(&mut self, id: NodeId) {
        let frame = self.frame;
        let Some(area) = self.areas.get_mut(&id) else {
            return;
        };
        self.counts.changes += 1;
        area.counts.changes += 1;
        area.generation += 1;
        let young = area
            .tiles
            .values()
            .any(|tile| frame.saturating_sub(tile.frame) < CHURN_FRAMES);
        if young {
            area.wait = (area.wait * 2).min(MAX_WAIT);
        }
        self.retire_all(id);
    }

    /// What is between `top` and `bottom` (logical pixels from the area's top) changed: the tiles
    /// that show it are out of date, the others are not.
    fn changed_region(&mut self, id: NodeId, top: f64, bottom: f64) {
        let frame = self.frame;
        let Some(area) = self.areas.get_mut(&id) else {
            return;
        };
        let scale = f64::from_bits(area.shape.2);
        let height = f64::from(area.tile_height);
        if scale <= 0.0 || height <= 0.0 {
            return self.changed(id);
        }
        // Not the whole area has to wait for this: the tiles under it do.
        area.busy
            .retain(|b| frame.saturating_sub(b.2) <= u64::from(MAX_WAIT));
        match area.busy.last_mut() {
            Some(last) if last.0 <= top && bottom <= last.1 && last.2 == frame => {}
            _ => area.busy.push((top, bottom, frame)),
        }
        if area.busy.len() > 64 {
            // Too many to tell apart: one box around them.
            let top = area.busy.iter().map(|b| b.0).fold(f64::MAX, f64::min);
            let bottom = area.busy.iter().map(|b| b.1).fold(f64::MIN, f64::max);
            area.busy = vec![(top, bottom, frame)];
        }
        let hit: Vec<u32> = area
            .tiles
            .keys()
            .copied()
            .filter(|i| {
                let t0 = f64::from(*i) * height / scale;
                let t1 = (f64::from(*i) + 1.0) * height / scale;
                t0 < bottom && top < t1
            })
            .collect();
        if hit.is_empty() {
            return;
        }
        self.counts.changes += 1;
        area.counts.changes += 1;
        let win = area.win;
        for i in hit {
            if let Some(tile) = area.tiles.remove(&i) {
                self.retired.push((win, tile.data_id.clone()));
            }
        }
    }

    /// Every area is out of date (a theme, a font, the whole window).
    pub(crate) fn changed_all(&mut self) {
        if self.trace > 0 {
            self.trace -= 1;
            self.trace_left -= 1;
            let line = format!(
                "scroll tiles: everything changed\n{}",
                std::backtrace::Backtrace::force_capture()
            );
            #[cfg(target_os = "android")]
            crate::android::log(&line);
            #[cfg(not(target_os = "android"))]
            eprintln!("{line}");
        }
        let ids: Vec<NodeId> = self.areas.keys().copied().collect();
        for id in ids {
            self.changed(id);
        }
    }

    /// What each area did since the last call, for the statistics (`DELTAUI_SCROLL_LAYER_TRACE`).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn report(&mut self) -> String {
        let mut out = String::new();
        for (id, area) in &mut self.areas {
            let c = std::mem::take(&mut area.counts);
            if c.from_tiles + c.mixed + c.live > 0 {
                out += &format!(
                    "\n  area {id:?} {}x{}: drawn {} mixed {} live {} rendered {} changes {} wait {}",
                    area.shape.0,
                    area.shape.1,
                    c.from_tiles,
                    c.mixed,
                    c.live,
                    c.rendered,
                    c.changes,
                    area.wait
                );
            }
        }
        out
    }

    /// `row`, the root of a row a virtual list just built, is new: see `fresh`.
    pub(crate) fn fresh_row(&mut self, row: NodeId) {
        self.fresh.push((row, self.frame));
    }

    pub(crate) fn begin_frame(&mut self, win: WinId) {
        if self.frame == 0 {
            self.trace_left = std::env::var("DELTAUI_SCROLL_LAYER_TRACE")
                .ok()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
        }
        self.frame += 1;
        let frame = self.frame;
        self.fresh
            .retain(|(_, built)| frame.saturating_sub(*built) <= FRESH_FRAMES);
        // Not the writes that build the page: once it has run for a while.
        self.trace = if self.frame > 600 { self.trace_left } else { 0 };
        let frame = self.frame;
        let idle: Vec<NodeId> = self
            .areas
            .iter()
            .filter(|(_, a)| a.win == win && frame.saturating_sub(a.last_used) > IDLE_FRAMES)
            .map(|(id, _)| *id)
            .collect();
        for id in idle {
            self.retire_all(id);
            self.areas.remove(&id);
        }
    }

    /// The tiles to render and the textures to free for `win`.
    pub(crate) fn take_work(&mut self, win: WinId) -> (Vec<Build>, Vec<ExternalImage>) {
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.builds)
            .into_iter()
            .partition(|b| b.win == win);
        self.builds = rest;
        let (gone, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.retired)
            .into_iter()
            .partition(|(w, _)| *w == win);
        self.retired = rest;
        (mine, gone.into_iter().map(|(_, id)| id).collect())
    }

    /// Whether `id` is drawn live above the tiles of `area`.
    pub(crate) fn is_hot(&self, area: NodeId, id: NodeId) -> bool {
        self.areas
            .get(&area)
            .is_some_and(|a| a.hot.contains_key(&id))
    }

    /// The nodes of `area` drawn live above its tiles.
    pub(crate) fn hot_of(&self, area: NodeId) -> Vec<NodeId> {
        self.areas
            .get(&area)
            .map(|a| a.hot.keys().copied().collect())
            .unwrap_or_default()
    }

    /// Drops the tiles of `area` that show logical `top..bottom`, without making them wait.
    fn drop_band(&mut self, area: NodeId, top: f64, bottom: f64) {
        let Some(a) = self.areas.get_mut(&area) else {
            return;
        };
        let scale = f64::from_bits(a.shape.2);
        let height = f64::from(a.tile_height);
        if scale <= 0.0 || height <= 0.0 {
            return;
        }
        let hit: Vec<u32> = a
            .tiles
            .keys()
            .copied()
            .filter(|i| {
                let (t0, t1) = (
                    f64::from(*i) * height / scale,
                    (f64::from(*i) + 1.0) * height / scale,
                );
                t0 < bottom && top < t1
            })
            .collect();
        let win = a.win;
        for i in hit {
            if let Some(tile) = a.tiles.remove(&i) {
                self.retired.push((win, tile.data_id.clone()));
            }
        }
    }

    /// The texture memory of all tiles, rendered or being rendered.
    fn bytes(&self) -> usize {
        self.areas
            .values()
            .map(|a| a.tiles.len() * a.shape.0 as usize * a.tile_height as usize * 4)
            .sum()
    }

    /// Whether a tile of `cost` bytes fits the budget; one that the viewport shows may push out
    /// the tiles around the viewports (the farthest first), the others have to fit.
    fn make_room(&mut self, cost: usize, wanted_now: bool) -> bool {
        let mut total = self.bytes();
        if total + cost <= TILE_BUDGET {
            return true;
        }
        if !wanted_now {
            return false;
        }
        let mut spare: Vec<(NodeId, u32, u32)> = Vec::new();
        for (id, area) in &self.areas {
            for i in area.tiles.keys() {
                let away = if *i < area.view.0 {
                    area.view.0 - *i
                } else {
                    i.saturating_sub(area.view.1)
                };
                if away > 0 {
                    spare.push((*id, *i, away));
                }
            }
        }
        spare.sort_by_key(|(_, _, away)| std::cmp::Reverse(*away));
        for (id, i, _) in spare {
            if total + cost <= TILE_BUDGET {
                break;
            }
            let Some(area) = self.areas.get_mut(&id) else {
                continue;
            };
            let bytes = area.shape.0 as usize * area.tile_height as usize * 4;
            let win = area.win;
            if let Some(tile) = area.tiles.remove(&i) {
                self.retired.push((win, tile.data_id.clone()));
                total = total.saturating_sub(bytes);
            }
        }
        total + cost <= TILE_BUDGET
    }

    /// `win` has no renderer for tiles right now (the GPU is starting, or was lost): what it asked
    /// for is dropped, and so are the tiles it holds.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn give_up(&mut self, win: WinId) {
        let ids: Vec<NodeId> = self
            .areas
            .iter()
            .filter(|(_, a)| a.win == win && !a.tiles.is_empty())
            .map(|(id, _)| *id)
            .collect();
        self.builds.retain(|b| b.win != win);
        for id in ids {
            self.retire_all(id);
        }
        self.retired.retain(|(w, _)| *w != win);
    }

    /// The host rendered (or failed to render) a tile.
    pub(crate) fn finished(&mut self, build: &Build, ok: bool) {
        let Some(area) = self.areas.get_mut(&build.area) else {
            self.retired.push((build.win, build.data_id.clone()));
            return;
        };
        if !ok {
            area.disabled = true;
            self.retired.push((build.win, build.data_id.clone()));
            self.retire_all(build.area);
            return;
        }
        match area.tiles.get_mut(&build.index) {
            Some(tile) if tile.data_id == build.data_id => tile.ready = true,
            // Dropped while it was being rendered.
            _ => self.retired.push((build.win, build.data_id.clone())),
        }
    }
}

/// How a scroll area is drawn this frame.
pub(crate) enum Layered {
    /// From its children.
    No,
    /// From tiles alone: the children are skipped.
    All,
    /// From tiles, except the bands (logical `y0..y1` in the window) whose tiles are missing:
    /// the children are painted there, clipped.
    Partial(Vec<(f64, f64)>),
}

/// What is painted of a scroll area: its box and offset, in logical pixels.
pub(crate) struct LayerPaint {
    pub(crate) abs: Rect,
    pub(crate) content_height: f64,
    pub(crate) drawn: (f64, f64),
    pub(crate) at: (f64, f64),
    pub(crate) scale: f64,
}

impl Tree {
    /// A paint change was written to `id`: the tiles it is in are out of date.
    pub(crate) fn scroll_layer_note(&mut self, id: NodeId) {
        self.scroll_layer_write(id, false, false);
    }

    /// The scroll offset of `id` changed: what the scroll areas around it show of its content
    /// changed, though it has nothing to paint itself.
    pub(crate) fn scroll_layer_scrolled(&mut self, id: NodeId) {
        self.scroll_layer_write(id, false, true);
    }

    /// The layout around `id` changed (size, structure, text): the content of the scroll areas
    /// around it may have moved, and all their tiles are out of date.
    pub(crate) fn scroll_layer_layout(&mut self, id: NodeId) {
        self.scroll_layer_write(id, true, false);
    }

    /// Where the paint of `id` can change within scroll area `area`, as logical pixels from the
    /// area's top, or `None` if that is not known (it moves, or draws outside its box).
    fn scroll_layer_region(
        &self,
        id: NodeId,
        area: NodeId,
        scrolled: bool,
    ) -> Option<(f64, f64, NodeId)> {
        let get = |n: NodeId| {
            self.nodes
                .get(crate::tree::ix(n))?
                .as_ref()
                .filter(|x| x.id == n)
        };
        let mut region = id;
        let mut at = Some(id);
        while let Some(n) = at {
            if n == area {
                break;
            }
            let node = get(n)?;
            if node.style.transforms() {
                return None;
            }
            // What is below a clip stays in its box.
            if n == id && !scrolled && (!node.painted || (node.ink_below && !node.clip)) {
                return None;
            }
            // Something that scrolls inside is clipped to its own box.
            if n != id && self.is_scroll_area(n) {
                region = n;
            }
            at = node.parent;
        }
        get(region)?;
        // The layout of a node is relative to its parent: add up the way to the area.
        let r = self.layout_of(region);
        let mut top = 0.0;
        let mut at = Some(region);
        while let Some(n) = at {
            if n == area {
                break;
            }
            top += f64::from(self.layout_of(n).location.y);
            at = get(n)?.parent;
        }
        at?;
        let node = self.node(region);
        let glow = if node.style.shadow.is_some() || node.style.text_shadow.is_some() {
            GLOW
        } else {
            INK_MARGIN
        };
        Some((top - glow, top + f64::from(r.size.height) + glow, region))
    }

    fn scroll_layer_write(&mut self, id: NodeId, layout: bool, scrolled: bool) {
        let layers = &mut self.scroll_layers;
        if layers.areas.is_empty() || layers.painting || layers.virtualizing {
            return;
        }
        // What was never painted is in no tile (that it is new is a layout change): a paint
        // change to it, like the effect of an element scrolled far out of view, moves nothing.
        if !layout
            && !scrolled
            && self
                .nodes
                .get(crate::tree::ix(id))
                .and_then(|n| n.as_ref())
                .is_some_and(|n| !n.painted)
        {
            return;
        }
        let mut hit = Vec::new();
        let mut settling = Vec::new();
        let mut fresh = false;
        let mut at = self.nodes.get(crate::tree::ix(id)).and_then(|n| n.as_ref());
        while let Some(node) = at {
            fresh |= layers.fresh.iter().any(|(row, _)| *row == node.id);
            if node.id != id && layers.areas.contains_key(&node.id) {
                if fresh {
                    settling.push(node.id);
                } else {
                    hit.push(node.id);
                }
            }
            at = node
                .parent
                .and_then(|p| self.nodes.get(crate::tree::ix(p)))
                .and_then(|n| n.as_ref());
        }
        for area in settling {
            if let Some(area) = self.scroll_layers.areas.get_mut(&area) {
                area.stable = 0;
            }
        }
        for area in hit {
            if layout {
                // Compared once the layout is done (`settle_layout`).
                self.capture_layout(id, area);
                continue;
            }
            let region = self.scroll_layer_region(id, area, scrolled);
            if let Some((_, _, node)) = region
                && !scrolled
            {
                // Inside a node drawn live: the tiles don't show it.
                if let Some(hot) = self.hot_around(node, area) {
                    let frame = self.scroll_layers.frame;
                    if let Some(a) = self.scroll_layers.areas.get_mut(&area) {
                        a.hot.insert(hot, frame);
                    }
                    continue;
                }
                self.note_candidate(area, node);
            }
            if region.is_none() {
                self.scroll_layers.trace_seen += 1;
                if self.scroll_layers.trace > 0 && self.scroll_layers.trace_seen.is_multiple_of(25)
                {
                    self.scroll_layers.trace -= 1;
                    self.scroll_layers.trace_left -= 1;
                    let what = self
                        .nodes
                        .get(crate::tree::ix(id))
                        .and_then(|n| n.as_ref())
                        .map(|n| {
                            format!(
                                "role {:?} label {:?} hot {} active {} children {}",
                                n.role,
                                n.label,
                                n.hot,
                                n.active,
                                n.children.len()
                            )
                        });
                    let line = format!(
                        "scroll tiles: paint write to {id:?} ({what:?}) drops all tiles of {area:?}\n{}",
                        std::backtrace::Backtrace::force_capture()
                    );
                    #[cfg(target_os = "android")]
                    crate::android::log(&line);
                    #[cfg(not(target_os = "android"))]
                    eprintln!("{line}");
                }
            }
            match region {
                Some((top, bottom, _)) => self.scroll_layers.changed_region(area, top, bottom),
                None => self.scroll_layers.changed(area),
            }
        }
    }

    /// Where child `c` of a node whose box starts at `origin` (in its scroll area) is.
    fn child_geo(&self, c: NodeId, origin: Vec2) -> Geo {
        let u = self.taffy.unrounded_layout(c);
        let (x, y) = (
            origin.x + f64::from(u.location.x),
            origin.y + f64::from(u.location.y),
        );
        let rect = Rect::new(
            x,
            y,
            x + f64::from(u.size.width),
            y + f64::from(u.size.height),
        );
        let node = self.node(c);
        let mut reach = rect;
        if !node.clip {
            // What is below and outside the box (Taffy's overflow, from the padding box).
            let o = u.scrollable_overflow_rect;
            let (bx, by) = (x + f64::from(u.border.left), y + f64::from(u.border.top));
            reach = reach.union(Rect::new(
                bx + f64::from(o.left()),
                by + f64::from(o.top()),
                bx + f64::from(o.right()),
                by + f64::from(o.bottom()),
            ));
        }
        let margin = if node.style.draws_outside() || (node.ink_below && !node.clip) {
            GLOW
        } else {
            INK_MARGIN
        };
        Geo {
            rect,
            reach: reach.inflate(margin, margin),
        }
    }

    /// Where the box of `n` starts in scroll area `area`; `None` if it is not below it.
    fn origin_in(
        &self,
        n: NodeId,
        area: NodeId,
        memo: &mut HashMap<NodeId, Option<Vec2>>,
    ) -> Option<Vec2> {
        if n == area {
            return Some(Vec2::ZERO);
        }
        if let Some(known) = memo.get(&n) {
            return *known;
        }
        let found = if self.exists(n)
            && let Some(p) = self.node(n).parent
            && let Some(at) = self.origin_in(p, area, memo)
        {
            let u = self.taffy.unrounded_layout(n);
            Some(at + Vec2::new(f64::from(u.location.x), f64::from(u.location.y)))
        } else {
            None
        };
        memo.insert(n, found);
        found
    }

    /// Where `n` is in `area` now.
    fn geo_now(
        &self,
        n: NodeId,
        area: NodeId,
        memo: &mut HashMap<NodeId, Option<Vec2>>,
    ) -> Option<Geo> {
        if !self.exists(n) {
            return None;
        }
        let p = self.node(n).parent?;
        let at = self.origin_in(p, area, memo)?;
        Some(self.child_geo(n, at))
    }

    /// The node drawn live above the tiles of `area` that `n` is (in), if any.
    fn hot_around(&self, n: NodeId, area: NodeId) -> Option<NodeId> {
        let hot = &self.scroll_layers.areas.get(&area)?.hot;
        if hot.is_empty() {
            return None;
        }
        let mut at = Some(n);
        while let Some(x) = at {
            if x == area || !self.exists(x) {
                return None;
            }
            if hot.contains_key(&x) {
                return Some(x);
            }
            at = self.node(x).parent;
        }
        None
    }

    /// The layout around `id` (below scroll area `area`) is about to change: notes where the
    /// nodes that can move are now, to compare once the layout is done.
    fn capture_layout(&mut self, id: NodeId, area: NodeId) {
        let mut chain = Vec::new();
        let mut n = id;
        loop {
            chain.push(n);
            match self.node(n).parent {
                Some(p) if p == area => break,
                Some(p) => n = p,
                None => return,
            }
        }
        // What is inside a nested scroll area stays in its box: the change is that area's.
        if let Some(k) = chain
            .iter()
            .rposition(|n| *n != id && self.is_scroll_area(*n))
        {
            chain.drain(..k);
        }
        let mut pending = self.scroll_layers.pending.remove(&area).unwrap_or_default();
        if !pending.full && chain.iter().any(|n| self.node(*n).style.transforms()) {
            // It moves away from its layout place: not to be told where.
            pending.full = true;
        }
        if !pending.full {
            // Where the parent of each node of the chain starts, from the top down.
            let mut starts = vec![Vec2::ZERO; chain.len()];
            let mut at = Vec2::ZERO;
            for i in (0..chain.len()).rev() {
                starts[i] = at;
                let u = self.taffy.unrounded_layout(chain[i]);
                at += Vec2::new(f64::from(u.location.x), f64::from(u.location.y));
            }
            for (i, n) in chain.iter().enumerate() {
                let parent = self.node(*n).parent.unwrap_or(area);
                if pending.watched.insert(parent) {
                    for c in &self.node(parent).children {
                        pending
                            .old
                            .entry(*c)
                            .or_insert_with(|| (self.child_geo(*c, starts[i]), parent));
                    }
                } else {
                    pending
                        .old
                        .entry(*n)
                        .or_insert_with(|| (self.child_geo(*n, starts[i]), parent));
                }
            }
            if !pending.writes.contains(&chain[0]) {
                pending.writes.push(chain[0]);
            }
            if pending.old.len() > MAX_CAPTURED {
                pending.full = true;
            }
        }
        if pending.full {
            pending.old.clear();
            pending.watched.clear();
            pending.writes.clear();
        }
        self.scroll_layers.pending.insert(area, pending);
    }

    /// Compares the layout changes of `area` noted since its last paint (`capture_layout`)
    /// with the layout now: the tiles that show what moved, changed size or was written to are
    /// out of date, the others are not.
    fn settle_layout(&mut self, area: NodeId) {
        let Some(pending) = self.scroll_layers.pending.remove(&area) else {
            return;
        };
        if pending.full {
            self.scroll_layers.changed(area);
            return;
        }
        let mut memo = HashMap::new();
        let mut moved: HashSet<NodeId> = HashSet::new();
        // What to redraw: a band of the content, and the node (and its parent then) it is for.
        let mut bands: Vec<(Rect, NodeId, NodeId)> = Vec::new();
        let mut now: HashMap<NodeId, Geo> = HashMap::new();
        for (n, (old, parent)) in &pending.old {
            let new = self.geo_now(*n, area, &mut memo);
            if new != Some(*old) {
                moved.insert(*n);
                bands.push((old.reach, *n, *parent));
            }
            if let Some(g) = new {
                if moved.contains(n) {
                    bands.push((g.reach, *n, *parent));
                }
                now.insert(*n, g);
            }
        }
        // Children that were not there before.
        for p in &pending.watched {
            if !self.exists(*p) {
                continue;
            }
            for c in self.node(*p).children.clone() {
                if !pending.old.contains_key(&c) {
                    moved.insert(c);
                    if let Some(g) = self.geo_now(c, area, &mut memo) {
                        bands.push((g.reach, c, *p));
                    }
                }
            }
        }
        // What was written to changed where it is.
        for w in &pending.writes {
            if !moved.contains(w)
                && let Some(g) = now.get(w)
            {
                let parent = self.node(*w).parent.unwrap_or(area);
                bands.push((g.reach, *w, parent));
            }
        }
        let frame = self.scroll_layers.frame;
        for (band, n, parent) in bands {
            // Inside a node drawn live that stayed where it was: the tiles don't show it.
            let inside = if self.exists(n) && self.node(n).parent.is_some() {
                self.hot_around(n, area)
            } else {
                self.hot_around(parent, area)
            };
            if let Some(hot) = inside
                && !moved.contains(&hot)
            {
                if let Some(a) = self.scroll_layers.areas.get_mut(&area) {
                    a.hot.insert(hot, frame);
                }
                continue;
            }
            self.scroll_layers.changed_region(area, band.y0, band.y1);
        }
        // What kept the change in: the first node around the write that stayed where it was,
        // with all its siblings.
        for w in pending.writes {
            let mut n = w;
            let calm = loop {
                if !self.exists(n) {
                    break None;
                }
                let Some(p) = self.node(n).parent else {
                    break None;
                };
                if !moved.contains(&n)
                    && self
                        .node(p)
                        .children
                        .iter()
                        .all(|c| *c == n || !moved.contains(c))
                {
                    break Some(n);
                }
                if p == area {
                    break None;
                }
                n = p;
            };
            if let Some(c) = calm {
                self.note_candidate(area, c);
            }
        }
    }

    /// `n` (below `area`) changed, and the change stayed in its box: one that keeps changing
    /// is drawn live above the tiles.
    fn note_candidate(&mut self, area: NodeId, n: NodeId) {
        let frame = self.scroll_layers.frame;
        let Some(a) = self.scroll_layers.areas.get_mut(&area) else {
            return;
        };
        if a.hot.len() >= MAX_HOT {
            return;
        }
        let entry = a.candidates.entry(n).or_insert((0, frame));
        if frame.saturating_sub(entry.1) > HOT_WINDOW {
            *entry = (0, frame);
        }
        entry.0 += 1;
        if entry.0 < HOT_CHANGES {
            return;
        }
        a.candidates.remove(&n);
        if a.candidates.len() > 4 * MAX_HOT {
            a.candidates
                .retain(|_, (_, since)| frame.saturating_sub(*since) <= HOT_WINDOW);
        }
        if let Some(reach) = self.hot_fits(area, n) {
            let a = self.scroll_layers.areas.get_mut(&area).unwrap();
            // A live node around others takes their place.
            let inside: Vec<NodeId> = a.hot.keys().copied().collect();
            for h in inside {
                let mut at = Some(h);
                while let Some(x) = at {
                    if x == n {
                        self.scroll_layers
                            .areas
                            .get_mut(&area)
                            .unwrap()
                            .hot
                            .remove(&h);
                        break;
                    }
                    if x == area || !self.exists(x) {
                        break;
                    }
                    at = self.node(x).parent;
                }
            }
            self.scroll_layers
                .areas
                .get_mut(&area)
                .unwrap()
                .hot
                .insert(n, frame);
            // The tiles that show it are rendered again without it.
            self.scroll_layers.drop_band(area, reach.y0, reach.y1);
        }
    }

    /// Whether `n` can be drawn live above the tiles of `area` and look as it does in them;
    /// returns what its paint covers. Not if anything painted after it covers it, if a group
    /// (opacity) or a transform around it would draw it differently, or if it is most of the
    /// viewport.
    fn hot_fits(&self, area: NodeId, n: NodeId) -> Option<Rect> {
        if self.hot_around(n, area).is_some() {
            return None;
        }
        let mut memo = HashMap::new();
        let geo = self.geo_now(n, area, &mut memo)?;
        let viewport = f64::from(self.taffy.unrounded_layout(area).size.height);
        if geo.rect.height() > viewport * HOT_MAX_SHARE {
            return None;
        }
        // What a node's paint covers: its box and what overflows it (`reach` without the
        // margin for glyphs, which barely reach a neighbour), or with its shadows.
        let paint_of = |x: NodeId, g: &Geo| {
            let node = self.node(x);
            if node.style.draws_outside() || (node.ink_below && !node.clip) {
                g.reach
            } else {
                g.reach.inflate(1.0 - INK_MARGIN, 1.0 - INK_MARGIN)
            }
        };
        let covers = paint_of(n, &geo);
        let mut x = n;
        while x != area {
            let node = self.node(x);
            if node.style.transforms() || !node.shown {
                return None;
            }
            if x != n
                && (node.motion.is_some()
                    || node.style.has_layer()
                    || node.style.variants.iter().any(|(_, s)| s.has_layer())
                    || self.is_scroll_area(x))
            {
                return None;
            }
            let p = node.parent?;
            let at = self.origin_in(p, area, &mut memo)?;
            let siblings = &self.node(p).children;
            let i = siblings.iter().position(|c| *c == x)?;
            for s in &siblings[i + 1..] {
                if !self.node(*s).shown {
                    continue;
                }
                let g = self.child_geo(*s, at);
                if !paint_of(*s, &g).intersect(covers).is_zero_area() {
                    return None;
                }
            }
            x = p;
        }
        Some(geo.reach)
    }

    /// Lets go of the live nodes of `area` that are gone or did not change for long; the tiles
    /// that show the place of one that stays are rendered again with it.
    fn cool_down(&mut self, area: NodeId) {
        let frame = self.scroll_layers.frame;
        let Some(a) = self.scroll_layers.areas.get(&area) else {
            return;
        };
        if a.hot.is_empty() {
            return;
        }
        let hot: Vec<(NodeId, u64)> = a.hot.iter().map(|(n, f)| (*n, *f)).collect();
        let mut memo = HashMap::new();
        for (n, last) in hot {
            let geo = self.geo_now(n, area, &mut memo);
            let idle = frame.saturating_sub(last) > HOT_IDLE;
            if geo.is_some() && !idle {
                continue;
            }
            if let Some(a) = self.scroll_layers.areas.get_mut(&area) {
                a.hot.remove(&n);
            }
            // Gone: what took its place was a layout change. Idle: the tiles get it back.
            if let Some(geo) = geo {
                self.scroll_layers
                    .drop_band(area, geo.reach.y0, geo.reach.y1);
            }
        }
    }

    /// The content of virtual list `area` exists between `top` and `bottom` (logical pixels
    /// from the area's origin): a tile is rendered only within.
    pub(crate) fn scroll_layer_realized(&mut self, area: NodeId, top: f64, bottom: f64) {
        if let Some(a) = self.scroll_layers.areas.get_mut(&area) {
            a.realized = Some((top, bottom));
        }
    }

    /// The content between `top` and `bottom` (as above) may differ from what the tiles hold.
    pub(crate) fn scroll_layer_damage(&mut self, area: NodeId, top: f64, bottom: f64) {
        self.scroll_layers.drop_band(area, top, bottom);
    }

    /// Draws the tiles of scroll area `id` instead of its children, when all that cover the
    /// viewport are there, and keeps the tiles around the viewport coming. Returns true if the
    /// children are drawn.
    pub(crate) fn paint_scroll_layer(
        &mut self,
        id: NodeId,
        p: &LayerPaint,
        out: &mut Scene,
    ) -> Layered {
        use crate::pixel_grid::whole;
        #[cfg(feature = "debug-overlay")]
        if crate::debug::on() {
            return Layered::No;
        }
        self.note_nested(id, p);
        // An area inside a tile is part of that tile's picture, as its content is right now.
        if self.scroll_layers.painting {
            return Layered::No;
        }
        let Some(win) = self.window_of(id) else {
            return Layered::No;
        };
        let scale = p.scale;
        let (Some(_), Some(_), Some(vw), Some(vh), Some(shown)) = (
            whole(p.abs.x0 * scale),
            whole(p.abs.y0 * scale),
            whole(p.abs.width() * scale),
            whole(p.abs.height() * scale),
            whole(p.drawn.1 * scale),
        ) else {
            return Layered::No;
        };
        if p.abs.width() < MIN_AREA
            || p.abs.height() < MIN_AREA
            || vw > f64::from(MAX_SIDE)
            || p.drawn.0 != 0.0
            || shown < 0.0
            // Tiles count in `u32` pixels: a list of billions of rows is painted from its rows.
            || shown + vh > MAX_COORD
            || p.content_height * scale > MAX_COORD
        {
            return Layered::No;
        }
        let (vw, vh, shown) = (vw as u32, vh as u32, shown as u32);
        let content = (p.content_height.max(p.abs.height()) * scale).ceil() as u32;
        let frame = self.scroll_layers.frame;
        let layers = &mut self.scroll_layers;
        let area = layers
            .areas
            .entry(id)
            .or_insert_with(|| Area::new(win, frame));
        if area.disabled {
            return Layered::No;
        }
        // A list inside this area has tiles of its own, and scrolling it would drop these
        // every frame: the list is the one to tile.
        if frame.saturating_sub(area.nested) <= NESTED_FRAMES && area.nested > 0 {
            layers.retire_all(id);
            return Layered::No;
        }
        area.last_used = frame;
        let area = layers.areas.get_mut(&id).unwrap();
        let shape = (vw, vh, scale.to_bits());
        if area.shape != shape {
            area.shape = shape;
            area.tile_height = (vh / 2).clamp(256.min(vh), MAX_SIDE);
            layers.retire_all(id);
        }
        if frame.is_multiple_of(30) {
            self.cool_down(id);
        }
        self.settle_layout(id);
        let layers = &mut self.scroll_layers;
        let area = layers.areas.get_mut(&id).unwrap();
        if area.seen == area.generation {
            area.stable += 1;
        } else {
            area.seen = area.generation;
            area.stable = 0;
        }
        let height = area.tile_height;
        let moved = shown.cmp(&area.last_shown);
        if moved != std::cmp::Ordering::Equal {
            area.heading = moved;
        }
        let direction = area.heading;
        area.last_shown = shown;

        let first = shown / height;
        let last = (shown + vh - 1) / height;
        area.view = (first, last);
        let ready = |area: &Area, i: u32| area.tiles.get(&i).is_some_and(|t| t.ready);
        let n_ready = (first..=last).filter(|i| ready(area, *i)).count();
        let total = (last - first + 1) as usize;
        let drawn = content > 0 && n_ready == total;
        let mixed = content > 0 && n_ready > 0 && n_ready < total;
        let mut bands: Vec<(f64, f64)> = Vec::new();
        if drawn || mixed {
            for i in first..=last {
                if let Some(tile) = area.tiles.get(&i).filter(|t| t.ready) {
                    imaging::Painter::new(&mut *out).draw_image(
                        &tile.brush,
                        Affine::translate((
                            p.abs.x0 * scale,
                            p.abs.y0 * scale + f64::from(i * height) - f64::from(shown),
                        )),
                    );
                } else {
                    // The viewport's part of the tile, in logical pixels of the window.
                    let y0 = (f64::from(i * height) - f64::from(shown)).max(0.0);
                    let y1 = (f64::from((i + 1) * height) - f64::from(shown)).min(f64::from(vh));
                    match bands.last_mut() {
                        Some(last) if last.1 == p.abs.y0 + y0 / scale => {
                            last.1 = p.abs.y0 + y1 / scale
                        }
                        _ => bands.push((p.abs.y0 + y0 / scale, p.abs.y0 + y1 / scale)),
                    }
                }
            }
        }
        if drawn {
            layers.counts.from_tiles += 1;
            area.counts.from_tiles += 1;
        } else if mixed {
            layers.counts.mixed += 1;
            area.counts.mixed += 1;
        } else {
            layers.counts.live += 1;
            area.counts.live += 1;
        }

        // Tiles to keep: the viewport and a viewport of margin on each side.
        let margin = vh.div_ceil(height);
        let keep = (first.saturating_sub(margin), last + margin);
        let drop: Vec<u32> = area
            .tiles
            .keys()
            .copied()
            .filter(|i| *i < keep.0 || *i > keep.1)
            .collect();
        for i in drop {
            if let Some(tile) = area.tiles.remove(&i) {
                layers.retired.push((win, tile.data_id.clone()));
            }
        }
        let area = layers.areas.get_mut(&id).unwrap();

        // The next tile to render: what the viewport shows first, then what the scroll is
        // heading to.
        // A frame that is drawn live is the expensive one: leave it some room between the tiles.
        let gap = if drawn {
            1
        } else if mixed {
            2
        } else {
            3
        };
        if area.stable >= area.wait
            && frame.saturating_sub(area.last_build) >= gap
            && !layers.builds.iter().any(|b| b.area == id)
        {
            let realized = area.realized;
            let tiles = &area.tiles;
            let centre = f64::from(shown + vh / 2) / f64::from(height);
            let mut want: Vec<u32> = (keep.0..=keep.1)
                .filter(|i| !tiles.contains_key(i) && f64::from(*i * height) < f64::from(content))
                .filter(|i| {
                    let t0 = f64::from(*i * height) / scale;
                    let t1 = f64::from((*i + 1) * height) / scale;
                    !area.busy.iter().any(|(top, bottom, at)| {
                        frame.saturating_sub(*at) < u64::from(STABLE_FRAMES)
                            && *top < t1
                            && t0 < *bottom
                    })
                })
                .filter(|i| {
                    realized.is_none_or(|(top, bottom)| {
                        let t0 = f64::from(*i * height) / scale;
                        let t1 = (f64::from((*i + 1) * height).min(f64::from(content))) / scale;
                        t0 >= top - 0.5 && t1 <= bottom + 0.5
                    })
                })
                .collect();
            want.sort_by(|a, b| {
                let key = |i: &u32| {
                    let visible = *i >= first && *i <= last;
                    let ahead = match direction {
                        std::cmp::Ordering::Greater => f64::from(*i) + 0.5 >= centre,
                        std::cmp::Ordering::Less => f64::from(*i) + 0.5 <= centre,
                        std::cmp::Ordering::Equal => true,
                    };
                    let distance = (f64::from(*i) + 0.5 - centre).abs();
                    (!visible, !ahead, distance)
                };
                let (ka, kb) = (key(a), key(b));
                ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
            });
            let cost = vw as usize * height as usize * 4;
            let visible = |i: u32| (first..=last).contains(&i);
            if let Some(index) = want
                .first()
                .copied()
                .filter(|i| self.scroll_layers.make_room(cost, visible(*i)))
            {
                // Tiles that last are worth rendering sooner.
                if let Some(area) = self.scroll_layers.areas.get_mut(&id) {
                    area.wait = (area.wait / 2).max(STABLE_FRAMES);
                    area.last_build = frame;
                }
                self.render_tile(id, win, p, index, (vw, content));
            }
        }
        if drawn {
            Layered::All
        } else if mixed {
            Layered::Partial(bands)
        } else {
            Layered::No
        }
    }

    /// An area with a lot of content (a list) tells the tiled areas around it.
    fn note_nested(&mut self, id: NodeId, p: &LayerPaint) {
        if p.abs.height() < MIN_AREA
            || p.abs.width() < MIN_AREA
            || p.content_height < 2.0 * p.abs.height()
            || self.scroll_layers.areas.is_empty()
        {
            return;
        }
        let frame = self.scroll_layers.frame;
        let mut at = self.node(id).parent;
        while let Some(n) = at {
            if let Some(area) = self.scroll_layers.areas.get_mut(&n) {
                area.nested = frame;
            }
            at = self.node(n).parent;
        }
    }

    fn render_tile(
        &mut self,
        id: NodeId,
        win: WinId,
        p: &LayerPaint,
        index: u32,
        size: (u32, u32),
    ) {
        let scale = p.scale;
        let layers = &mut self.scroll_layers;
        let Some(area) = layers.areas.get_mut(&id) else {
            return;
        };
        let top = index * area.tile_height;
        let height = area.tile_height.min(size.1 - top);
        layers.counts.rendered += 1;
        area.counts.rendered += 1;
        layers.painting = true;
        let (brush, data_id) = placeholder(size.0, height);
        area.tiles.insert(
            index,
            Tile {
                brush,
                data_id: data_id.clone(),
                ready: false,
                frame: layers.frame,
            },
        );
        let top_logical = f64::from(top) / scale;
        let band = Rect::new(
            p.abs.x0,
            p.abs.y0 + top_logical,
            p.abs.x1,
            p.abs.y0 + top_logical + f64::from(height) / scale,
        );
        let xf = Affine::translate((-p.abs.x0 * scale, -(p.abs.y0 + top_logical) * scale))
            * Affine::scale(scale);
        let mut scene = Scene::new();
        // The nodes drawn live are left out.
        let skipping = self.scroll_layers.skip_hot.replace(id);
        // Glyphs can reach out of the box of their line: what is drawn near the tile counts.
        self.paint_children_for_layer(
            id,
            Vec2::new(p.abs.x0, p.abs.y0),
            p.at,
            band.inflate(0.0, INK_MARGIN),
            xf,
            &mut scene,
        );
        let layers = &mut self.scroll_layers;
        layers.skip_hot = skipping;
        layers.painting = false;
        layers.builds.push(Build {
            scene,
            width: size.0,
            height,
            data_id,
            win,
            area: id,
            index,
        });
    }
}

#[cfg(all(test, feature = "testing", not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    use crate::prelude::*;
    use crate::testing::Harness;
    use crate::tree::with_tree;

    const SIZE: (u32, u32) = (400, 600);

    /// One frame as a host draws it: the tree, the tiles the frame asked for, the GPU.
    /// `None` without a GPU adapter.
    fn frame(harness: &mut Harness, scale: f64) -> Option<Vec<u8>> {
        harness.pump();
        let win = harness.window();
        let mut scene = Scene::new();
        let (builds, retired) = with_tree(|t| {
            t.frame_into(win, scale, &mut scene);
            t.scroll_layers.take_work(win)
        });
        let (w, h) = (
            (f64::from(SIZE.0) * scale).round() as u32,
            (f64::from(SIZE.1) * scale).round() as u32,
        );
        let (pixels, built) = crate::render::offscreen_with_tiles(&scene, &builds, &retired, w, h)?;
        with_tree(|t| {
            for (build, ok) in builds.iter().zip(built) {
                t.scroll_layers.finished(build, ok);
            }
        });
        Some(pixels.expect("GPU rendering failed"))
    }

    fn page(id: Rc<Cell<Option<taffy::NodeId>>>) -> impl View {
        let rows = (0..80).map(|i| {
            row((
                text(format!("Row {i}")).bold(),
                text("a line that is some text").style(|s| s.fill_width()),
            ))
            .style(move |s| {
                s.height(37.0)
                    .padding(6.0)
                    .gap(8.0)
                    .background(if i % 2 == 0 {
                        Color::from_rgba8(30, 120, 220, 60)
                    } else {
                        Color::WHITE
                    })
            })
        });
        let element = scroll(column(rows.collect::<Vec<_>>()).style(|s| s.gap(0.0))).build();
        id.set(Some(element.id));
        element
    }

    fn differs(a: &[u8], b: &[u8]) -> usize {
        a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) > 1).count()
    }

    /// Tiles are the same pixels as the live content, at every offset, on and off the grid of
    /// whole logical pixels, and the area really is drawn from them.
    fn same_as_live(scale: f64) {
        FORCED.set(Some(true));
        let id = Rc::new(Cell::new(None));
        let mut harness = Harness::with_size(SIZE.0, SIZE.1, {
            let id = id.clone();
            move || page(id)
        });
        let area = id.get().expect("the page was built");
        for offset in [0.0, 1.0, 140.5, 333.0, 700.25, 1500.0] {
            with_tree(|t| t.scroll_to(area, 0.0, offset));
            // The tiles are rendered one a frame, and used once they all cover the viewport.
            for _ in 0..12 {
                if frame(&mut harness, scale).is_none() {
                    FORCED.set(None);
                    return;
                }
            }
            with_tree(|t| t.scroll_layers.counts = Default::default());
            let tiled = frame(&mut harness, scale).unwrap();
            let used = with_tree(|t| t.scroll_layers.counts.from_tiles);
            assert_eq!(used, 1, "offset {offset}: drawn from tiles");
            FORCED.set(Some(false));
            let live = frame(&mut harness, scale).unwrap();
            FORCED.set(Some(true));
            assert_eq!(
                differs(&tiled, &live),
                0,
                "offset {offset} at scale {scale}: tiles and live content differ"
            );
        }
        FORCED.set(None);
    }

    #[test]
    fn tiles_match_the_live_content() {
        same_as_live(1.0);
    }

    #[test]
    fn tiles_match_the_live_content_at_scale_two() {
        same_as_live(2.0);
    }

    #[test]
    fn a_change_below_the_area_shows() {
        FORCED.set(Some(true));
        let label = signal("before".to_owned());
        let mut harness = Harness::with_size(SIZE.0, SIZE.1, move || {
            scroll(
                column(
                    (0..60)
                        .map(|i| {
                            if i == 10 {
                                text(move || label.get()).style(|s| s.height(40.0)).build()
                            } else {
                                text(format!("Row {i}")).style(|s| s.height(40.0)).build()
                            }
                        })
                        .collect::<Vec<_>>(),
                )
                .style(|s| s.gap(0.0)),
            )
        });
        let mut before = None;
        for _ in 0..12 {
            before = frame(&mut harness, 1.0);
            if before.is_none() {
                FORCED.set(None);
                return;
            }
        }
        label.set("after the change".to_owned());
        for _ in 0..12 {
            frame(&mut harness, 1.0);
        }
        let after = frame(&mut harness, 1.0).unwrap();
        FORCED.set(Some(false));
        let live = frame(&mut harness, 1.0).unwrap();
        FORCED.set(None);
        assert_ne!(differs(&before.unwrap(), &after), 0, "the change shows");
        assert_eq!(differs(&after, &live), 0, "and matches the live content");
    }

    /// A paint change in one row drops the tiles that show it and no others: the frame after it
    /// is drawn from the other tiles and the live row, and looks like the live content.
    #[test]
    fn a_paint_change_drops_only_its_tiles() {
        FORCED.set(Some(true));
        let tint = signal(false);
        let mut harness = Harness::with_size(SIZE.0, SIZE.1, move || {
            scroll(
                column(
                    (0..60)
                        .map(|i| {
                            text(format!("Row {i}"))
                                .style(move |s| {
                                    s.height(40.0).background(if i == 10 && tint.get() {
                                        Color::from_rgb8(220, 40, 40)
                                    } else {
                                        Color::WHITE
                                    })
                                })
                                .build()
                        })
                        .collect::<Vec<_>>(),
                )
                .style(|s| s.gap(0.0)),
            )
        });
        let mut before = None;
        for _ in 0..16 {
            before = frame(&mut harness, 1.0);
            if before.is_none() {
                FORCED.set(None);
                return;
            }
        }
        let kept = with_tree(|t| {
            t.scroll_layers
                .areas
                .values()
                .map(|a| a.tiles.len())
                .sum::<usize>()
        });
        tint.set(true);
        with_tree(|t| t.scroll_layers.counts = Default::default());
        let after = frame(&mut harness, 1.0).unwrap();
        let counts = with_tree(|t| t.scroll_layers.counts);
        let left = with_tree(|t| {
            t.scroll_layers
                .areas
                .values()
                .map(|a| a.tiles.len())
                .sum::<usize>()
        });
        FORCED.set(Some(false));
        let live = frame(&mut harness, 1.0).unwrap();
        FORCED.set(None);
        assert!(
            left > 0 && left < kept,
            "some tiles stay ({left} of {kept})"
        );
        assert_eq!(counts.mixed, 1, "drawn from tiles and the live row");
        assert_ne!(differs(&before.unwrap(), &after), 0, "the change shows");
        assert_eq!(differs(&after, &live), 0, "and matches the live content");
    }

    /// A virtual list builds and drops rows as it scrolls, up and down, and what its tiles show
    /// is what the rows show, with data that changed while a row did not exist.
    #[test]
    fn a_virtual_list_matches_the_live_content_while_it_scrolls() {
        FORCED.set(Some(true));
        let label = signal("old".to_owned());
        let id = Rc::new(Cell::new(None));
        let mut harness = Harness::with_size(SIZE.0, SIZE.1, {
            let id = id.clone();
            move || {
                let list = virtual_list(
                    || 200,
                    move |i| {
                        let shown = if i % 17 == 0 {
                            label.get()
                        } else {
                            String::new()
                        };
                        text(format!("Row {i} {shown}")).style(move |s| {
                            s.height(37.0).fill_width().background(if i % 2 == 0 {
                                Color::from_rgb8(235, 240, 250)
                            } else {
                                Color::WHITE
                            })
                        })
                    },
                )
                .build();
                id.set(Some(list.id));
                list
            }
        });
        let area = id.get().expect("the list was built");
        let mut offsets: Vec<f64> = (0..40).map(|i| f64::from(i) * 130.0).collect();
        offsets.extend((0..40).rev().map(|i| f64::from(i) * 111.0));
        let mut from_tiles = 0;
        for (step, offset) in offsets.into_iter().enumerate() {
            if step == 12 {
                label.set("changed".to_owned());
            }
            with_tree(|t| t.scroll_to(area, 0.0, offset));
            for _ in 0..10 {
                if frame(&mut harness, 1.0).is_none() {
                    FORCED.set(None);
                    return;
                }
            }
            with_tree(|t| t.scroll_layers.counts = Default::default());
            let tiled = frame(&mut harness, 1.0).unwrap();
            from_tiles += with_tree(|t| t.scroll_layers.counts.from_tiles);
            FORCED.set(Some(false));
            let live = frame(&mut harness, 1.0).unwrap();
            FORCED.set(Some(true));
            assert_eq!(differs(&tiled, &live), 0, "step {step} at offset {offset}");
        }
        FORCED.set(None);
        assert!(
            from_tiles >= 60,
            "drawn from tiles in {from_tiles} of 80 steps"
        );
    }
    /// Content that keeps changing (a ticking number, a bar that grows, inside boxes that keep
    /// their size) is drawn live above the tiles: the tiles stay, and the window looks like the
    /// live content after every change.
    #[test]
    fn changing_content_is_drawn_live_above_the_tiles() {
        FORCED.set(Some(true));
        let tick = signal(0u32);
        let mut harness = Harness::with_size(SIZE.0, SIZE.1, move || {
            scroll(
                column(
                    (0..60)
                        .map(|i| {
                            let label = if i == 3 {
                                text(move || format!("{} items", tick.get() * 37 % 1000))
                                    .style(|s| s.width(120.0))
                                    .into_any()
                            } else {
                                text(format!("Row {i}")).into_any()
                            };
                            let bar = container(empty()).style(move |s| {
                                let w = if i == 5 {
                                    f64::from(tick.get() * 13 % 100)
                                } else {
                                    40.0
                                };
                                s.width(w)
                                    .height(8.0)
                                    .background(Color::from_rgb8(30, 120, 220))
                            });
                            row((
                                label,
                                container(bar).style(|s| {
                                    s.width(100.0).background(Color::from_rgb8(230, 230, 230))
                                }),
                            ))
                            .style(move |s| {
                                s.height(40.0).gap(8.0).background(if i % 2 == 0 {
                                    Color::from_rgba8(30, 120, 220, 40)
                                } else {
                                    Color::WHITE
                                })
                            })
                            .build()
                        })
                        .collect::<Vec<_>>(),
                )
                .style(|s| s.gap(0.0)),
            )
        });
        for _ in 0..12 {
            if frame(&mut harness, 1.0).is_none() {
                FORCED.set(None);
                return;
            }
        }
        let mut from_tiles = 0;
        for step in 1..=40 {
            tick.set(step);
            with_tree(|t| t.scroll_layers.counts = Default::default());
            let tiled = frame(&mut harness, 1.0).unwrap();
            from_tiles += with_tree(|t| t.scroll_layers.counts.from_tiles);
            if step % 8 == 0 {
                FORCED.set(Some(false));
                let live = frame(&mut harness, 1.0).unwrap();
                FORCED.set(Some(true));
                assert_eq!(differs(&tiled, &live), 0, "step {step}");
            }
        }
        let hot = with_tree(|t| {
            t.scroll_layers
                .areas
                .values()
                .map(|a| a.hot.len())
                .sum::<usize>()
        });
        FORCED.set(None);
        assert!(hot >= 2, "the ticking label and the bar are live ({hot})");
        assert!(
            from_tiles >= 30,
            "drawn from tiles in {from_tiles} of 40 frames"
        );
    }

    /// A row that grows pushes the rows below it down: the tiles below are rendered again, and
    /// the window looks like the live content.
    #[test]
    fn a_row_that_grows_moves_the_rows_below() {
        FORCED.set(Some(true));
        let tall = signal(false);
        let mut harness = Harness::with_size(SIZE.0, SIZE.1, move || {
            scroll(
                column(
                    (0..60)
                        .map(|i| {
                            text(format!("Row {i}"))
                                .style(move |s| {
                                    s.height(if i == 4 && tall.get() { 90.0 } else { 40.0 })
                                        .background(if i % 2 == 0 {
                                            Color::from_rgba8(30, 120, 220, 40)
                                        } else {
                                            Color::WHITE
                                        })
                                })
                                .build()
                        })
                        .collect::<Vec<_>>(),
                )
                .style(|s| s.gap(0.0)),
            )
        });
        for _ in 0..16 {
            if frame(&mut harness, 1.0).is_none() {
                FORCED.set(None);
                return;
            }
        }
        for step in 0..6 {
            tall.set(step % 2 == 0);
            for _ in 0..12 {
                frame(&mut harness, 1.0);
            }
            let tiled = frame(&mut harness, 1.0).unwrap();
            FORCED.set(Some(false));
            let live = frame(&mut harness, 1.0).unwrap();
            FORCED.set(Some(true));
            assert_eq!(differs(&tiled, &live), 0, "step {step}");
        }
        FORCED.set(None);
    }
}
