//! What a font looks like: its own letters, drawn large, without installing it.
//! A font can come from anywhere, so nothing in it is run, and how much it may ask for has a limit.
use crate::{entry::ext_of, files};
use image::{Rgba, RgbaImage};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};
use std::path::Path;

/// Room for the largest that systems come with, apart from color emoji.
const LARGEST: u64 = 100 * 1024 * 1024;
/// More than this has nothing to add.
const LARGEST_SIDE: u32 = 2048;
/// Smaller than this, a whole alphabet can't be read.
const ROOM_FOR_ALL: u32 = 512;

/// Web fonts (.woff) are packed in a way that we don't open.
pub fn can_draw(path: &Path) -> bool { matches!(ext_of(path).as_str(), "ttf" | "otf" | "ttc" | "otc") }

/// Black letters on white, no wider than `side`. `None` if the font has nothing to draw.
pub fn picture(path: &Path, side: u32) -> Option<RgbaImage> {
    draw(&files::read(path, LARGEST).ok()?, side.min(LARGEST_SIDE))
}

fn draw(font: &[u8], side: u32) -> Option<RgbaImage> {
    // A collection starts with its regular one.
    let font = FontRef::from_index(font, 0).ok()?;
    let (w, h) = (side.max(16), side.max(16) * 3 / 4);
    let mut ink = Ink::new(w as usize, h as usize);
    let edge = w as f32 / 16.0;
    let (wide, high) = (w as f32 - 2.0 * edge, h as f32 - 2.0 * edge);
    let large = sample(&font);
    if side <= ROOM_FOR_ALL {
        line(&font, &mut ink, &large, [edge, edge, wide, high]);
    } else {
        line(&font, &mut ink, &large, [edge, edge, wide, high * 0.45]);
        let rows: Vec<Vec<char>> = ROWS.iter().map(|r| known(&font, r)).filter(|r| !r.is_empty()).collect();
        let each = high * 0.5 / rows.len().max(1) as f32;
        for (i, row) in rows.iter().enumerate() { line(&font, &mut ink, row, [edge, edge + high * 0.5 + each * i as f32, wide, each]); }
    }
    ink.finish()
}

const ROWS: [&str; 5] = ["ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz", "0123456789 &?!@%", "ΑΒΓαβγ АБВабв אבג عمن", "あア永 们国 한글 กขค ກຂຄ"];

fn known(font: &FontRef, text: &str) -> Vec<char> {
    let map = font.charmap();
    text.chars().filter(|&c| c != ' ' && map.map(c).is_some_and(|g| g.to_u32() != 0)).collect()
}

/// The letters that show it best. Fonts of symbols have none of these, so theirs are the first there are.
fn sample(font: &FontRef) -> Vec<char> {
    const USUAL: [&str; 9] = ["Aa", "Αα", "Аа", "あア", "们国", "한글", "กข", "ກຂ", "אב"];
    const FEW: usize = 4;
    const LOOK_AT: usize = 200;
    let usual = USUAL.iter().map(|s| (s, known(font, s))).find(|(s, k)| k.len() == s.chars().count());
    if let Some((_, letters)) = usual { return letters }
    let outlines = font.outline_glyphs();
    font.charmap().mappings().take(LOOK_AT)
        .filter(|(_, g)| { let mut p = Pen::new(1.0, [0.0; 2]); outlines.get(*g).is_some_and(|o| o.draw(plain(), &mut p).is_ok()) && !p.lines.is_empty() })
        .filter_map(|(c, _)| char::from_u32(c)).take(FEW).collect()
}

/// In the font's own units, so one drawing fits any size.
fn plain() -> DrawSettings<'static> { DrawSettings::unhinted(Size::unscaled(), LocationRef::default()) }

