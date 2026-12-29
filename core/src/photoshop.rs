//! The picture in a PSD or PSB file, from Adobe's published "Photoshop File Formats Specification".
//! Its layers aren't put together here: Photoshop saves the finished picture at the end of the file,
//! unless "Maximize compatibility" was off, and mostly a small JPEG near the start.
use crate::colours::{self, Space};
use crate::files;
use crate::pictures::Opened;
use image::{DynamicImage, ImageFormat, ImageReader, Limits, RgbImage};
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

const GRAY: u16 = 1;
const INDEXED: u16 = 2;
const RGB: u16 = 3;
const CMYK: u16 = 4;
/// Shown in gray, as the specification asks of those who don't know its inks.
const DUOTONE: u16 = 8;

/// A side of a PSB can be this long.
const LONGEST: u32 = 300_000;
/// Even at its own size, no more than this many pixels of it are read.
const MOST_READ: u64 = 100_000_000;
const MOST_RESOURCE: u32 = 16 << 20;

struct Head { large: bool, channels: usize, w: u32, h: u32, depth: u16, mode: u16, /** 256 reds, then greens, then blues. */ palette: Vec<u8> }
#[derive(Default)]
struct Resources { jpeg: Option<Vec<u8>>, profile: Option<Vec<u8>>, /** The picture at the end is only white. */ no_picture: bool }

fn bytes<const N: usize>(r: &mut impl Read) -> Option<[u8; N]> { let mut b = [0; N]; r.read_exact(&mut b).ok()?; Some(b) }
fn short(r: &mut impl Read) -> Option<u16> { bytes(r).map(u16::from_be_bytes) }
fn long(r: &mut impl Read) -> Option<u32> { bytes(r).map(u32::from_be_bytes) }
fn block(r: &mut impl Read, len: u32) -> Option<Vec<u8>> {
    let mut b = vec![];
    r.take(len.into()).read_to_end(&mut b).ok()?;
    (b.len() == len as usize).then_some(b)
}

fn head(r: &mut (impl Read + Seek)) -> Option<Head> {
    let b: [u8; 26] = bytes(r)?;
    let at = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
    let side = |i: usize| (at(i) as u32) << 16 | at(i + 2) as u32;
    if !b.starts_with(b"8BPS") || !matches!(at(4), 1 | 2) { return None }
    let (h, w) = (side(14), side(18));
    if !(1..=LONGEST).contains(&w) || !(1..=LONGEST).contains(&h) { return None }
    let table = long(r)?;
    let palette = if at(24) == INDEXED && table == 768 { block(r, table)? } else { r.seek_relative(table.into()).ok()?; vec![] };
    Some(Head { large: at(4) == 2, channels: at(12) as usize, w, h, depth: at(22), mode: at(24), palette })
}

/// A list of numbered blocks. Leaves off after all of them.
fn resources(r: &mut (impl Read + Seek)) -> Option<Resources> {
    const JPEG: u16 = 1036;
    const PROFILE: u16 = 1039;
    const VERSION: u16 = 1057;
    let end = long(r)? as u64 + r.stream_position().ok()?;
    let mut out = Resources::default();
    // Real files have fewer than a hundred.
    for _ in 0..1000 {
        if r.stream_position().ok()? + 12 > end { break }
        if bytes(r)? != *b"8BIM" { break }
        let id = short(r)?;
        // A name of an uneven length and the byte that says so, then what it holds. Both are even in the end.
        let [name] = bytes(r)?;
        r.seek_relative((name | 1).into()).ok()?;
        let len = long(r)?;
        let next = r.stream_position().ok()? + len as u64 + (len & 1) as u64;
        if next > end { break }
        if len <= MOST_RESOURCE {
            match id {
                // How it is packed and how large, in 28 bytes, and then the JPEG itself.
                JPEG => out.jpeg = block(r, len)?.get(28..).map(<[u8]>::to_vec),
                PROFILE => out.profile = block(r, len),
                VERSION => out.no_picture = block(r, len)?.get(4) == Some(&0),
                _ => {}
            }
        }
        r.seek(SeekFrom::Start(next)).ok()?;
    }
    r.seek(SeekFrom::Start(end)).ok()?;
    Some(out)
}

