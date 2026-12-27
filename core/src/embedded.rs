//! The finished pictures that cameras put inside their RAW files, for the screen on the
//! back. Reading one takes a small part of the time that developing the photo does.
//!
//! Most RAW formats are TIFF files (specification 6.0, section 2; DNG 1.7 for the previews).
//! Where a picture is comes from the file, so nothing here is believed before it is checked.
use crate::files;
use crate::pictures::{jpeg_could_hold, space_of, Opened};
use image::{codecs::jpeg::JpegDecoder, metadata::Orientation, DynamicImage, ImageDecoder};
use std::collections::HashSet;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

/// The files have fewer than ten directories. A damaged one could lead around for ever.
const MOST_DIRECTORIES: usize = 32;
const MOST_ENTRIES: usize = 1000;
const MOST_BYTES: u32 = 64 << 20;
const MOST_PIXELS: u64 = 200_000_000;

struct Found { at: u64, len: u32, size: [u32; 2] }

/// The smallest picture inside that is at least this large, the right way up.
pub fn preview(path: &Path, side: u32) -> Option<Opened> {
    let mut r = BufReader::new(files::open(path).ok()?);
    let (all, up) = pictures(&mut r)?;
    let best = all.into_iter().filter(|f| f.size[0].max(f.size[1]) >= side).min_by_key(|f| f.size[0] as u64 * f.size[1] as u64)?;
    r.seek(SeekFrom::Start(best.at)).ok()?;
    let mut b = vec![];
    r.take(best.len as u64).read_to_end(&mut b).ok()?;
    let mut d = JpegDecoder::new(Cursor::new(b)).ok()?;
    let own = d.orientation().ok()?;
    let space = space_of(&mut d);
    let mut img = DynamicImage::from_decoder(d).ok()?;
    img.apply_orientation(up.and_then(Orientation::from_exif).unwrap_or(own));
    Some(Opened { img, space })
}

/// All JPEG pictures that a camera would show, and which way up they go if the file says so.
fn pictures(r: &mut (impl Read + Seek)) -> Option<(Vec<Found>, Option<u8>)> {
    let head: [u8; 8] = bytes(r, 0)?;
    if head == *b"FUJIFILM" {
        let place: [u8; 8] = bytes(r, 84)?;
        let [at, len] = [0, 4].map(|i| u32::from_be_bytes([place[i], place[i + 1], place[i + 2], place[i + 3]]));
        return Some((looked_at(r, at, len).into_iter().collect(), None));
    }
    let big = match &head[..4] { b"MM\0*" => true, b"II*\0" | b"IIRO" | b"IIRS" | b"IIU\0" => false, _ => return None };
    let mut t = Tiff { r, big };
    let mut waiting = vec![t.long(&head[4..])];
    let (mut seen, mut places, mut up) = (HashSet::new(), vec![], None);
    while let Some(at) = waiting.pop() {
        if at == 0 || seen.len() >= MOST_DIRECTORIES || !seen.insert(at) { continue }
        let Some(d) = t.directory(at) else { continue };
        if seen.len() == 1 { up = d.first(274).and_then(|o| u8::try_from(o).ok()) }
        waiting.extend(&d.more);
        waiting.push(d.next);
        places.extend(d.first(513).zip(d.first(514)));
        // Panasonic's own place for it.
        places.extend(d.of(46).map(|e| (e.at, e.count)));
        // Sensor data can be a kind of JPEG as well, but it isn't a picture yet.
        const SENSOR: [u32; 2] = [32803, 34892];
        let is_jpeg = matches!(d.first(259), Some(6 | 7)) && !d.first(262).is_some_and(|p| SENSOR.contains(&p));
        if is_jpeg && d.of(273).is_some_and(|e| e.count == 1) { places.extend(d.first(273).zip(d.first(279))) }
    }
    places.sort_unstable();
    places.dedup();
    Some((places.into_iter().filter_map(|(at, len)| looked_at(t.r, at, len)).collect(), up))
}