/// Draws letters side by side, as large as fits in `[x, y, width, height]`.
fn line(font: &FontRef, ink: &mut Ink, letters: &[char], [x, y, wide, high]: [f32; 4]) {
    let m = font.metrics(Size::unscaled(), LocationRef::default());
    let (up, down) = (m.ascent.max(1.0), (-m.descent).max(0.0));
    let widths = font.glyph_metrics(Size::unscaled(), LocationRef::default());
    let glyphs: Vec<_> = letters.iter().filter_map(|&c| font.charmap().map(c)).map(|g| (g, widths.advance_width(g).unwrap_or(0.0).max(0.0))).collect();
    let total: f32 = glyphs.iter().map(|g| g.1).sum();
    let scale = (wide / total.max(1.0)).min(high / (up + down));
    if !scale.is_finite() { return }
    let (mut at, base) = (x + (wide - total * scale) / 2.0, y + (high + (up - down) * scale) / 2.0);
    let outlines = font.outline_glyphs();
    for (g, advance) in glyphs {
        let mut pen = Pen::new(scale, [at, base]);
        // A damaged letter leaves a gap, and the others are still worth seeing.
        if outlines.get(g).is_some_and(|o| o.draw(plain(), &mut pen).is_ok()) { ink.letter(&pen.lines); }
        at += advance * scale;
    }
}

type Point = [f32; 2];

/// Takes the outline of a letter down as straight lines.
struct Pen { scale: f32, at: Point, start: Point, now: Point, lines: Vec<[Point; 2]> }

impl Pen {
    /// No real letter has this many.
    const MOST: usize = 50_000;
    /// Pieces of a curve. More can't be seen at our sizes.
    const PIECES: usize = 12;

    fn new(scale: f32, at: Point) -> Pen { Pen { scale, at, start: at, now: at, lines: vec![] } }
    /// Fonts count upwards, pictures downwards.
    fn place(&self, x: f32, y: f32) -> Point { [self.at[0] + x * self.scale, self.at[1] - y * self.scale] }
    fn to(&mut self, p: Point) {
        if self.lines.len() < Pen::MOST && p.iter().all(|v| v.is_finite()) { self.lines.push([self.now, p]); self.now = p; }
    }
    fn curve(&mut self, at: impl Fn(f32) -> Point) { for i in 1..=Pen::PIECES { self.to(at(i as f32 / Pen::PIECES as f32)); } }
}

fn between(a: Point, b: Point, t: f32) -> Point { [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t] }

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        let p = self.place(x, y);
        if p.iter().all(|v| v.is_finite()) { (self.start, self.now) = (p, p); }
    }
    fn line_to(&mut self, x: f32, y: f32) { self.to(self.place(x, y)); }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (a, b, c) = (self.now, self.place(cx, cy), self.place(x, y));
        self.curve(|t| between(between(a, b, t), between(b, c, t), t));
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b, c, d) = (self.now, self.place(ax, ay), self.place(bx, by), self.place(x, y));
        self.curve(|t| {
            let (ab, bc, cd) = (between(a, b, t), between(b, c, t), between(c, d, t));
            between(between(ab, bc, t), between(bc, cd, t), t)
        });
    }
    fn close(&mut self) { if self.now != self.start { self.to(self.start); } }
}

/// How much of each pixel is inside the letters. Each edge says what changes from its pixel on,
/// and adding that up along a row gives the ink.
struct Ink { wide: usize, high: usize, change: Vec<f32>, /** How many more pixels the edges may touch. */ left: f64 }

impl Ink {
    /// The letters of real fonts touch less than a tenth of this. One made to be slow could take minutes.
    const MOST: f64 = 20_000_000.0;

    /// Two more in a row, for what is right of the picture.
    fn new(wide: usize, high: usize) -> Ink { Ink { wide, high, change: vec![0.0; (wide + 2) * high], left: Ink::MOST } }

    /// All of a letter, or none of it if that is too much work: half an outline would leave streaks.
    fn letter(&mut self, lines: &[[Point; 2]]) {
        let within = |a: f32, b: f32, most: usize| (a.clamp(0.0, most as f32) - b.clamp(0.0, most as f32)).abs() + 1.0;
        let work: f64 = lines.iter().map(|[a, b]| f64::from(within(a[0], b[0], self.wide) + within(a[1], b[1], self.high))).sum();
        if work > self.left { return }
        self.left -= work;
        for [a, b] in lines { self.edge(*a, *b) }
    }

