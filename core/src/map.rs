//! The map's geometry: a round Earth on a flat square, which part of it is in
//! view, and which photos are close enough together to share a hotspot.
use crate::geo::Spot;
use std::f64::consts::{PI, TAU};

/// How wide the whole world is at zoom 0. Each step doubles it, as on web maps.
pub const WORLD: f64 = 256.0;
pub const MOST_ZOOM: f64 = 18.0;
/// The square map ends here. Past it, distances grow without end.
const EDGE: f64 = 85.051_128_779_806_59;

/// A place on the square map: 0 to 1 from the date line eastwards, and from north to south.
pub type Flat = [f64; 2];

pub fn flat(s: Spot) -> Flat {
    let lat = s.lat.clamp(-EDGE, EDGE).to_radians();
    [(s.lon / 360.0 + 0.5).rem_euclid(1.0), 0.5 - lat.tan().asinh() / TAU]
}
pub fn round(p: Flat) -> Spot {
    Spot { lat: (PI * (1.0 - 2.0 * p[1])).sinh().atan().to_degrees(), lon: (p[0].rem_euclid(1.0) - 0.5) * 360.0 }
}

/// The shortest way from one x to another. East and west of the date line are neighbours.
fn across(from: f64, to: f64) -> f64 { let d = (to - from).rem_euclid(1.0); if d > 0.5 { d - 1.0 } else { d } }

/// Which part of the map is on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight { pub center: Flat, pub zoom: f64, pub size: [f64; 2] }

impl Sight {
    /// The world, covering all of the screen.
    pub fn new(size: [f64; 2]) -> Sight { Sight { center: [0.5, 0.42], zoom: (size[0].max(size[1]) / WORLD).max(1.0).log2(), size }.kept() }
    /// How many points wide the world is.
    pub fn scale(&self) -> f64 { WORLD * self.zoom.exp2() }
    /// Far enough out for the whole world, with room for a hotspot at a pole.
    /// In a wide window the world then goes on at the sides.
    pub fn least_zoom(&self) -> f64 { ((self.size[0].min(self.size[1]) - APART) / WORLD).max(1.0).log2() }

    /// The same, moved so that no more shows beyond the poles than must.
    fn kept(mut self) -> Sight {
        self.zoom = self.zoom.max(self.least_zoom()).min(MOST_ZOOM);
        // Room for a hotspot that stands at the very top.
        let half = ((self.size[1] - APART) / 2.0 / self.scale()).clamp(0.0, 0.5);
        self.center = [self.center[0].rem_euclid(1.0), self.center[1].clamp(half, 1.0 - half)];
        self
    }
    pub fn resized(self, size: [f64; 2]) -> Sight { Sight { size, ..self }.kept() }

    /// Where a place is on screen, from the top left. Of its many copies side by
    /// side, the one nearest the middle.
    pub fn on_screen(&self, p: Flat) -> [f64; 2] {
        [self.size[0] / 2.0 + across(self.center[0], p[0]) * self.scale(), self.size[1] / 2.0 + (p[1] - self.center[1]) * self.scale()]
    }
    pub fn under(&self, at: [f64; 2]) -> Flat {
        [(self.center[0] + (at[0] - self.size[0] / 2.0) / self.scale()).rem_euclid(1.0), self.center[1] + (at[1] - self.size[1] / 2.0) / self.scale()]
    }
    pub fn dragged(self, by: [f64; 2]) -> Sight {
        let s = self.scale();
        Sight { center: [self.center[0] - by[0] / s, self.center[1] - by[1] / s], ..self }.kept()
    }
    /// Zooms while the place at this point of the screen stays put.
    pub fn zoomed(self, by: f64, at: [f64; 2]) -> Sight {
        let place = self.under(at);
        let new = Sight { zoom: self.zoom + by, ..self }.kept();
        let now = new.on_screen(place);
        new.dragged([at[0] - now[0], at[1] - now[1]])
    }

