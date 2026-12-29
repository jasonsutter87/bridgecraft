//! Where HEIC, AVIF and WebP files keep their Exif: a box or a chunk somewhere in the file
//! (ISO/IEC 14496-12 and 23008-12 annex A, and Google's "WebP Container Specification").
//! It is found without reading what it says, so that it can be checked first.
use crate::embedded::parts;
use std::io::{Read, Seek, SeekFrom};

/// The list of what is in a HEIC file, and the Exif itself, are far smaller.
const MOST_LIST: u64 = 4 << 20;
const MOST_EXIF: u64 = 1 << 20;
const MOST_PIECES: u64 = 100;
/// An animation has one for each of its pictures, and the Exif comes after them.
const MOST_CHUNKS: usize = 100_000;

/// The Exif in such a file, which is a small TIFF file.
pub(crate) fn exif(r: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    let head = piece(r, 0, 12, 12)?;
    let b = if head.starts_with(b"RIFF") && head.ends_with(b"WEBP") { webp(r)? } else { heif(r)? };
    // Some programs put before it what a JPEG has there.
    Some(b.strip_prefix(b"Exif\0\0").map(<[u8]>::to_vec).unwrap_or(b))
}

fn piece(r: &mut (impl Read + Seek), at: u64, len: u64, most: u64) -> Option<Vec<u8>> {
    if len > most { return None }
    let mut b = vec![];
    r.seek(SeekFrom::Start(at)).ok()?;
    r.take(len).read_to_end(&mut b).ok()?;
    (b.len() as u64 == len).then_some(b)
}

fn webp(r: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    let mut at = 12;
    for _ in 0..MOST_CHUNKS {
        let head = piece(r, at, 8, 8)?;
        let len = u32::from_le_bytes(head[4..].try_into().ok()?) as u64;
        if head.starts_with(b"EXIF") { return piece(r, at + 8, len, MOST_EXIF) }
        at += 8 + len + (len & 1);
    }
    None
}

/// The next number of so many bytes.
fn number(b: &mut &[u8], bytes: usize) -> Option<u64> {
    let (now, rest) = b.split_at_checked(bytes)?;
    *b = rest;
    (bytes <= 8).then(|| now.iter().fold(0, |n, x| n << 8 | *x as u64))
}
/// The next box in one that was read already: its name, and what is in it.
fn next_box<'a>(b: &mut &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let all = *b;
    let mut rest = all;
    let (mut len, name) = (number(&mut rest, 4)? as usize, all.get(4..8)?);
    let mut head = 8;
    if len == 1 { rest = &all[8..]; (len, head) = (number(&mut rest, 8)?.try_into().ok()?, 16) }
    if len == 0 { len = all.len() }
    let inside = all.get(head..len)?;
    *b = &all[len..];
    Some((name, inside))
}

fn heif(r: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    let end = r.seek(SeekFrom::End(0)).ok()?;
    let top = parts(r, 0, end);
    if &top.first()?.name != b"ftyp" { return None }
    let meta = top.iter().find(|p| &p.name == b"meta")?;
    let meta = piece(r, meta.from, meta.to - meta.from, MOST_LIST)?;
    // Four bytes for its version, and then boxes.
    let (mut rest, mut item, mut places, mut data) = (meta.get(4..)?, None, None, &[][..]);
    while let Some((name, inside)) = next_box(&mut rest) {
        match name { b"iinf" => item = exif_item(inside), b"iloc" => places = Some(inside), b"idat" => data = inside, _ => {} }
    }
    let (in_data, all) = pieces(places?, item?)?;
    let mut out = vec![];
    for (at, len) in all {
        let left = MOST_EXIF - out.len() as u64;
        let (at, len) = if in_data { (at, if len == 0 { (data.len() as u64).checked_sub(at)? } else { len }) } else { (at, if len == 0 { end.checked_sub(at)? } else { len }) };
        out.extend(if in_data { piece(&mut std::io::Cursor::new(data), at, len, left)? } else { piece(r, at, len, left)? });
    }
    // How far after this number the TIFF file begins.
    let skip = u32::from_be_bytes(out.get(..4)?.try_into().ok()?) as usize;
    out.get(4usize.checked_add(skip)?..).map(<[u8]>::to_vec)
}

/// The number of the item that is the Exif.
fn exif_item(mut list: &[u8]) -> Option<u64> {
    let version = number(&mut list, 4)? >> 24;
    number(&mut list, if version == 0 { 2 } else { 4 })?;
    while let Some((_, mut about)) = next_box(&mut list) {
        let id = if number(&mut about, 4)? >> 24 == 3 { 4 } else { 2 };
        let id = number(&mut about, id)?;
        // After two bytes about its protection.
        if about.get(2..6) == Some(b"Exif") { return Some(id) }
    }
    None
}