/// The finished picture, at least `side` large if it has that many pixels. Large ones aren't read
/// whole: only every so many rows and columns are needed.
pub fn picture(path: &Path, side: u32) -> Option<Opened> {
    let mut r = BufReader::new(files::open(path).ok()?);
    let head = head(&mut r)?;
    let res = resources(&mut r)?;
    if res.no_picture { return None }
    let layers = if head.large { u64::from_be_bytes(bytes(&mut r)?) } else { long(&mut r)?.into() };
    r.seek_relative(layers.try_into().ok()?).ok()?;
    finished(&mut r, &head, side, res.profile)
}

/// The small JPEG, for when there is nothing better.
pub fn small(path: &Path) -> Option<Opened> {
    let mut r = BufReader::new(files::open(path).ok()?);
    head(&mut r)?;
    let res = resources(&mut r)?;
    let mut d = ImageReader::with_format(Cursor::new(res.jpeg?), ImageFormat::Jpeg);
    const LARGEST: u32 = 1024;
    let mut most = Limits::default();
    (most.max_image_width, most.max_image_height) = (Some(LARGEST), Some(LARGEST));
    d.limits(most);
    // Photoshop has turned its colours into those of a screen already.
    Some(Opened { img: d.decode().ok()?, space: Space::Srgb })
}

fn finished(r: &mut (impl Read + Seek), h: &Head, side: u32, profile: Option<Vec<u8>>) -> Option<Opened> {
    let used = match h.mode { GRAY | DUOTONE | INDEXED => 1, RGB => 3, CMYK => 4, _ => return None };
    if h.channels < used || !matches!(h.depth, 8 | 16) { return None }
    let step = every(h.w, h.h, side);
    let (w, tall) = (h.w.div_ceil(step), h.h.div_ceil(step));
    let found = rows(r, h, used, step)?;
    let px = colours_of(r, found, [w, tall], used, step as usize * usize::from(h.depth / 8))?;
    let (px, space) = in_rgb(px, h, profile)?;
    Some(Opened { img: DynamicImage::from(RgbImage::from_raw(w, tall, px)?), space })
}

/// Only every so many rows and columns are read: this many.
fn every(w: u32, h: u32, side: u32) -> u32 {
    // Twice as many as are needed, so that shrinking them evens out what was left out.
    let mut step = (w.max(h) / side.saturating_mul(2).max(1)).max(1);
    while w as u64 * h as u64 / (step as u64 * step as u64) > MOST_READ { step += 1 }
    step
}

/// The rows of the picture at the end that are needed.
struct Rows {
    squeezed: bool,
    /// Where the numbers begin in the file.
    start: u64,
    /// How long a row is once it is unpacked.
    line: usize,
    /// Where each begins, counted from `start`, and how long it is there. The rows of one colour come after another's.
    places: Vec<(u64, u32)>,
}

/// Finds every `step`th row of the first `used` colours. Nothing if a row can't be what it says.
fn rows(r: &mut (impl Read + Seek), h: &Head, used: usize, step: u32) -> Option<Rows> {
    let line = h.w as usize * usize::from(h.depth / 8);
    let squeezed = match short(r)? { 0 => false, 1 => true, _ => return None };
    let start;
    // They aren't all of one length if they are squeezed.
    let mut places = vec![];
    if squeezed {
        let all = h.channels as u64 * h.h as u64;
        let mut at = 0u64;
        for n in 0..all {
            let len = if h.large { long(r)? } else { short(r)?.into() };
            let row = n % h.h as u64;
            if n < used as u64 * h.h as u64 && row.is_multiple_of(step.into()) { places.push((at, len)) }
            at += len as u64;
        }
        start = r.stream_position().ok()?;
    } else {
        start = r.stream_position().ok()?;
        for c in 0..used as u64 { for y in (0..h.h as u64).step_by(step as usize) { places.push(((c * h.h as u64 + y) * line as u64, line as u32)) } }
    }
    // Even the worst way to squeeze a row makes it only a little longer, and the best makes two bytes of
    // 128. A file that says otherwise is damaged, or small and out to take a lot of memory.
    if places.iter().any(|&(_, len)| len as usize > line * 2 + 64 || squeezed && (len as usize) < line.div_ceil(128) * 2) { return None }
    Some(Rows { squeezed, start, line, places })
}

