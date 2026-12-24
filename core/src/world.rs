//! The map built into BridgeCraft: land, large lakes, borders and cities. The data
//! is made from Natural Earth by tools/worldmap.py, and is drawn here one square at
//! a time, at any zoom. No network is involved.
use crate::geo::Spot;
use crate::map::{flat, Flat, Tile};
use image::{Rgb, RgbImage};
use std::io::Read;
use std::sync::OnceLock;

/// From this level on, the detailed coastline is used.
const NEAR: u8 = 5;

/// A line or an outline, and the box around it: left, top, right, bottom.
struct Shape { points: Vec<[f32; 2]>, around: [f32; 4] }
struct Layers { land: Vec<Shape>, lakes: Vec<Shape>, borders: Vec<Shape>, disputed: Vec<Shape> }

pub struct City {
    pub name: String,
    pub spot: Spot,
    pub at: Flat,
    /// The zoom from which it deserves its name on the map.
    pub from_zoom: f64,
}

pub struct World {
    far: Layers,
    near: Layers,
    /// The most important first.
    pub cities: Vec<City>,
}

pub struct Paint { pub water: [u8; 3], pub land: [u8; 3], pub border: [u8; 3] }

/// Reads numbers of any size from the packed data.
struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn number(&mut self) -> Option<u64> {
        let mut n = 0;
        for shift in (0..64).step_by(7) {
            let (b, rest) = self.0.split_first()?;
            self.0 = rest;
            n |= u64::from(b & 127) << shift;
            if b & 128 == 0 { return Some(n) }
        }
        None
    }
    fn signed(&mut self) -> Option<i64> { self.number().map(|n| (n >> 1) as i64 ^ -((n & 1) as i64)) }
    fn text(&mut self) -> Option<String> {
        let len = self.number()? as usize;
        let (s, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        String::from_utf8(s.to_vec()).ok()
    }
    fn shapes(&mut self) -> Option<Vec<Shape>> {
        let (mut x, mut y) = (0, 0);
        (0..self.number()?).map(|_| {
            let mut around = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            let points = (0..self.number()?).map(|_| {
                x += self.signed()?;
                y += self.signed()?;
                // Not `flat`, which would bring the east side of the date line around to the west.
                let p = [(x as f64 / STEPS / 360.0 + 0.5) as f32, flat(Spot { lat: y as f64 / STEPS, lon: 0.0 })[1] as f32];
                around = [around[0].min(p[0]), around[1].min(p[1]), around[2].max(p[0]), around[3].max(p[1])];
                Some(p)
            }).collect::<Option<_>>()?;
            Some(Shape { points, around })
        }).collect()
    }
    fn layers(&mut self) -> Option<Layers> { Some(Layers { land: self.shapes()?, lakes: self.shapes()?, borders: self.shapes()?, disputed: self.shapes()? }) }
    fn city(&mut self) -> Option<City> {
        let (lon, lat) = (self.signed()? as f64 / STEPS, self.signed()? as f64 / STEPS);
        let spot = Spot { lat, lon };
        Some(City { from_zoom: self.number()? as f64 / 10.0, name: self.text()?, spot, at: flat(spot) })
    }
}
/// Positions are kept to a thousandth of a degree.
const STEPS: f64 = 1000.0;

fn load() -> Option<World> {
    let mut all = Vec::new();
    flate2::read::ZlibDecoder::new(&include_bytes!("../assets/world.bin")[..]).read_to_end(&mut all).ok()?;
    let mut r = Reader(all.strip_prefix(b"BCMAP1")?);
    let (far, near) = (r.layers()?, r.layers()?);
    let cities = (0..r.number()?).map(|_| r.city()).collect::<Option<_>>()?;
    r.0.is_empty().then_some(World { far, near, cities })
}

static WORLD: OnceLock<World> = OnceLock::new();
/// Unpacked the first time it is asked for, which takes a moment.
pub fn world() -> &'static World { WORLD.get_or_init(|| load().expect("the built-in map is complete")) }
/// For the window, which can't wait: the map once someone else has unpacked it.
pub fn ready() -> Option<&'static World> { WORLD.get() }