/// What is there, if it is a JPEG that a screen can show.
fn looked_at(r: &mut (impl Read + Seek), at: u32, len: u32) -> Option<Found> {
    if !(64..=MOST_BYTES).contains(&len) { return None }
    let start = at as u64;
    if bytes::<2>(r, start)? != [0xFF, 0xD8] { return None }
    let mut p = start + 2;
    while p + 9 < start + len as u64 {
        let m: [u8; 9] = bytes(r, p)?;
        if m[0] != 0xFF { return None }
        if m[1] == 0xFF { p += 1; continue }
        // 0, 1 and 2 are for pictures. 3 is how some cameras keep what the sensor saw.
        if matches!(m[1], 0xC0..=0xC2) {
            let size = [u16::from_be_bytes([m[7], m[8]]) as u32, u16::from_be_bytes([m[5], m[6]]) as u32];
            return (size[0] > 0 && size[1] > 0 && size[0] as u64 * size[1] as u64 <= MOST_PIXELS && jpeg_could_hold(len as u64, size.into())).then_some(Found { at: start, len, size });
        }
        if matches!(m[1], 0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF | 0xD9 | 0xDA) { return None }
        p += 2 + u16::from_be_bytes([m[2], m[3]]).max(2) as u64;
    }
    None
}

fn bytes<const N: usize>(r: &mut (impl Read + Seek), at: u64) -> Option<[u8; N]> {
    let mut b = [0; N];
    r.seek(SeekFrom::Start(at)).ok()?;
    r.read_exact(&mut b).ok()?;
    Some(b)
}

struct Tiff<'a, R> { r: &'a mut R, big: bool }
/// One row of a directory. `at` is its value, or where its values are.
struct Row { tag: u16, count: u32, at: u32 }
struct Directory { rows: Vec<Row>, /** Those inside this one. */ more: Vec<u32>, next: u32 }
impl Directory {
    fn of(&self, tag: u16) -> Option<&Row> { self.rows.iter().find(|r| r.tag == tag) }
    fn first(&self, tag: u16) -> Option<u32> { self.of(tag).map(|r| r.at) }
}