    fn edge(&mut self, a: Point, b: Point) {
        if a[1] == b[1] { return }
        let (way, top, end) = if a[1] < b[1] { (1.0, a, b) } else { (-1.0, b, a) };
        let slope = (end[0] - top[0]) / (end[1] - top[1]);
        let (first, last) = (top[1].max(0.0), end[1].min(self.high as f32));
        if first >= last { return }
        for row in first as usize..(last.ceil() as usize).min(self.high) {
            let (from, to) = (first.max(row as f32), last.min(row as f32 + 1.0));
            if to <= from { continue }
            let x_at = |y: f32| (top[0] + (y - top[1]) * slope).clamp(0.0, self.wide as f32);
            let (p, q) = (x_at(from), x_at(to));
            self.across(row, p.min(q), p.max(q), way * (to - from));
        }
    }

    /// One edge within one row, from `left` to `right`, that covers `part` of its height.
    fn across(&mut self, row: usize, left: f32, right: f32, part: f32) {
        let start = row * (self.wide + 2);
        let mut before = 0.0;
        for x in left as usize..=(right as usize).min(self.wide) {
            // How much of this pixel is right of the edge, on average over its height.
            let covered = right_of(left, right, x as f32);
            self.change[start + x] += part * (covered - before);
            before = covered;
        }
        let next = (right as usize).min(self.wide) + 1;
        self.change[start + next] += part * (1.0 - before);
    }

    /// `None` if nothing was drawn.
    fn finish(self) -> Option<RgbaImage> {
        let mut img = RgbaImage::from_pixel(self.wide as u32, self.high as u32, Rgba([255; 4]));
        let mut any = false;
        for (y, row) in self.change.chunks_exact(self.wide + 2).enumerate() {
            let mut sum = 0.0;
            for (x, change) in row[..self.wide].iter().enumerate() {
                sum += change;
                // Where parts of a letter overlap there is more than one, which is still only black.
                let ink = (sum.abs().min(1.0) * 255.0).round() as u8;
                if ink == 0 { continue }
                any = true;
                let v = 255 - ink;
                img.put_pixel(x as u32, y as u32, Rgba([v, v, v, 255]));
            }
        }
        any.then_some(img)
    }
}