impl World {
    /// The city closest to a place, and how many kilometres away it is.
    pub fn nearest(&self, s: Spot) -> Option<(&City, f64)> {
        self.cities.iter().map(|c| (c, c.spot.km_to(s))).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// One square of the map, `side` pixels wide.
    pub fn draw(&self, tile: Tile, side: u32, paint: &Paint) -> RgbImage {
        let layers = if tile.level < NEAR { &self.far } else { &self.near };
        let view = View { scale: (tile.level as f64).exp2() * side as f64, left: tile.x as f64 * side as f64, top: tile.y as f64 * side as f64, side: side as usize };
        let (land, lakes) = (view.filled(&layers.land), view.filled(&layers.lakes));
        // About a point wide on a sharp screen. Those that are disputed are fainter.
        let borders = view.lines(&layers.borders, 1.6);
        let disputed = view.lines(&layers.disputed, 1.2);
        let mix = |a: [f32; 3], b: [u8; 3], n: f32| [0, 1, 2].map(|i| a[i] + (b[i] as f32 - a[i]) * n);
        RgbImage::from_fn(side, side, |x, y| {
            let i = (y * side + x) as usize;
            let c = mix(paint.water.map(f32::from), paint.land, land[i]);
            let c = mix(c, paint.water, lakes[i]);
            let c = mix(c, paint.border, borders[i].max(disputed[i] * 0.5));
            Rgb(c.map(|v| v.round() as u8))
        })
    }
}

/// The square being drawn, in pixels of the whole world at its level.
struct View { scale: f64, left: f64, top: f64, side: usize }

impl View {
    fn pixel(&self, p: [f32; 2]) -> [f64; 2] { [p[0] as f64 * self.scale - self.left, p[1] as f64 * self.scale - self.top] }
    /// The box around a shape, in pixels.
    fn sees(&self, s: &Shape, edge: f64) -> bool {
        let ([a, b], [c, d]) = (self.pixel([s.around[0], s.around[1]]), self.pixel([s.around[2], s.around[3]]));
        let side = self.side as f64 + edge;
        a < side && b < side && c > -edge && d > -edge
    }

    /// How much of each pixel the shapes cover. Every edge notes how much it adds
    /// to all pixels to its right; a sum along each row then gives the cover.
    fn filled(&self, shapes: &[Shape]) -> Vec<f32> {
        // One more in each row for what lies past its end.
        let row = self.side + 1;
        let mut sums = vec![0.0f32; row * self.side];
        for s in shapes.iter().filter(|s| self.sees(s, 0.0)) {
            let mut from = self.pixel(s.points[s.points.len() - 1]);
            for p in &s.points {
                let to = self.pixel(*p);
                self.edge(&mut sums, from, to);
                from = to;
            }
        }
        sums.chunks(row).flat_map(|r| r[..self.side].iter().scan(0.0f32, |sum, v| { *sum += v; Some(sum.abs().min(1.0)) })).collect()
    }

    fn edge(&self, sums: &mut [f32], from: [f64; 2], to: [f64; 2]) {
        let side = self.side as f64;
        let (up, a, b) = if from[1] < to[1] { (1.0, from, to) } else { (-1.0, to, from) };
        if b[1] <= 0.0 || a[1] >= side || a[1] == b[1] || a[0].min(b[0]) >= side { return }
        let slope = (b[0] - a[0]) / (b[1] - a[1]);
        let x = |y: f64| a[0] + (y - a[1]) * slope;
        let (start, end) = (a[1].max(0.0), b[1].min(side));
        for row in start as usize..(end.ceil() as usize).min(self.side) {
            let (y0, y1) = (start.max(row as f64), end.min(row as f64 + 1.0));
            if y1 <= y0 { continue }
            self.piece(&mut sums[row * (self.side + 1)..][..self.side + 1], [x(y0), x(y1)], (y1 - y0) * up);
        }
    }

    /// The part of an edge inside one row, going from one x to another over `high`.
    fn piece(&self, row: &mut [f32], [a, b]: [f64; 2], high: f64) {
        let side = self.side as f64;
        let (left, right) = (a.min(b), a.max(b));
        if right <= 0.0 { row[0] += high as f32; return }
        if left >= side { return }
        let wide = right - left;
        // How much of the height falls before an x.
        let before = |x: f64| if wide < 1e-9 { if x > left { 1.0 } else { 0.0 } } else { ((x - left) / wide).clamp(0.0, 1.0) };
        let outside = before(0.0);
        row[0] += (outside * high) as f32;
        for column in left.max(0.0) as usize..=(right.min(side) as usize).min(self.side - 1) {
            let (x0, x1) = (column as f64, column as f64 + 1.0);
            let share = before(x1) - before(x0);
            if share <= 0.0 { continue }
            // The middle of this piece says how much of the pixel is to its right.
            let middle = (left.max(x0) + right.min(x1)) / 2.0;
            let covered = share * high * (x1 - middle);
            row[column] += covered as f32;
            row[column + 1] += (share * high - covered) as f32;
        }
    }