    /// Shows all these places as large as they fit, the short way around the Earth.
    pub fn fitted(self, places: &[Flat], edge: f64, most_zoom: f64) -> Sight {
        if places.is_empty() { return Sight::new(self.size) }
        let mut xs: Vec<f64> = places.iter().map(|p| p[0]).collect();
        xs.sort_by(f64::total_cmp);
        // The widest stretch with nothing in it is what to leave out.
        let gap = |i: usize| if i == 0 { xs[0] + 1.0 - xs[xs.len() - 1] } else { xs[i] - xs[i - 1] };
        let first = (0..xs.len()).max_by(|a, b| gap(*a).total_cmp(&gap(*b)).then(b.cmp(a))).unwrap_or(0);
        let wide = 1.0 - gap(first);
        let (top, bottom) = places.iter().fold((1.0f64, 0.0f64), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        let zoom = |span: f64, room: f64| if span <= 0.0 { MOST_ZOOM } else { ((room - 2.0 * edge).max(1.0) / span / WORLD).log2() };
        let zoom = zoom(wide, self.size[0]).min(zoom(bottom - top, self.size[1])).min(most_zoom);
        Sight { center: [xs[first] + wide / 2.0, (top + bottom) / 2.0], zoom, ..self }.kept()
    }

    /// The square tiles in view at a level: which one, and where its corner is on screen.
    /// `n` levels of zoom halve the world `n` times into tiles.
    pub fn tiles(&self, level: u8) -> Vec<(Tile, [f64; 2], f64)> {
        let count = (level as f64).exp2();
        let side = self.scale() / count;
        let left = (self.center[0] - self.size[0] / 2.0 / self.scale()) * count;
        let top = (self.center[1] - self.size[1] / 2.0 / self.scale()) * count;
        let columns = left.floor() as i64..=(left + self.size[0] / side).floor() as i64;
        let rows = (top.floor() as i64).max(0)..=((top + self.size[1] / side).floor() as i64).min(count as i64 - 1);
        columns.flat_map(|x| rows.clone().map(move |y| (x, y)))
            .map(|(x, y)| (Tile { level, x: x.rem_euclid(count as i64) as u32, y: y as u32 }, [(x as f64 - left) * side, (y as f64 - top) * side], side)).collect()
    }
}

/// One square of the map, numbered as web maps do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tile { pub level: u8, pub x: u32, pub y: u32 }

impl Tile {
    pub fn parent(self) -> Option<Tile> { (self.level > 0).then(|| Tile { level: self.level - 1, x: self.x / 2, y: self.y / 2 }) }
}

/// Hotspots are at least this far apart on screen, so they never cover each other.
pub const APART: f64 = 72.0;
const LEVELS: usize = MOST_ZOOM as usize + 1;

/// Some photos close together. It stands where the first of them does, never in between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hotspot {
    pub at: Flat,
    /// The photo to show for all of them.
    pub cover: u32,
    start: u32,
    end: u32,
}
impl Hotspot { pub fn count(&self) -> usize { (self.end - self.start) as usize } }

/// The hotspots for every zoom. They depend on the photos alone and not on what
/// is in view, so moving the map never changes them. Those of one level only ever
/// split into those of the next.
#[derive(Default)]
pub struct Hotspots {
    levels: Vec<Vec<Hotspot>>,
    /// Photos, in an order that keeps those of every hotspot together.
    order: Vec<u32>,
}

struct Group { at: Flat, count: u32, parts: Parts }
/// The level below: which of its groups went into this one.
enum Parts { Photo(u32), Groups(Vec<u32>) }

impl Hotspots {
    /// For photos by number, and where each is.
    pub fn new(photos: &[(u32, Flat)]) -> Hotspots {
        let mut finest: Vec<Group> = photos.iter().map(|&(n, at)| Group { at, count: 1, parts: Parts::Photo(n) }).collect();
        // By place, not in the order given, so that sorting the files another way moves nothing.
        finest.sort_by(|a, b| a.at[0].total_cmp(&b.at[0]).then(a.at[1].total_cmp(&b.at[1])));
        let mut all = vec![finest];
        for level in (0..LEVELS).rev() {
            let next = joined(&all[all.len() - 1], APART / (WORLD * (level as f64).exp2()));
            all.push(next);
        }
        // From the coarsest down, give each group its stretch of the order.
        let mut order = vec![0; photos.len()];
        let mut starts: Vec<u32> = all[LEVELS].iter().scan(0, |at, g| { let s = *at; *at += g.count; Some(s) }).collect();
        let mut stretches = vec![];
        for depth in (0..=LEVELS).rev() {
            let mut below = vec![0; if depth > 0 { all[depth - 1].len() } else { 0 }];
            for (g, start) in all[depth].iter().zip(&starts) {
                match &g.parts {
                    Parts::Photo(n) => order[*start as usize] = *n,
                    Parts::Groups(parts) => { let mut at = *start; for p in parts { below[*p as usize] = at; at += all[depth - 1][*p as usize].count } }
                }
            }
            if depth > 0 { stretches.push(std::mem::replace(&mut starts, below)) }
        }
        let levels = stretches.into_iter().zip(all.iter().rev()).map(|(starts, groups)| groups.iter().zip(starts).map(|(g, start)| {
            let end = start + g.count;
            Hotspot { at: g.at, cover: order[start as usize..end as usize].iter().copied().min().unwrap_or(0), start, end }
        }).collect()).collect();
        Hotspots { levels, order }
    }