/// Where an item is, and whether that is in the list's own box of data or in the file.
fn pieces(mut list: &[u8], item: u64) -> Option<(bool, Vec<(u64, u64)>)> {
    let version = number(&mut list, 4)? >> 24;
    if version > 2 { return None }
    let sizes = number(&mut list, 2)? as usize;
    let (at, len, base, index) = (sizes >> 12, sizes >> 8 & 15, sizes >> 4 & 15, if version == 0 { 0 } else { sizes & 15 });
    let wide = if version == 2 { 4 } else { 2 };
    for _ in 0..number(&mut list, wide)? {
        let id = number(&mut list, wide)?;
        let kept = if version == 0 { 0 } else { number(&mut list, 2)? & 15 };
        let elsewhere = number(&mut list, 2)? != 0;
        let base = number(&mut list, base)?;
        let count = number(&mut list, 2)?;
        if id != item { list = list.get(count as usize * (index + at + len)..)?; continue }
        if elsewhere || kept > 1 || count > MOST_PIECES { return None }
        let all = (0..count).map(|_| { number(&mut list, index)?; Some((base.checked_add(number(&mut list, at)?)?, number(&mut list, len)?)) }).collect::<Option<_>>()?;
        return Some((kept == 1, all));
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    fn a_box(name: &[u8; 4], inside: &[u8]) -> Vec<u8> { [&(inside.len() as u32 + 8).to_be_bytes()[..], name, inside].concat() }
    pub fn webp_with(exif: &[u8]) -> Vec<u8> {
        let chunk = |name: &[u8; 4], b: &[u8]| [name, &(b.len() as u32).to_le_bytes()[..], b, &[0][..b.len() & 1]].concat();
        let all = [b"WEBP".to_vec(), chunk(b"odd ", b"abc"), chunk(b"EXIF", exif)].concat();
        [b"RIFF", &(all.len() as u32).to_le_bytes()[..], &all].concat()
    }
    /// With more items than an iPhone's largest photos have. The Exif is the last one, in two pieces.
    pub fn heif_with(exif: &[u8], in_data: bool) -> Vec<u8> {
        const OTHERS: u16 = 300;
        let exif = [&6u32.to_be_bytes()[..], b"Exif\0\0", exif].concat();
        let start = a_box(b"ftyp", b"heic\0\0\0\0mif1heic");
        let about = |id: u16, kind: &[u8; 4]| a_box(b"infe", &[&[2, 0, 0, 0][..], &id.to_be_bytes(), &[0, 0], kind, &[0]].concat());
        let list = a_box(b"iinf", &[&[0; 4][..], &(OTHERS + 1).to_be_bytes(), &(1..=OTHERS).flat_map(|n| about(n, b"hvc1")).collect::<Vec<_>>(), &about(OTHERS + 1, b"Exif")].concat());
        let meta = |base: u32| {
            let place = |id: u16, kept: u16, all: &[[u32; 2]]| [&id.to_be_bytes()[..], &kept.to_be_bytes(), &[0, 0], &base.to_be_bytes(), &(all.len() as u16).to_be_bytes(), &all.iter().flatten().flat_map(|n| n.to_be_bytes()).collect::<Vec<_>>()].concat();
            let places = [&[1, 0, 0, 0, 0x44, 0x40][..], &(OTHERS + 1).to_be_bytes(), &(1..=OTHERS).flat_map(|n| place(n, 0, &[[0, 9]])).collect::<Vec<_>>(), &place(OTHERS + 1, in_data as u16, &[[0, 5], [5, exif.len() as u32 - 5]])].concat();
            a_box(b"meta", &[&[0; 4][..], &list, &a_box(b"iloc", &places), &if in_data { a_box(b"idat", &exif) } else { vec![] }].concat())
        };
        let at = if in_data { 0 } else { (start.len() + meta(0).len() + 8) as u32 };
        [start, meta(at), a_box(b"mdat", if in_data { b"-" } else { &exif })].concat()
    }

    #[test]
    fn the_exif_is_found_wherever_it_is() {
        let tiff = b"II*\0 and so on, odd";
        for b in [webp_with(tiff), webp_with(&[b"Exif\0\0", &tiff[..]].concat()), heif_with(tiff, false), heif_with(tiff, true)] {
            assert_eq!(exif(&mut Cursor::new(&b)).as_deref(), Some(&tiff[..]));
            for cut in 0..b.len() { let _ = exif(&mut Cursor::new(&b[..cut])); }
            for n in 0..b.len() { for bits in [0xFF, 1, 0x80] { let mut b = b.clone(); b[n] ^= bits; let _ = exif(&mut Cursor::new(b)); } }
        }
        assert_eq!(exif(&mut Cursor::new(b"RIFF\x04\0\0\0WEBP")), None);
    }

    #[test]
    fn too_much_of_it_is_left_alone() {
        for b in [webp_with(&vec![1; MOST_EXIF as usize + 1]), heif_with(&vec![1; MOST_EXIF as usize], false)] { assert_eq!(exif(&mut Cursor::new(b)), None) }
    }
}
