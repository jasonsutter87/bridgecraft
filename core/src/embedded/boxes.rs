//! RAW files that aren't TIFF files, from what others published about them:
//! CR3 https://github.com/lclevy/canon_cr3, CRW https://exiftool.org/canon_raw.html,
//! X3F in Sigma's own description, MRW http://www.dalibor.cz/software/minolta-raw-mrw-file-format.
//!
//! Each loop here ends after a fixed number of steps, whatever a file says.
use super::{bytes, looked_at, measured, All, Found, Tiff};
use std::io::{Read, Seek, SeekFrom};

/// Real files have fewer than thirty in one place.
const MOST: usize = 200;

fn long(b: &[u8], big: bool) -> u32 { let v = [b[0], b[1], b[2], b[3]]; if big { u32::from_be_bytes(v) } else { u32::from_le_bytes(v) } }

/// The values of EXIF for a photo that has to be turned by so many degrees to the right.
fn turned_by(degrees: u32) -> Option<u8> { match degrees { 90 => Some(6), 180 => Some(3), 270 => Some(8), _ => None } }

/// One box: its name, and where what is in it begins and ends.
pub(crate) struct Part { pub name: [u8; 4], pub from: u64, pub to: u64 }

/// The boxes one after the other from here to there (ISO/IEC 14496-12, section 4.2).
pub(crate) fn parts(r: &mut (impl Read + Seek), mut from: u64, to: u64) -> Vec<Part> {
    let mut all = vec![];
    while from + 8 <= to && all.len() < MOST {
        let Some(b) = bytes::<8>(r, from) else { break };
        let (mut size, mut head) = (long(&b, true) as u64, 8);
        if size == 1 {
            let Some(b) = bytes::<8>(r, from + 8) else { break };
            (size, head) = (u64::from_be_bytes(b), 16);
        }
        let end = if size == 0 { to } else { from.saturating_add(size) };
        if end < from + head || end > to { break }
        all.push(Part { name: [b[4], b[5], b[6], b[7]], from: from + head, to: end });
        from = end;
    }
    all
}
fn within(r: &mut (impl Read + Seek), part: &Part, name: &[u8; 4]) -> Option<Part> { parts(r, part.from, part.to).into_iter().find(|p| p.name == *name) }

/// CR3: a small one and one of 1620 pixels in boxes of their own, and the full one as the first track.
pub fn canon(r: &mut (impl Read + Seek)) -> Option<All> {
    const ABOUT: [u8; 16] = [0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48];
    const PREVIEW: [u8; 16] = [0xea, 0xf4, 0x2b, 0x5e, 0x1c, 0x98, 0x4b, 0x88, 0xb9, 0xfb, 0xb7, 0xdc, 0x40, 0x6e, 0x4d, 0x16];
    if bytes::<4>(r, 8)? != *b"crx " { return None }
    let len = r.seek(SeekFrom::End(0)).ok()?;
    let (mut all, mut up) = (vec![], None);
    for top in parts(r, 0, len) {
        if &top.name == b"uuid" && bytes(r, top.from) == Some(PREVIEW) {
            // Eight more bytes, which nobody knows the meaning of.
            for p in parts(r, top.from + 24, top.to) { if &p.name == b"PRVW" { all.extend(in_box(r, &p)) } }
        }
        if &top.name != b"moov" { continue }
        for p in parts(r, top.from, top.to) {
            if &p.name == b"trak" { all.extend(track(r, &p)) }
            if &p.name != b"uuid" || bytes(r, p.from) != Some(ABOUT) { continue }
            for p in parts(r, p.from + 16, p.to) {
                if &p.name == b"THMB" { all.extend(in_box(r, &p)) }
                if &p.name == b"CMT1" { up = way_up(r, p.from) }
            }
        }
    }
    Some((all, up))
}