    pub fn at_zoom(&self, zoom: f64) -> &[Hotspot] { self.levels.get(zoom.clamp(0.0, MOST_ZOOM) as usize).map_or(&[], Vec::as_slice) }
    pub fn photos(&self, h: &Hotspot) -> &[u32] { &self.order[h.start as usize..h.end as usize] }
}

/// Joins groups closer than `reach`. The largest go first and take in all around
/// them that are still free, so no two results are closer than that.
fn joined(from: &[Group], reach: f64) -> Vec<Group> {
    // Squares no smaller than the reach: whatever is close is in the same or the next one.
    let columns = (1.0 / reach).floor().max(1.0) as u32;
    let square = |at: Flat| [((at[0] * columns as f64) as u32).min(columns - 1), ((at[1] * columns as f64) as u32).min(columns - 1)];
    let mut by_square: Vec<([u32; 2], u32)> = from.iter().enumerate().map(|(i, g)| (square(g.at), i as u32)).collect();
    by_square.sort_unstable();
    let mut largest: Vec<u32> = (0..from.len() as u32).collect();
    largest.sort_by_key(|i| std::cmp::Reverse(from[*i as usize].count));
    let mut free = vec![true; from.len()];
    let mut out = vec![];
    for i in largest {
        if !free[i as usize] { continue }
        let (at, [column, row]) = (from[i as usize].at, square(from[i as usize].at));
        let mut group = Group { at, count: 0, parts: Parts::Groups(vec![]) };
        let Parts::Groups(parts) = &mut group.parts else { unreachable!() };
        let mut sides = [(column + columns - 1) % columns, column, (column + 1) % columns];
        sides.sort_unstable();
        for (n, side) in sides.iter().enumerate() {
            if n > 0 && sides[n - 1] == *side { continue }
            for near in row.saturating_sub(1)..=(row + 1).min(columns - 1) {
                let first = by_square.partition_point(|s| s.0 < [*side, near]);
                for (_, j) in by_square[first..].iter().take_while(|s| s.0 == [*side, near]) {
                    let other = &from[*j as usize];
                    if free[*j as usize] && across(at[0], other.at[0]).hypot(at[1] - other.at[1]) < reach {
                        free[*j as usize] = false;
                        group.count += other.count;
                        parts.push(*j);
                    }
                }
            }
        }
        out.push(group);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(lat: f64, lon: f64) -> Flat { flat(Spot { lat, lon }) }
    fn numbers(h: &Hotspots, zoom: f64) -> Vec<Vec<u32>> {
        let mut all: Vec<Vec<u32>> = h.at_zoom(zoom).iter().map(|s| { let mut v = h.photos(s).to_vec(); v.sort_unstable(); v }).collect();
        all.sort();
        all
    }

    #[test]
    fn neighbours_across_the_date_line_join() {
        let h = Hotspots::new(&[(0, at(10.0, 179.9)), (1, at(10.0, -179.9)), (2, at(10.0, 0.0))]);
        assert_eq!(numbers(&h, 3.0), [vec![0, 1], vec![2]]);
        assert_eq!(numbers(&h, 12.0).len(), 3);
        let s = Sight::new([900.0, 600.0]).fitted(&[at(10.0, 179.0), at(12.0, -179.0)], 60.0, 10.0);
        assert!(s.zoom > 7.0 && round(s.center).lon.abs() > 179.9, "{s:?}");
        let [a, b] = [at(10.0, 179.0), at(12.0, -179.0)].map(|p| s.on_screen(p));
        assert!(a[0] < b[0] && a[0] > 59.0 && b[0] < 841.0, "side by side, not a world apart: {a:?} {b:?}");
    }
    #[test]
    fn one_place_stays_one_hotspot_with_all_its_photos() {
        let h = Hotspots::new(&(0..500).map(|n| (n, at(1.0, 2.0))).collect::<Vec<_>>());
        for z in 0..=18 { assert_eq!((h.at_zoom(z as f64).len(), h.photos(&h.at_zoom(z as f64)[0]).len()), (1, 500)) }
        assert!(Hotspots::new(&[]).at_zoom(3.0).is_empty() && Hotspots::default().at_zoom(3.0).is_empty());
    }
    #[test]
    fn the_world_covers_the_screen_and_has_ends() {
        let s = Sight::new([1200.0, 500.0]);
        assert_eq!(s.scale(), 1200.0);
        let up = s.dragged([0.0, 1e9]);
        assert!((up.on_screen([0.5, 0.0])[1] - APART / 2.0).abs() < 1e-9);
        assert_eq!(s.zoomed(99.0, [0.0, 0.0]).zoom, MOST_ZOOM);
        assert!((s.dragged([1200.0, 0.0]).center[0] - 0.5).abs() < 1e-9, "once around the Earth");
    }
    #[test]
    fn tiles_cover_the_view_once() {
        let s = Sight { center: at(20.0, 179.0), zoom: 5.3, size: [900.0, 600.0] }.kept();
        let tiles = s.tiles(5);
        let area: f64 = tiles.iter().map(|(_, [x, y], side)| ((x + side).min(900.0) - x.max(0.0)).max(0.0) * ((y + side).min(600.0) - y.max(0.0)).max(0.0)).sum();
        assert!((area - 900.0 * 600.0).abs() < 1.0, "{area}");
        assert!(tiles.iter().any(|t| t.0.x == 0) && tiles.iter().any(|t| t.0.x == 31), "both sides of the date line");
        assert_eq!(Tile { level: 5, x: 31, y: 3 }.parent(), Some(Tile { level: 4, x: 15, y: 1 }));
    }

    use proptest::prelude::*;
    fn spots() -> impl Strategy<Value = Vec<(u32, Flat)>> {
        // Some anywhere, some in crowds, and some around the date line.
        let one = prop_oneof![(-90.0..90.0, -180.0..180.0), (40.0..40.01, 9.99..10.01), (-0.5..0.5, 179.5..180.0), (-0.5..0.5, -180.0..-179.5), Just((40.0, 10.0)), Just((90.0, 180.0))];
        prop::collection::vec(one, 0..120).prop_map(|v| v.into_iter().enumerate().map(|(i, (lat, lon))| (i as u32, at(lat, lon))).collect())
    }
    proptest! {
        #![proptest_config(ProptestConfig { cases: 80, rng_seed: proptest::test_runner::RngSeed::Fixed(20261224), failure_persistence: None, ..Default::default() })]
        #[test]
        fn there_and_back_again(lat in -85.0..85.0, lon in -179.99..179.99, zoom in 0.0..18.0, x in 0.0..900.0, y in 0.0..600.0) {
            let back = round(at(lat, lon));
            prop_assert!((back.lat - lat).abs() < 1e-9 && (back.lon - lon).abs() < 1e-9, "{:?}", back);
            let s = Sight { center: at(lat, lon), zoom, size: [900.0, 600.0] }.kept();
            let there = s.on_screen(s.under([x, y]));
            // Zoomed far out, the same place can be on screen more than once.
            let worlds = (there[0] - x) / s.scale();
            prop_assert!((worlds - worlds.round()).abs() * s.scale() < 1e-3 && (there[1] - y).abs() < 1e-3, "{:?}", there);
        }
        #[test]
        fn zooming_keeps_the_place_under_the_pointer(lat in -60.0..60.0, lon in -180.0..180.0, zoom in 4.0..14.0, by in -1.0..3.0, x in 0.0..900.0, y in 0.0..600.0) {
            let s = Sight { center: at(lat, lon), zoom, size: [900.0, 600.0] };
            let p = s.under([x, y]);
            let now = s.zoomed(by, [x, y]).on_screen(p);
            prop_assert!((now[0] - x).abs() < 1e-3 && (now[1] - y).abs() < 1e-3, "{:?}", now);
        }
        #[test]
        fn every_photo_is_in_one_hotspot_and_none_overlap(photos in spots()) {
            let h = Hotspots::new(&photos);
            let mut coarser: Option<Vec<Vec<u32>>> = None;
            for z in 0..=18 {
                let now = numbers(&h, z as f64);
                let mut all = now.concat();
                all.sort_unstable();
                prop_assert_eq!(all, (0..photos.len() as u32).collect::<Vec<_>>());
                if let Some(c) = coarser { for part in &now { prop_assert!(c.iter().any(|c| part.iter().all(|p| c.contains(p))), "zooming in only splits") } }
                let spots = h.at_zoom(z as f64);
                for (i, a) in spots.iter().enumerate() {
                    prop_assert!(photos.iter().any(|p| p.1 == a.at) && h.photos(a).contains(&a.cover));
                    for b in &spots[i + 1..] { prop_assert!(across(a.at[0], b.at[0]).hypot(a.at[1] - b.at[1]) * WORLD * (z as f64).exp2() >= APART - 1e-6) }
                }
                coarser = Some(now);
            }
            // The same photos in another order make the same hotspots.
            let turned: Vec<_> = photos.iter().rev().copied().collect();
            for z in [0.0, 5.0, 18.0] { prop_assert_eq!(numbers(&Hotspots::new(&turned), z).len(), numbers(&h, z).len()) }
        }
        #[test]
        fn everything_fits_in_view(photos in spots()) {
            let places: Vec<Flat> = photos.iter().map(|p| p.1).collect();
            let s = Sight::new([900.0, 600.0]).fitted(&places, 60.0, 10.0);
            for p in &places { let [x, y] = s.on_screen(*p); prop_assert!((30.0..=870.0).contains(&x) && (30.0..=570.0).contains(&y), "{} {} in {:?}", x, y, s) }
        }
    }
}
