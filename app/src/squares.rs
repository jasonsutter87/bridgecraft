//! The map's picture comes in squares. They are made on background threads, only
//! those in view, and kept for a while.
use crate::theme::color;
use bridgecraft_core::background::{self, Next};
use bridgecraft_core::clock::Instant;
use bridgecraft_core::map::{Sight, Tile};
use bridgecraft_core::world::{world, Paint};
use eframe::egui::{self, pos2, vec2, Color32, ColorImage, Painter, Rect, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;

/// Enough for a large window and a step back. Each takes a megabyte or less.
const KEEP: usize = 64;
/// How wide the squares of the built-in map are, in pixels.
const SIDE: u32 = 512;

#[derive(Default)]
struct Wanted { now: Vec<Tile>, busy: Vec<Tile>, closed: bool }
type Queue = Arc<(Mutex<Wanted>, Condvar)>;

/// Nothing for a square that can't be had.
struct Slot { picture: Option<TextureHandle>, used: u64, since: Instant }

pub struct Squares {
    queue: Queue,
    made: mpsc::Receiver<(Tile, Option<ColorImage>)>,
    kept: HashMap<Tile, Slot>,
    clock: u64,
    /// Start with a picture of the whole world, so that there is something to look at.
    world_first: bool,
}

impl Drop for Squares {
    fn drop(&mut self) { self.queue.0.lock().unwrap().closed = true; self.queue.1.notify_all() }
}

impl Squares {
    /// The map inside the app. It needs nothing from anywhere else.
    pub fn built_in(ctx: &egui::Context) -> Squares {
        let mut all = Squares::new(ctx, 1, |t| {
            let rgb = |c: Color32| [c.r(), c.g(), c.b()];
            let paint = Paint { water: rgb(color::WATER), land: rgb(color::LAND), border: rgb(color::FRONTIER) };
            Some(ColorImage::from_rgb([SIDE as usize; 2], world().draw(t, SIDE, &paint).as_raw()))
        });
        all.world_first = true;
        all
    }

    pub fn new(ctx: &egui::Context, workers: usize, make: impl Fn(Tile) -> Option<ColorImage> + Send + Sync + 'static) -> Squares {
        let queue = Queue::default();
        let (tx, made) = mpsc::channel();
        let make = Arc::new(make);
        for _ in 0..workers {
            let (queue, tx, ctx, make) = (queue.clone(), tx.clone(), ctx.clone(), make.clone());
            background::keep(move || {
                let t = match next(&queue) { Ok(t) => t, Err(next) => return next };
                let picture = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(t))).unwrap_or(None);
                if tx.send((t, picture)).is_err() { return Next::Stop }
                queue.0.lock().unwrap().busy.retain(|b| *b != t);
                ctx.request_repaint();
                Next::Again
            });
        }
        Squares { queue, made, kept: HashMap::new(), clock: 0, world_first: false }
    }

    /// The level whose squares look sharp at this zoom without being drawn too small.
    pub fn level(zoom: f64, pixels: f32) -> u8 { (zoom + (pixels as f64 * 256.0 / SIDE as f64).log2()).round().clamp(0.0, bridgecraft_core::map::MOST_ZOOM) as u8 }

    /// Draws what is there, and asks for what isn't. A larger square stands in meanwhile.
    pub fn draw(&mut self, painter: &Painter, area: Rect, sight: &Sight, level: u8, ask: bool) {
        /// Then a square that couldn't be had is tried again.
        const LATER: Duration = Duration::from_secs(35);
        self.clock += 1;
        while let Ok((t, picture)) = self.made.try_recv() {
            let picture = picture.map(|p| painter.ctx().load_texture("map", p, TextureOptions::LINEAR));
            self.kept.insert(t, Slot { picture, used: self.clock, since: Instant::now() });
        }
        let mut in_view = sight.tiles(level);
        // From the middle outwards.
        let far = |[x, y]: [f64; 2], side: f64| (x + side / 2.0 - sight.size[0] / 2.0).hypot(y + side / 2.0 - sight.size[1] / 2.0);
        in_view.sort_by(|a, b| far(a.1, a.2).total_cmp(&far(b.1, b.2)));
        let mut missing = vec![];
        for (tile, [x, y], side) in &in_view {
            let r = Rect::from_min_size(area.min + vec2(*x as f32, *y as f32), vec2(*side as f32, *side as f32));
            let have = self.kept.get(tile).is_some_and(|s| s.picture.is_some() || s.since.elapsed() < LATER);
            if ask && !have && !missing.contains(tile) { missing.push(*tile) }
            self.paint(painter, *tile, r);
        }
        if self.world_first && self.kept.is_empty() { missing.insert(0, Tile { level: 0, x: 0, y: 0 }) }
        {
            let mut q = self.queue.0.lock().unwrap();
            missing.retain(|t| !q.busy.contains(t));
            missing.reverse(); // the last one is taken first
            q.now = missing;
        }
        self.queue.1.notify_all();
        self.forget();
    }

    /// Forgets what was asked for and isn't being made yet.
    pub fn rest(&self) { self.queue.0.lock().unwrap().now.clear() }

    fn paint(&mut self, painter: &Painter, tile: Tile, r: Rect) {
        /// Enlarged more than this it is only a blur.
        const STAND_INS: u8 = 3;
        // Which part of the square that is drawn this one is.
        let (mut from, mut part) = (tile, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
        loop {
            if let Some(Slot { picture: Some(p), used, .. }) = self.kept.get_mut(&from) {
                *used = self.clock;
                painter.image(p.id(), r, part, Color32::WHITE);
                return;
            }
            let Some(parent) = from.parent().filter(|p| p.level + STAND_INS >= tile.level) else { return };
            let corner = vec2((from.x % 2) as f32, (from.y % 2) as f32) * 0.5;
            part = Rect::from_min_size(pos2(part.min.x * 0.5, part.min.y * 0.5) + corner, part.size() * 0.5);
            from = parent;
        }
    }

    fn forget(&mut self) {
        let mut old: Vec<(u64, Tile)> = self.kept.iter().filter(|(_, s)| s.used < self.clock).map(|(t, s)| (s.used, *t)).collect();
        old.sort_unstable();
        let extra = self.kept.len().saturating_sub(KEEP);
        for (_, t) in old.into_iter().take(extra) { self.kept.remove(&t); }
    }
}

fn next(queue: &(Mutex<Wanted>, Condvar)) -> Result<Tile, Next> {
    let mut q = queue.0.lock().unwrap();
    loop {
        if q.closed { return Err(Next::Stop) }
        if let Some(t) = q.now.pop() { q.busy.push(t); return Ok(t) }
        q = background::until(&queue.1, q).ok_or(Next::Rest)?;
    }
}