/// The picture begins after a few numbers. How many depends on the box's version.
fn in_box(r: &mut (impl Read + Seek), p: &Part) -> Option<Found> {
    let head: [u8; 24] = bytes(r, p.from)?;
    let start = head.windows(2).position(|w| w == [0xFF, 0xD8])? as u64;
    looked_at(r, p.from + start, u32::try_from(p.to - p.from - start).ok()?)
}

/// A track with a single picture. The others have what the sensor saw, which isn't a JPEG.
fn track(r: &mut (impl Read + Seek), p: &Part) -> Option<Found> {
    let p = within(r, p, b"mdia")?;
    let p = within(r, &p, b"minf")?;
    let p = within(r, &p, b"stbl")?;
    let (sizes, places) = (within(r, &p, b"stsz")?, within(r, &p, b"co64")?);
    let size: [u8; 12] = bytes(r, sizes.from)?;
    let place: [u8; 16] = bytes(r, places.from)?;
    if long(&size[8..], true) != 1 || long(&place[4..], true) != 1 { return None }
    // Without a size for all of them, a list of sizes follows.
    let len = match long(&size[4..], true) { 0 => long(&bytes::<4>(r, sizes.from + 12)?, true), one => one };
    looked_at(r, u64::from_be_bytes(place[8..].try_into().ok()?), len)
}

/// What a TIFF file inside the file says.
fn way_up(r: &mut (impl Read + Seek), base: u64) -> Option<u8> { let (mut t, first) = tiff(r, base)?; t.directory(first)?.first(274)?.try_into().ok() }

fn tiff<R: Read + Seek>(r: &mut R, base: u64) -> Option<(Tiff<'_, R>, u32)> {
    let head: [u8; 8] = bytes(r, base)?;
    let big = match &head[..4] { b"MM\0*" => true, b"II*\0" => false, _ => return None };
    Some((Tiff { r, big, base }, long(&head[4..], big)))
}

/// CRW, which Canon used before: heaps with a list at their end, one inside the other.
pub fn canon_before(r: &mut (impl Read + Seek)) -> Option<All> {
    const LARGE: u16 = 0x2007;
    const SMALL: u16 = 0x2008;
    const IMAGE_INFO: u16 = 0x1810;
    let head: [u8; 14] = bytes(r, 0)?;
    if &head[6..] != b"HEAPCCDR" { return None }
    let len = r.seek(SeekFrom::End(0)).ok()?;
    let mut waiting = vec![(long(&head[2..], false) as u64, len)];
    let (mut all, mut up, mut steps) = (vec![], None, 0);
    while let Some((from, to)) = waiting.pop() {
        steps += 1;
        // The place of the list, a count of 2 bytes, and 10 for each entry.
        if steps > MOST || to > len || to < from.saturating_add(6) { continue }
        let list = from + bytes::<4>(r, to - 4).map_or(u64::MAX >> 1, |b| long(&b, false) as u64);
        let Some(count) = bytes::<2>(r, list) else { continue };
        for i in 0..(u16::from_le_bytes(count) as usize).min(MOST) as u64 {
            let Some(e) = bytes::<10>(r, list + 2 + i * 10) else { break };
            let (tag, size, at) = (u16::from_le_bytes([e[0], e[1]]), long(&e[2..], false), from + long(&e[6..], false) as u64);
            match tag {
                LARGE | SMALL => all.extend(looked_at(r, at, size)),
                IMAGE_INFO => up = bytes::<16>(r, at).and_then(|b| turned_by(long(&b[12..], false))),
                _ if matches!(tag & 0xF800, 0x2800 | 0x3000) && waiting.len() < MOST => waiting.push((at, at + size as u64)),
                _ => {}
            }
        }
    }
    Some((all, up))
}