/// The share of the pixel at `x` that lies right of an edge running evenly from `left` to `right`.
fn right_of(left: f32, right: f32, x: f32) -> f32 {
    // The sum of max(0, x + 1 - e) - max(0, x - e) for all places e of the edge.
    if right - left < 1e-4 { return (x + 1.0 - left).clamp(0.0, 1.0) }
    let up_to = |v: f32| { let d = (v - left).clamp(0.0, right - left); d * d / 2.0 + (v - right).max(0.0) * (right - left) };
    ((up_to(x + 1.0) - up_to(x)) / (right - left)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    const OURS: &[u8] = include_bytes!("../../app/assets/FamiljenGrotesk.ttf");

    fn dark(img: &RgbaImage) -> f64 { img.pixels().map(|p| 1.0 - p[0] as f64 / 255.0).sum() }

    #[test]
    fn shapes_have_the_right_amount_of_ink() {
        // A square, a triangle, one partly outside, and two on top of each other.
        let ink = |shapes: &[&[Point]]| {
            let mut i = Ink::new(20, 20);
            for s in shapes { for (n, &p) in s.iter().enumerate() { i.edge(p, s[(n + 1) % s.len()]); } }
            i.finish().map_or(0.0, |img| dark(&img))
        };
        let square: &[Point] = &[[2.5, 3.25], [12.5, 3.25], [12.5, 13.25], [2.5, 13.25]];
        let near = |a: f64, b: f64| assert!((a - b).abs() < 0.6, "{a} {b}");
        near(ink(&[square]), 100.0);
        // Overlapping parts are no darker than black.
        let whole: &[Point] = &[[2.0, 3.0], [12.0, 3.0], [12.0, 13.0], [2.0, 13.0]];
        near(ink(&[whole, whole]), 100.0);
        near(ink(&[&[[1.0, 1.0], [17.0, 5.0], [3.0, 18.0]]]), 132.0);
        near(ink(&[&[[-10.0, 5.0], [5.0, 5.0], [5.0, 15.0], [-10.0, 15.0]]]), 50.0);
        near(ink(&[&[[15.0, 5.0], [900.0, 5.0], [900.0, 15.0], [15.0, 15.0]]]), 50.0);
        // A hole goes the other way round.
        let hole: &[Point] = &[[5.0, 5.0], [5.0, 10.0], [10.0, 10.0], [10.0, 5.0]];
        near(ink(&[square, hole]), 75.0);
        assert_eq!(ink(&[]), 0.0);
    }

    #[test]
    fn a_letter_that_is_too_much_work_is_left_out() {
        let square: [[Point; 2]; 4] = [[[2.0, 2.0], [900.0, 2.0]], [[900.0, 2.0], [900.0, 900.0]], [[900.0, 900.0], [2.0, 900.0]], [[2.0, 900.0], [2.0, 2.0]]];
        let slow: Vec<_> = square.iter().cycle().take(Pen::MOST).copied().collect();
        let mut i = Ink::new(1000, 1000);
        i.letter(&slow);
        assert!(i.change.iter().all(|c| *c == 0.0));
        i.letter(&square);
        assert!((dark(&i.finish().unwrap()) - 898.0 * 898.0).abs() < 10.0, "the others are still drawn");
    }

    #[test]
    fn a_font_shows_its_letters() {
        let (small, large) = (draw(OURS, 256).unwrap(), draw(OURS, 1024).unwrap());
        assert_eq!((small.dimensions(), large.dimensions()), ((256, 192), (1024, 768)));
        for img in [&small, &large] {
            let share = dark(img) / (img.width() * img.height()) as f64;
            assert!((0.03..0.5).contains(&share), "{share}");
            // Nothing is cut off at the sides.
            assert!((0..img.height()).all(|y| img.get_pixel(0, y)[0] == 255 && img.get_pixel(img.width() - 1, y)[0] == 255));
        }
        assert!(draw(OURS, LARGEST_SIDE).is_some());
        // A real font is far from the limit.
        let font = FontRef::new(OURS).unwrap();
        let mut ink = Ink::new(2048, 1536);
        for (i, r) in ROWS.iter().enumerate() { line(&font, &mut ink, &known(&font, r), [0.0, 300.0 * i as f32, 2048.0, 300.0]) }
        assert!(Ink::MOST - ink.left < Ink::MOST / 10.0, "{}", ink.left);
    }

    /// To look at by hand: `LOOK=/a/folder cargo test -p bridgecraft-core look_at -- --ignored`
    #[test]
    #[ignore]
    fn look_at_the_fonts_of_this_computer() {
        let out = std::path::PathBuf::from(std::env::var_os("LOOK").unwrap());
        for (i, p) in std::env::var("FONTS").unwrap().split(':').enumerate() {
            let start = std::time::Instant::now();
            for side in [256, 1024] { if let Some(img) = picture(Path::new(p), side) { img.save(out.join(format!("{i}-{side}.png"))).unwrap(); } else { println!("nothing {side}: {p}") } }
            println!("{i} {:?} {p}", start.elapsed());
        }
    }

    #[test]
    fn damaged_fonts_are_no_trouble() {
        assert!(draw(b"", 256).is_none() && draw(b"not a font", 256).is_none());
        for n in (0..OURS.len()).step_by(997) { let _ = draw(&OURS[..n], 64); }
        // Bytes changed all over, the same way each time.
        let mut seed = 7u32;
        for _ in 0..150 {
            let mut b = OURS.to_vec();
            for _ in 0..40 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = (seed >> 4) as usize % b.len();
                b[at] = seed as u8;
            }
            let _ = draw(&b, 64);
        }
    }

    #[test]
    fn only_fonts_we_can_open() {
        for (name, yes) in [("a.ttf", true), ("A.OTF", true), ("a.ttc", true), ("a.woff2", false), ("a.txt", false)] { assert_eq!(can_draw(Path::new(name)), yes, "{name}"); }
    }
}