/// Reads the rows, and of each every `skip`th byte.
fn colours_of(r: &mut (impl Read + Seek), found: Rows, [w, tall]: [u32; 2], used: usize, skip: usize) -> Option<Vec<u8>> {
    let Rows { squeezed, start, line, places } = found;
    // The colours of a pixel side by side, as they are needed next, so that there is only one copy.
    let mut px = vec![0u8; (w as usize * tall as usize).checked_mul(used)?];
    for (n, (at, len)) in places.into_iter().enumerate() {
        let (colour, row) = (n / tall as usize, n % tall as usize);
        let out = px[row * w as usize * used..][..w as usize * used].iter_mut().skip(colour).step_by(used);
        let now = r.stream_position().ok()?;
        r.seek_relative((start + at).checked_signed_diff(now)?).ok()?;
        let b = block(r, len)?;
        let b = if squeezed { unpacked(&b, line) } else { b };
        // Of two bytes the first says nearly all.
        for (o, v) in out.zip(b.iter().step_by(skip)) { *o = *v }
    }
    Some(px)
}

/// Turns the file's colours into red, green and blue, and says what space those are in.
fn in_rgb(mut px: Vec<u8>, h: &Head, profile: Option<Vec<u8>>) -> Option<(Vec<u8>, Space)> {
    let mut space = profile.clone().map_or(Space::Srgb, Space::Icc);
    let px: Vec<u8> = match h.mode {
        RGB => px,
        INDEXED => { let p = Some(&h.palette).filter(|p| p.len() == 768)?; px.iter().flat_map(|&v| [0, 256, 512].map(|c| p[c + v as usize])).collect() }
        CMYK => {
            space = Space::Srgb;
            // 0 is full ink in the file.
            for v in &mut px { *v = 255 - *v }
            profile.and_then(|p| colours::from_ink(&px, &p)).unwrap_or_else(|| px.as_chunks::<4>().0.iter().flat_map(|c| [0, 1, 2].map(|i| ((255 - c[i] as u16) * (255 - c[3] as u16) / 255) as u8)).collect())
        }
        _ => px.iter().flat_map(|&v| [v; 3]).collect(),
    };
    Some((px, space))
}