    /// How much a line of this width covers each pixel.
    fn lines(&self, shapes: &[Shape], wide: f64) -> Vec<f32> {
        let mut out = vec![0.0f32; self.side * self.side];
        for s in shapes.iter().filter(|s| self.sees(s, wide)) {
            for pair in s.points.windows(2) { self.line(&mut out, self.pixel(pair[0]), self.pixel(pair[1]), wide / 2.0) }
        }
        out
    }

    fn line(&self, out: &mut [f32], a: [f64; 2], b: [f64; 2], half: f64) {
        let reach = half + 0.5;
        let side = self.side as f64;
        let (d, long) = ([b[0] - a[0], b[1] - a[1]], (b[0] - a[0]).hypot(b[1] - a[1]));
        let rows = (a[1].min(b[1]) - reach).max(0.0) as usize..(a[1].max(b[1]) + reach).ceil().clamp(0.0, side) as usize;
        if a[0].max(b[0]) < -reach || a[0].min(b[0]) > side + reach { return }
        for y in rows {
            let middle = y as f64 + 0.5;
            // Only the pixels that the line can touch in this row.
            let (mut from, mut to) = (a[0].min(b[0]) - reach, a[0].max(b[0]) + reach);
            if d[1].abs() > 1e-9 {
                let x = a[0] + (middle - a[1]) / d[1] * d[0];
                let spread = reach * long / d[1].abs();
                (from, to) = (from.max(x - spread), to.min(x + spread));
            }
            for x in from.max(0.0) as usize..to.ceil().clamp(0.0, side) as usize {
                let p = [x as f64 + 0.5 - a[0], middle - a[1]];
                let t = if long > 0.0 { ((p[0] * d[0] + p[1] * d[1]) / (long * long)).clamp(0.0, 1.0) } else { 0.0 };
                let off = (p[0] - t * d[0]).hypot(p[1] - t * d[1]);
                let i = y * self.side + x;
                out[i] = out[i].max((reach - off).clamp(0.0, 1.0) as f32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PAINT: Paint = Paint { water: [0; 3], land: [200; 3], border: [250; 3] };
    /// The colour at a place, at a level.
    fn at(lat: f64, lon: f64, level: u8) -> u8 {
        const SIDE: u32 = 64;
        let n = (level as f64).exp2();
        let [x, y] = flat(Spot { lat, lon }).map(|v| v * n);
        let t = world().draw(Tile { level, x: x as u32, y: y as u32 }, SIDE, &PAINT);
        t.get_pixel((x.fract() * SIDE as f64) as u32, (y.fract() * SIDE as f64) as u32)[0]
    }

    #[test]
    fn land_is_land_and_water_is_water() {
        for level in [4, 6, 11, 18] {
            for (lat, lon, land) in [(23.0, 10.0, true), (-25.0, 134.0, true), (0.0, -30.0, false), (43.5, -87.0, false), (42.0, 51.0, false), (-85.0, 40.0, true), (66.5, 179.0, true), (66.5, -179.0, true)] {
                let c = at(lat, lon, level);
                assert!(if land { c >= 190 } else { c <= 10 }, "{lat} {lon} at {level}: {c}");
            }
        }
    }
    #[test]
    fn squares_fit_together() {
        // The same stretch of coast, drawn as one square and as four.
        let (big, side) = (Tile { level: 6, x: 33, y: 19 }, 64);
        let whole = world().draw(big, side * 2, &PAINT);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let part = world().draw(Tile { level: 7, x: big.x * 2 + dx, y: big.y * 2 + dy }, side, &PAINT);
            for (x, y, p) in part.enumerate_pixels() {
                let other = whole.get_pixel(dx * side + x, dy * side + y);
                assert!(p[0].abs_diff(other[0]) <= 2, "{dx} {dy}, {x} {y}: {p:?} {other:?}");
            }
        }
        assert!(whole.pixels().any(|p| p[0] == 0) && whole.pixels().any(|p| p[0] >= 200), "a coast was meant");
    }
    #[test]
    fn cities_are_where_they_belong() {
        let w = world();
        assert!(w.cities.len() > 7000 && w.cities.windows(2).all(|c| c[0].from_zoom <= c[1].from_zoom));
        let (c, km) = w.nearest(Spot { lat: 59.9, lon: 10.7 }).unwrap();
        assert!(c.name == "Oslo" && km < 20.0, "{} {km}", c.name);
        for c in &w.cities { assert!(!c.name.is_empty() && Spot::new(c.spot.lat, c.spot.lon).is_some() && !c.name.chars().any(char::is_control), "{}", c.name) }
    }
}