impl<R: Read + Seek> Tiff<'_, R> {
    fn short(&self, b: &[u8]) -> u16 { let v = [b[0], b[1]]; if self.big { u16::from_be_bytes(v) } else { u16::from_le_bytes(v) } }
    fn long(&self, b: &[u8]) -> u32 { let v = [b[0], b[1], b[2], b[3]]; if self.big { u32::from_be_bytes(v) } else { u32::from_le_bytes(v) } }

    fn directory(&mut self, at: u32) -> Option<Directory> {
        let count = bytes::<2>(self.r, at as u64)?;
        let count = self.short(&count) as usize;
        if count > MOST_ENTRIES { return None }
        let mut b = vec![0; count * 12 + 4];
        self.r.read_exact(&mut b).ok()?;
        let rows: Vec<Row> = b[..count * 12].chunks(12).map(|c| {
            let (kind, count) = (self.short(&c[2..]), self.long(&c[4..]));
            Row { tag: self.short(c), count, at: if kind == 3 && count == 1 { self.short(&c[8..]) as u32 } else { self.long(&c[8..]) } }
        }).collect();
        let mut more = vec![];
        if let Some(inside) = rows.iter().find(|r| r.tag == 330) {
            if inside.count == 1 { more.push(inside.at) }
            else { for i in 0..inside.count.min(MOST_DIRECTORIES as u32) as u64 { let b = bytes::<4>(self.r, inside.at as u64 + i * 4)?; more.push(self.long(&b)) } }
        }
        Some(Directory { rows, more, next: self.long(&b[count * 12..]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(w: u32, h: u32) -> Vec<u8> {
        let mut b = Cursor::new(vec![]);
        image::RgbImage::from_fn(w, h, |x, _| image::Rgb([if x < w / 2 { 220 } else { 20 }, 30, 30])).write_to(&mut b, image::ImageFormat::Jpeg).unwrap();
        b.into_inner()
    }
    /// Directories of rows with one long each, and pictures behind them. The first also leads to the last.
    fn raw(dirs: &[&[(u16, u32)]], pictures: &[&[u8]]) -> Vec<u8> {
        let size = |d: &[(u16, u32)]| 2 + d.len() * 12 + 4;
        let mut at = 8;
        let starts: Vec<usize> = dirs.iter().map(|d| { let s = at; at += size(d); s }).collect();
        let mut places = vec![];
        for p in pictures { places.push(at); at += p.len() }
        let mut out = b"II*\0\x08\0\0\0".to_vec();
        for (n, d) in dirs.iter().enumerate() {
            out.extend((d.len() as u16).to_le_bytes());
            for (tag, v) in *d {
                // 1000 and on stand for where a picture is, 2000 and on for how long it is, 3000 for a directory.
                let v = match *v { 1000..=1009 => places[*v as usize - 1000] as u32, 2000..=2009 => pictures[*v as usize - 2000].len() as u32, 3000..=3009 => starts[*v as usize - 3000] as u32, v => v };
                out.extend([&tag.to_le_bytes()[..], &4u16.to_le_bytes(), &1u32.to_le_bytes(), &v.to_le_bytes()].concat());
            }
            out.extend((if n + 2 < dirs.len() { starts[n + 1] as u32 } else { 0 }).to_le_bytes());
        }
        out.extend(pictures.concat());
        out
    }
    fn shown(b: &[u8], side: u32) -> Option<(u32, u32)> {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.cr2");
        std::fs::write(&p, b).unwrap();
        preview(&p, side).map(|o| (o.img.width(), o.img.height()))
    }

    #[test]
    fn the_smallest_picture_that_is_large_enough_is_used() {
        let (small, middle, large) = (jpeg(160, 120), jpeg(800, 600), jpeg(2000, 1500));
        // The large one in the first directory as a strip, the small one the old way, the middle one inside.
        let b = raw(&[&[(259, 6), (273, 1002), (279, 2002), (330, 3002)], &[(513, 1000), (514, 2000)], &[(513, 1001), (514, 2001)]], &[&small, &middle, &large]);
        assert_eq!([100, 360, 720, 1800, 3000].map(|s| shown(&b, s)), [Some((160, 120)), Some((800, 600)), Some((800, 600)), Some((2000, 1500)), None]);
    }

    #[test]
    fn it_is_the_right_way_up() {
        let p = jpeg(400, 300);
        assert_eq!(shown(&raw(&[&[(274, 6), (513, 1000), (514, 2000)]], &[&p]), 100), Some((300, 400)));
        let mut fuji = b"FUJIFILMCCD-RAW ".to_vec();
        fuji.resize(84, 0);
        fuji.extend([100u32.to_be_bytes(), (p.len() as u32).to_be_bytes()].concat());
        fuji.resize(100, 0);
        fuji.extend(&p);
        assert_eq!(shown(&fuji, 100), Some((400, 300)));
    }

    #[test]
    fn sensor_data_and_strange_files_give_nothing() {
        let p = jpeg(400, 300);
        let mut sensor = p.clone();
        let at = sensor.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        sensor[at + 1] = 0xC3;
        assert_eq!(shown(&raw(&[&[(259, 6), (273, 1000), (279, 2000)]], &[&sensor]), 100), None);
        assert_eq!(shown(&raw(&[&[(259, 7), (262, 32803), (273, 1000), (279, 2000)]], &[&p]), 100), None);
        // A directory that leads to itself, and one far past the end.
        assert_eq!(shown(&raw(&[&[(330, 3000)]], &[]), 100), None);
        assert_eq!(shown(&raw(&[&[(330, u32::MAX), (513, u32::MAX), (514, 5000)]], &[]), 100), None);
        let b = raw(&[&[(274, 6), (513, 1000), (514, 2000)]], &[&p]);
        for cut in (0..b.len()).step_by(7) { let _ = shown(&b[..cut], 100); }
        for n in 0..b.len().min(400) { let mut b = b.clone(); b[n] ^= 0xFF; let _ = shown(&b, 100); }
    }
}