/// PackBits: a count, and then that many bytes or one that is repeated. Never more than `len`.
fn unpacked(b: &[u8], len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut rest = b;
    while let Some((&n, after)) = rest.split_first().filter(|_| out.len() < len) {
        rest = match n {
            0..=127 => { let (some, more) = after.split_at((n as usize + 1).min(after.len())); out.extend(some); more }
            128 => after,
            _ => { let Some((&v, more)) = after.split_first() else { break }; out.resize(out.len() + 257 - n as usize, v); more }
        };
    }
    out.resize(len, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use moxcms::ColorProfile;

    /// How a file is made: `at` gives the numbers of a pixel, as they are in the file.
    struct File { large: bool, mode: u16, depth: u16, squeeze: bool, size: [u32; 2], resources: Vec<(u16, Vec<u8>)>, table: Vec<u8> }
    fn file(mode: u16) -> File { File { large: false, mode, depth: 8, squeeze: true, size: [60, 40], resources: vec![], table: vec![] } }
    impl File {
        fn write(&self, channels: usize, at: impl Fn(u32, u32) -> Vec<u8>) -> Vec<u8> {
            let [w, h] = self.size;
            let mut b = [&b"8BPS"[..], &[0, if self.large { 2 } else { 1 }], &[0; 6], &(channels as u16).to_be_bytes(), &h.to_be_bytes(), &w.to_be_bytes(), &self.depth.to_be_bytes(), &self.mode.to_be_bytes()].concat();
            b.extend((self.table.len() as u32).to_be_bytes()); b.extend(&self.table);
            let res: Vec<u8> = self.resources.iter().flat_map(|(id, v)| [&b"8BIM"[..], &id.to_be_bytes(), b"\x03odd", &(v.len() as u32).to_be_bytes(), v, &vec![0; v.len() % 2]].concat()).collect();
            b.extend((res.len() as u32).to_be_bytes()); b.extend(res);
            // Some layers, which are skipped.
            if self.large { b.extend(10u64.to_be_bytes()) } else { b.extend(10u32.to_be_bytes()) }
            b.extend([9; 10]);
            b.extend([0, u8::from(self.squeeze)]);
            let (mut counts, mut data) = (vec![], vec![]);
            for c in 0..channels { for y in 0..h {
                let row: Vec<u8> = (0..w).flat_map(|x| { let v = at(x, y)[c]; vec![v; self.depth as usize / 8] }).collect();
                if !self.squeeze { data.extend(row); continue }
                // One run and the rest as it is.
                let same = row.iter().take(100).take_while(|v| **v == row[0]).count().max(2);
                let mut packed = vec![(257 - same) as u8, row[0]];
                if row[1] != row[0] { packed = vec![] }
                for part in row[if packed.is_empty() { 0 } else { same }..].chunks(128) { packed.push(part.len() as u8 - 1); packed.extend(part) }
                if self.large { counts.extend((packed.len() as u32).to_be_bytes()) } else { counts.extend((packed.len() as u16).to_be_bytes()) }
                data.extend(packed);
            } }
            b.extend(counts); b.extend(data);
            b
        }
    }
    fn shown(b: &[u8], side: u32) -> Option<Opened> {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.psd");
        std::fs::write(&p, b).unwrap();
        picture(&p, side)
    }
    fn at(o: &Opened, x: u32, y: u32) -> [u8; 3] { o.img.to_rgb8()[(x, y)].0 }
    /// Red on the left and green on the right.
    fn halves(x: u32, _: u32) -> Vec<u8> { if x < 30 { vec![200, 10, 20] } else { vec![15, 180, 30] } }

    #[test]
    fn every_way_to_save_it_shows_the_same() {
        for large in [false, true] { for depth in [8, 16] { for squeeze in [false, true] {
            let b = File { large, depth, squeeze, ..file(RGB) }.write(3, halves);
            let o = shown(&b, 1000).unwrap();
            assert_eq!((o.img.width(), o.img.height(), at(&o, 3, 5), at(&o, 59, 39)), (60, 40, [200, 10, 20], [15, 180, 30]), "{large} {depth} {squeeze}");
        } } }
    }

    #[test]
    fn a_line_can_be_a_single_pixel_wide() {
        for squeeze in [false, true] { for depth in [8, 16] { for size in [[1, 9], [2, 9], [3, 1]] {
            if squeeze && size[0] * depth as u32 == 8 { continue } // Our own way to write them needs two bytes.
            let o = shown(&File { size, depth, squeeze, ..file(GRAY) }.write(1, |_, y| vec![y as u8 + 1]), 1000).unwrap();
            assert_eq!((o.img.width(), at(&o, 0, size[1] - 1)), (size[0], [size[1] as u8; 3]));
        } } }
    }

    #[test]
    fn gray_ink_and_palettes() {
        let g = shown(&file(GRAY).write(2, |x, _| vec![x as u8 * 4, 0]), 1000).unwrap();
        assert_eq!((at(&g, 0, 0), at(&g, 50, 9)), ([0; 3], [200; 3]));
        // No ink is white, and full black is black.
        let c = shown(&file(CMYK).write(4, |x, _| if x < 30 { vec![255; 4] } else { vec![0, 255, 255, 255] }), 1000).unwrap();
        assert_eq!((at(&c, 0, 0), at(&c, 50, 9)), ([255; 3], [0, 255, 255]));
        let mut table = vec![0; 768];
        (table[7], table[256 + 7], table[512 + 7]) = (1, 2, 3);
        let i = shown(&File { table, ..file(INDEXED) }.write(1, |_, _| vec![7]), 1000).unwrap();
        assert_eq!(at(&i, 1, 1), [1, 2, 3]);
        assert!(shown(&file(9).write(3, halves), 1000).is_none(), "Lab is left to others");
    }

    #[test]
    fn its_profile_goes_along() {
        let icc = ColorProfile::new_adobe_rgb().encode().unwrap();
        let b = File { resources: vec![(1005, vec![0; 16]), (1039, icc.clone())], ..file(RGB) }.write(3, halves);
        assert_eq!(shown(&b, 1000).unwrap().space, Space::Icc(icc));
    }

    #[test]
    fn a_large_one_is_read_in_part() {
        let b = File { size: [3000, 2100], ..file(RGB) }.write(3, |x, y| vec![(x / 12) as u8, (y / 9) as u8, 0]);
        let o = shown(&b, 100).unwrap();
        assert_eq!((o.img.width(), o.img.height()), (200, 140));
        let (right, low) = (o.img.width() - 1, o.img.height() - 1);
        assert!(at(&o, 0, 0) == [0; 3] && at(&o, right, 0)[0] > 240 && at(&o, right, 0)[1] == 0 && at(&o, 0, low)[1] > 225);
    }

    #[test]
    fn without_the_finished_picture_there_is_the_small_one() {
        let mut made = Cursor::new(vec![]);
        RgbImage::from_pixel(160, 100, image::Rgb([20, 90, 200])).write_to(&mut made, ImageFormat::Jpeg).unwrap();
        let jpeg = [vec![0; 28], made.into_inner()].concat();
        let b = File { resources: vec![(1036, jpeg), (1057, vec![0, 0, 0, 1, 0, 9])], ..file(RGB) }.write(3, |_, _| vec![255; 3]);
        assert!(shown(&b, 1000).is_none());
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.psd");
        std::fs::write(&p, b).unwrap();
        let o = small(&p).unwrap();
        assert!(o.img.width() == 160 && at(&o, 9, 9)[2] > 180);
    }

    #[test]
    fn a_huge_one_is_never_read_whole() {
        assert_eq!((every(60, 40, 1000), every(3000, 2100, 100), every(3000, 2100, 0)), (1, 15, 3000));
        // Even at its own size.
        let step = every(LONGEST, LONGEST, u32::MAX);
        assert!((LONGEST as u64).pow(2) / (step as u64).pow(2) <= MOST_READ && step == 30, "{step}");
        // A palette that is not a whole one.
        let head = Head { large: false, channels: 1, w: 1, h: 1, depth: 8, mode: INDEXED, palette: vec![0; 30] };
        assert!(in_rgb(vec![0], &head, None).is_none());
    }

    /// A few bytes for a row of thousands would be a small file that takes a lot of memory.
    #[test]
    fn rows_that_hold_too_little_are_refused() {
        let f = File { size: [2000, 20], ..file(GRAY) };
        let good = f.write(1, |_, _| vec![7]);
        assert!(shown(&good, u32::MAX).is_some());
        let head = good.len() - (0..20).map(|y| { let at = 26 + 4 + 4 + 4 + 10 + 2 + y * 2; u16::from_be_bytes([good[at], good[at + 1]]) as usize }).sum::<usize>() - 40;
        let least = 2000usize.div_ceil(128) * 2;
        let with = |len: usize| [&good[..head], &(len as u16).to_be_bytes().repeat(20), &[129u8, 7].repeat(len * 10)].concat();
        assert!(shown(&with(least), u32::MAX).is_some_and(|o| at(&o, 1999, 19) == [7; 3]) && shown(&with(least - 2), u32::MAX).is_none());
    }

    #[test]
    fn a_damaged_one_shows_nothing_and_takes_no_time() {
        let icc = ColorProfile::new_adobe_rgb().encode().unwrap();
        let good = File { size: [20, 9], resources: vec![(1039, icc), (1036, vec![1; 60])], ..file(RGB) }.write(3, |x, _| vec![x as u8, 9, 9]);
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.psd");
        let start = std::time::Instant::now();
        for n in 0..good.len() {
            let mut b = good.clone();
            b[n] ^= 0xFF;
            for b in [&b[..], &good[..n]] { std::fs::write(&p, b).unwrap(); let _ = (picture(&p, 50), small(&p)); }
        }
        // It says that it is as large as they get.
        let mut b = good.clone();
        for at in [14, 18] { b[at..at + 4].copy_from_slice(&LONGEST.to_be_bytes()) }
        std::fs::write(&p, &b).unwrap();
        assert!(picture(&p, 360).is_none() && picture(&p, u32::MAX).is_none());
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