/// X3F: the last four bytes say where the list of its sections is.
pub fn sigma(r: &mut (impl Read + Seek)) -> Option<All> {
    const JPEG: u32 = 18;
    let rotation = long(&bytes::<4>(r, 36)?, false);
    let len = r.seek(SeekFrom::End(0)).ok()?;
    let list = long(&bytes::<4>(r, len.checked_sub(4)?)?, false) as u64;
    let head: [u8; 12] = bytes(r, list)?;
    if &head[..4] != b"SECd" { return None }
    let mut all = vec![];
    for i in 0..(long(&head[8..], false) as usize).min(MOST) as u64 {
        let Some(e) = bytes::<12>(r, list + 12 + i * 12) else { break };
        let (at, size) = (long(&e, false) as u64, long(&e[4..], false));
        if !matches!(&e[8..], b"IMAG" | b"IMA2") { continue }
        // The section's name and version, what it is for, and how it is kept. The picture is after 28 bytes.
        let Some(s) = bytes::<16>(r, at) else { continue };
        if &s[..4] == b"SECi" && long(&s[12..], false) == JPEG { all.extend(looked_at(r, at + 28, size.saturating_sub(28))) }
    }
    Some((all, turned_by(rotation)))
}

/// Where the camera maker's own notes are in a TIFF file.
fn notes<R: Read + Seek>(t: &mut Tiff<'_, R>, first: &super::Directory) -> Option<u32> { t.directory(first.first(34665)?)?.first(37500) }

/// ORF is a TIFF file, but its preview is among the maker's own notes, in the settings there
/// (https://exiftool.org/TagNames/Olympus.html).
pub fn olympus<R: Read + Seek>(t: &mut Tiff<'_, R>, first: &super::Directory) -> Option<Found> {
    const SETTINGS: u16 = 0x2020;
    let at = notes(t, first)? as u64;
    let head: [u8; 16] = bytes(t.r, t.base + at)?;
    // How the notes begin, and whether places in them count from there. If not, from the file's start.
    let (skip, from_here) = match &head {
        [b'O', b'L', b'Y', b'M', b'P', 0, ..] => (8, false),
        [b'O', b'L', b'Y', b'M', b'P', b'U', b'S', 0, ..] => (12, true),
        b"OM SYSTEM\0\0\0II\x04\0" => (16, true),
        _ => return None,
    };
    let base = if from_here { t.base + at } else { t.base };
    let mut t = Tiff { r: &mut *t.r, big: t.big, base };
    let d = t.directory(if from_here { skip } else { u32::try_from(at).ok()?.checked_add(skip)? })?;
    let d = t.directory(d.first(SETTINGS)?)?;
    looked_at(t.r, base + d.first(0x101)? as u64, d.first(0x102)?)
}

/// MRW: blocks, and in one of them a TIFF file. The preview is among the camera maker's own notes.
pub fn minolta(r: &mut (impl Read + Seek)) -> Option<All> {
    let mut at = 8;
    let base = (0..MOST).find_map(|_| {
        let head: Option<[u8; 8]> = bytes(r, at);
        let Some(head) = head else { at = u64::MAX >> 1; return None };
        at += 8;
        if &head[..4] == b"\0TTW" { return Some(at) }
        at += long(&head[4..], true) as u64;
        None
    })?;
    let (mut t, first) = tiff(r, base)?;
    let d = t.directory(first)?;
    let up = d.first(274).and_then(|o| u8::try_from(o).ok());
    let notes = notes(&mut t, &d)?;
    let d = t.directory(notes)?;
    let place = d.first(0x88).zip(d.first(0x89)).or_else(|| d.of(0x81).map(|e| (e.at, e.count)));
    // Its first byte is wrong in most files, so only the second can tell.
    let found = place.and_then(|(at, len)| {
        let start = base + at as u64;
        (bytes::<2>(r, start)?[1] == 0xD8).then(|| measured(r, start, len))?
    });
    Some((found.into_iter().collect(), up))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{jpeg, shown, survives};

    fn part(name: &[u8; 4], inside: &[u8]) -> Vec<u8> { [&(inside.len() as u32 + 8).to_be_bytes()[..], name, inside].concat() }
    /// A TIFF file that only says which way up the photo goes, and where the notes are.
    fn tiff_with(up: u32, notes: u32) -> Vec<u8> {
        let row = |tag: u16, kind: u16, v: u32| [&tag.to_be_bytes()[..], &kind.to_be_bytes(), &1u32.to_be_bytes(), &if kind == 3 { v << 16 } else { v }.to_be_bytes()].concat();
        // The second directory begins after the first, which has two rows.
        [b"MM\0*\0\0\0\x08\0\x02".to_vec(), row(274, 3, up), row(34665, 4, 38), vec![0; 4], b"\0\x01".to_vec(), row(37500, 4, notes), vec![0; 4]].concat()
    }

    fn cr3(sizes: &[u8]) -> Vec<u8> {
        let (small, middle, full) = (jpeg(160, 120), jpeg(500, 350), jpeg(750, 500));
        let about = [&[0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48][..],
            &part(b"CMT1", &tiff_with(6, 0)), &part(b"THMB", &[&[0; 16][..], &small].concat())].concat();
        let preview = [&[0xea, 0xf4, 0x2b, 0x5e, 0x1c, 0x98, 0x4b, 0x88, 0xb9, 0xfb, 0xb7, 0xdc, 0x40, 0x6e, 0x4d, 0x16, 0, 0, 0, 0, 0, 0, 0, 1][..],
            &part(b"PRVW", &[&[0; 16][..], &middle].concat())].concat();
        // The full one is right after this first box of 24 bytes, and 8 of its own.
        let place = [&[0, 0, 0, 0, 0, 0, 0, 1][..], &32u64.to_be_bytes()].concat();
        let list = part(b"stbl", &[part(b"stsz", &[sizes, &(full.len() as u32).to_be_bytes()].concat()), part(b"co64", &place)].concat());
        let track = part(b"trak", &part(b"mdia", &part(b"minf", &list)));
        [part(b"ftyp", b"crx \0\0\0\x01crx isom"), part(b"mdat", &full), part(b"moov", &[part(b"uuid", &about), track].concat()), part(b"uuid", &preview)].concat()
    }

    #[test]
    fn canon_has_three_and_the_full_one_is_a_track() {
        let b = cr3(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        // On its side, as the notes say.
        assert_eq!([100, 300, 600, 1000].map(|s| shown(&b, s)), [Some((120, 160)), Some((350, 500)), Some((500, 750)), None]);
        // One size for all is said before the count. A track of many pictures isn't a photo.
        let one = [&[0; 4][..], &(jpeg(750, 500).len() as u32).to_be_bytes(), &[0, 0, 0, 1]].concat();
        assert_eq!(shown(&cr3(&one), 600), Some((500, 750)));
        assert_eq!(shown(&cr3(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9]), 600), None);
        survives(&b);
        // It can be turned, which is noted beside it.
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.cr3");
        std::fs::write(&p, &b).unwrap();
        crate::meta::turn::turn(&p, true).unwrap();
        assert_eq!((crate::meta::turn::beside(&p), std::fs::read(&p).unwrap() == b), (1, true));
    }

    #[test]
    fn canon_before_has_heaps_in_heaps() {
        let row = |tag: u16, len: usize, at: usize| [&tag.to_le_bytes()[..], &(len as u32).to_le_bytes(), &(at as u32).to_le_bytes()].concat();
        let heap = |data: Vec<u8>, rows: Vec<Vec<u8>>| [data.clone(), (rows.len() as u16).to_le_bytes().to_vec(), rows.concat(), (data.len() as u32).to_le_bytes().to_vec()].concat();
        let (small, large) = (jpeg(160, 120), jpeg(900, 600));
        let info = heap([&[0; 12][..], &270u32.to_le_bytes()].concat(), vec![row(0x1810, 16, 0)]);
        let data = [&small[..], &large, &info].concat();
        let rows = vec![row(0x2008, small.len(), 0), row(0x2007, large.len(), small.len()), row(0x300a, info.len(), small.len() + large.len())];
        let b = [b"II\x1a\0\0\0HEAPCCDR\0\0\0\0\0\0\0\0\0\0\0\0".to_vec(), heap(data, rows)].concat();
        assert_eq!([100, 800].map(|s| shown(&b, s)), [Some((120, 160)), Some((600, 900))]);
        survives(&b);
        // One that contains itself.
        let round = [b"II\x1a\0\0\0HEAPCCDR\0\0\0\0\0\0\0\0\0\0\0\0".to_vec(), heap(vec![], vec![row(0x300a, 16, 0)])].concat();
        assert_eq!(shown(&round, 1), None);
    }

    #[test]
    fn sigma_lists_its_sections_at_the_end() {
        let p = jpeg(600, 400);
        let section = |kept: u32, inside: &[u8]| [b"SECi\0\0\x02\0\x02\0\0\0", &kept.to_le_bytes()[..], &[0; 12], inside].concat();
        let (picture, sensor) = (section(18, &p), section(30, &p));
        let mut b = b"FOVb".to_vec();
        b.resize(36, 0);
        b.extend(90u32.to_le_bytes());
        let (one, two) = (b.len(), b.len() + picture.len());
        b.extend([&picture[..], &sensor].concat());
        let list = b.len() as u32;
        b.extend(b"SECd\0\0\x02\0\x02\0\0\0");
        for (at, len) in [(one, picture.len()), (two, sensor.len())] { b.extend([&(at as u32).to_le_bytes()[..], &(len as u32).to_le_bytes(), b"IMA2"].concat()) }
        b.extend(list.to_le_bytes());
        assert_eq!(shown(&b, 100), Some((400, 600)));
        survives(&b);
    }

    #[test]
    fn minoltas_first_byte_is_mended() {
        let mut p = jpeg(640, 480);
        p[0] = 2;
        let mut t = tiff_with(8, 56);
        let row = |tag: u16, v: u32| [&tag.to_be_bytes()[..], &4u16.to_be_bytes(), &1u32.to_be_bytes(), &v.to_be_bytes()].concat();
        let start = t.len() as u32 + 2 + 24 + 4;
        assert_eq!(t.len(), 56);
        t.extend([&2u16.to_be_bytes()[..], &row(0x88, start), &row(0x89, p.len() as u32), &[0; 4], &p].concat());
        let b = [part(b"\0PRD", &[]), t].concat();
        // Blocks don't count their own eight bytes.
        let b = [b"\0MRM\0\0\0\0\0PRD\0\0\0\0\0TTW".to_vec(), (b.len() as u32).to_be_bytes().to_vec(), b[8..].to_vec()].concat();
        assert_eq!(shown(&b, 100), Some((480, 640)));
        survives(&b);
    }

    #[test]
    fn the_preview_of_olympus_is_in_the_makers_notes() {
        let p = jpeg(800, 600);
        let row = |tag: u16, v: u32| [&tag.to_be_bytes()[..], &4u16.to_be_bytes(), &1u32.to_be_bytes(), &v.to_be_bytes()].concat();
        for (name, first) in [(&b"OLYMPUS\0MM\x03\0"[..], 12), (b"OM SYSTEM\0\0\0II\x04\0", 16)] {
            let settings = first + 18;
            let start = settings + 30;
            let notes = [name, &[0, 1], &row(0x2020, settings), &[0; 4], &[0, 2], &row(0x101, start), &row(0x102, p.len() as u32), &[0; 4], &p].concat();
            let b = [tiff_with(1, 56), notes].concat();
            assert_eq!(shown(&b, 100), Some((800, 600)), "{name:?}");
            survives(&b);
        }
    }
}
