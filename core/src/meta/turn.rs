//! Rotating without touching a pixel. A photo says which way up it goes with a number from
//! 1 to 8, and only that number is changed: inside JPEG, PNG and TIFF files, and in the
//! `.xmp` file beside a RAW photo, which is never written to.
//!
//! TIFF 6.0 specification, section 2 for the layout and "Orientation" for the numbers.
//! EXIF, in JPEG and PNG, is a small TIFF file of its own.
use crate::words::t;
use super::{here, jpeg, png, sidecar, sidecar_text, stamps, Refused, Stamps};
use crate::entry::{ext_of, is_raw};
use crate::{background, facts, files, fsutil, xmp};
use std::io::Cursor;
use std::path::Path;

/// What each quarter turn to the right leads to: first those as they were taken, then mirrored ones.
const ROUNDS: [[u16; 4]; 2] = [[1, 6, 3, 8], [2, 7, 4, 5]];
fn place(o: u16) -> (usize, usize) { ROUNDS.iter().enumerate().find_map(|(m, r)| Some((m, r.iter().position(|x| *x == o)?))).unwrap_or((0, 0)) }
/// The number after this many quarter turns to the right.
fn after(o: u16, quarters: usize) -> u16 { let (m, at) = place(o); ROUNDS[m][(at + quarters) % 4] }

fn is_tiff(path: &Path) -> bool { matches!(ext_of(path).as_str(), "tif" | "tiff") }
/// Whether it is a kind that can be rotated this way.
pub fn can_turn(path: &Path) -> bool { super::is_jpeg(path) || super::is_png(path) || is_tiff(path) || is_raw(&ext_of(path)) }

/// A quarter turn to the right, or to the left.
pub fn turn(path: &Path, right: bool) -> Result<(), String> {
    const TRIES: u64 = 5;
    here(path)?;
    if !can_turn(path) { return Err(t("only JPEG, PNG, TIFF and RAW photos can be rotated").into()) }
    let quarters = if right { 1 } else { 3 };
    for n in 1.. {
        match turn_now(path, quarters, stamps(path)) {
            Err(Refused::Changed) if n < TRIES => background::pause(std::time::Duration::from_millis(10 * n)),
            done => return done.map_err(|e| e.to_string()),
        }
    }
    unreachable!()
}

fn turn_now(path: &Path, quarters: usize, was: Stamps) -> Result<(), Refused> {
    if is_raw(&ext_of(path)) {
        let own = facts::orientation(path).ok_or(t("BridgeCraft can't tell which way up this RAW photo was taken"))?;
        let text = sidecar_text(path)?;
        let now = text.as_deref().and_then(xmp::orientation).unwrap_or(own);
        let new = xmp::with_orientation(text.as_deref().unwrap_or(xmp::EMPTY), after(now, quarters))?;
        return Ok(fsutil::replace_unchanged(&sidecar(path), new.as_bytes(), was[1])?);
    }
    let b = files::read(path, files::LARGEST).map_err(|e| e.to_string())?;
    let out = if is_tiff(path) { with_orientation(&b, |o| after(o, quarters))?.0 }
        else if super::is_png(path) { png_turned(&b, quarters)? }
        else { jpeg_turned(&b, quarters)? };
    Ok(fsutil::replace_unchanged(path, &out, was[0])?)
}

fn jpeg_turned(b: &[u8], quarters: usize) -> Result<Vec<u8>, String> {
    let (block, new) = turned_block(jpeg::exif(b)?, quarters)?;
    let out = jpeg::with_exif(b, &block)?;
    // Some apps go by this one. It is only kept true, not added.
    match jpeg::xmp(&out)? {
        Some(x) if xmp::orientation(&x).is_some() => jpeg::with_xmp(&out, &xmp::with_orientation(&x, new)?),
        _ => Ok(out),
    }
}

/// Adobe's apps read a PNG's XMP, and most others its EXIF, so it goes in both.
fn png_turned(b: &[u8], quarters: usize) -> Result<Vec<u8>, String> {
    let old = png::find(Cursor::new(b), true)?;
    let exif = png::exif(b);
    let said = old.as_ref().and_then(|p| xmp::orientation(&p.text));
    let (block, new) = match (&exif, said) {
        (None, Some(o)) => (alone(after(o, quarters)), after(o, quarters)),
        _ => turned_block(exif.map(|r| &b[r]), quarters)?,
    };
    let text = xmp::with_orientation(old.as_ref().map_or(xmp::EMPTY, |p| &p.text), new)?;
    let out = png::with_exif(&png::with_xmp(b, old, &text)?, &block)?;
    png::find(Cursor::new(&out), true)?;
    Ok(out)
}

fn turned_block(exif: Option<&[u8]>, quarters: usize) -> Result<(Vec<u8>, u16), String> {
    match exif { Some(b) => with_orientation(b, |o| after(o, quarters)), None => { let new = after(1, quarters); Ok((alone(new), new)) } }
}

/// EXIF that says nothing but this.
pub(crate) fn alone(o: u16) -> Vec<u8> { [&b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01"[..], &o.to_be_bytes(), &[0; 6]].concat() }

const TAG: u16 = 0x0112;
fn damaged() -> &'static str { t("its details are damaged, so it can't be rotated safely") }

/// The same TIFF with another orientation, and what that is. If it has none, the first
/// directory gets a new copy at the end, since there is no room in the old one. Nothing
/// else moves: other parts of the file are found by their distance from its start.
fn with_orientation(b: &[u8], change: impl Fn(u16) -> u16) -> Result<(Vec<u8>, u16), String> {
    let big = match b.get(..4) { Some(b"MM\0*") => true, Some(b"II*\0") => false, _ => return Err(damaged().into()) };
    let short = |v: [u8; 2]| if big { u16::from_be_bytes(v) } else { u16::from_le_bytes(v) };
    let long = |v: [u8; 4]| if big { u32::from_be_bytes(v) } else { u32::from_le_bytes(v) };
    let (put16, put32) = (|n: u16| if big { n.to_be_bytes() } else { n.to_le_bytes() }, |n: u32| if big { n.to_be_bytes() } else { n.to_le_bytes() });
    let at16 = |at: usize| b.get(at..at + 2).map(|v| short([v[0], v[1]])).ok_or(damaged());
    let first = b.get(4..8).map(|v| long([v[0], v[1], v[2], v[3]]) as usize).ok_or(damaged())?;
    let count = at16(first)? as usize;
    let list = b.get(first + 2..first + 2 + count * 12 + 4).ok_or(damaged())?;
    let (rows, next) = list.split_at(count * 12);
    let mut out = b.to_vec();
    let mut new = change(1);
    if let Some(i) = rows.chunks(12).position(|r| short([r[0], r[1]]) == TAG) {
        // One short number, which is kept in the row itself.
        let row = first + 2 + i * 12;
        if b[row + 2..row + 8] != [put16(3).as_slice(), &put32(1)].concat() { return Err(damaged().into()) }
        new = change(at16(row + 8)?);
        out[row + 8..row + 10].copy_from_slice(&put16(new));
    } else {
        if out.len() % 2 == 1 { out.push(0) }
        let start = u32::try_from(out.len()).map_err(|_| t("this file is too large to rotate"))?;
        let before = rows.chunks(12).take_while(|r| short([r[0], r[1]]) < TAG).count() * 12;
        let row = [put16(TAG).as_slice(), &put16(3), &put32(1), &put16(new), &[0; 2]].concat();
        out.extend([put16(count as u16 + 1).as_slice(), &rows[..before], &row, &rows[before..], next].concat());
        out[4..8].copy_from_slice(&put32(start));
    }
    if !only_turned(b, &out, new) { return Err(damaged().into()) }
    Ok((out, new))
}

/// Whether what its fields hold could all be in it. Each can point at any part, so a small file
/// can claim the same bytes thousands of times, and reading it would fill the memory.
pub(crate) fn is_modest(b: &[u8]) -> bool {
    const MOST_LISTS: usize = 1000;
    const MOST_TEXT: u64 = 4 << 20;
    /// Lists that a field leads to: EXIF, GPS, and what cameras need among themselves.
    const LEADS: [u16; 3] = [0x8769, 0x8825, 0xA005];
    let big = b.starts_with(b"MM");
    let short = |at: usize| b.get(at..at.checked_add(2)?).map(|v| { let v = [v[0], v[1]]; if big { u16::from_be_bytes(v) } else { u16::from_le_bytes(v) } });
    let long = |at: usize| b.get(at..at.checked_add(4)?).map(|v| { let v = [v[0], v[1], v[2], v[3]]; if big { u32::from_be_bytes(v) } else { u32::from_le_bytes(v) } });
    // A few programs do share a value between two fields.
    let (mut left, mut text) = (b.len() as u64 * 2 + 65_536, MOST_TEXT);
    let mut lists: Vec<usize> = long(4).map(|n| n as usize).into_iter().collect();
    let mut seen = 0;
    while let Some(at) = lists.pop() {
        if at == 0 { continue }
        seen += 1;
        if seen > MOST_LISTS { return false }
        let Some(n) = short(at) else { continue };
        for row in (0..n as usize).map(|i| at + 2 + i * 12) {
            let (Some(tag), Some(kind), Some(count), Some(value)) = (short(row), short(row + 2), long(row + 4), long(row + 8)) else { break };
            let size = count as u64 * match kind { 1 | 2 | 6 | 7 => 1, 3 | 8 => 2, 4 | 9 | 11 | 13 => 4, 5 | 10 | 12 => 8, _ => 0 };
            // More than all of the file isn't read by anyone.
            if size > b.len() as u64 { continue }
            let Some(rest) = left.checked_sub(size) else { return false };
            left = rest;
            if kind == 2 { let Some(rest) = text.checked_sub(size) else { return false }; text = rest }
            if LEADS.contains(&tag) { lists.push(value as usize) }
        }
        lists.extend(long(at + 2 + n as usize * 12).map(|n| n as usize));
    }
    true
}

/// Reads both the way everyone else will: all fields are there as before, but for this one.
fn only_turned(old: &[u8], new: &[u8], o: u16) -> bool {
    if !is_modest(old) { return false }
    let read = |b: &[u8]| exif::Reader::new().continue_on_error(true).read_raw(b.to_vec()).or_else(|e| e.distill_partial_result(|_| {})).ok();
    let (Some(a), Some(b)) = (read(old), read(new)) else { return false };
    let is_it = |f: &&exif::Field| f.tag == exif::Tag::Orientation && f.ifd_num == exif::In::PRIMARY;
    let rest = |e: &exif::Exif| { let mut v: Vec<String> = e.fields().filter(|f| !is_it(f)).map(|f| format!("{:?}", (f.tag, f.ifd_num, &f.value))).collect(); v.sort(); v };
    rest(&a) == rest(&b) && b.get_field(exif::Tag::Orientation, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0)) == Some(o as u32)
}

/// How many quarter turns to the right a RAW photo's `.xmp` file asks for, beyond what the camera said.
pub fn beside(path: &Path) -> u8 {
    if !is_raw(&ext_of(path)) || files::is_online_only(&sidecar(path)) { return 0 }
    let Some(asked) = sidecar_text(path).ok().flatten().and_then(|s| xmp::orientation(&s)) else { return 0 };
    let Some(own) = facts::orientation(path) else { return 0 };
    let ((m, a), (n, b)) = (place(own), place(asked));
    if m == n { ((b + 4 - a) % 4) as u8 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pictures::{decode_ourselves, Ours};
    use image::{DynamicImage, RgbImage};

    /// Every corner has its own shade.
    fn picture() -> RgbImage { RgbImage::from_fn(48, 32, |x, y| image::Rgb([if x < 24 { 20 } else { 120 } + if y < 16 { 0 } else { 60 }; 3])) }
    fn seen(p: &Path) -> RgbImage { let Ours::Done(Some(i)) = decode_ourselves(p, 48) else { panic!() }; DynamicImage::from(i).to_rgb8() }
    fn alike(a: &RgbImage, b: &RgbImage) -> bool { a.dimensions() == b.dimensions() && a.pixels().zip(b.pixels()).filter(|(a, b)| a.0[0].abs_diff(b.0[0]) > 12).count() < 80 }

    #[test]
    fn what_is_seen_turns_and_the_pixels_stay() {
        let d = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "b.png", "c.tif"] {
            let p = d.path().join(name);
            picture().save(&p).unwrap();
            super::super::edit(&p, &[super::super::Edit::Rating(4)]).unwrap();
            let mut want = DynamicImage::from(seen(&p));
            for (n, right) in [true, true, false, true, true, true, true, false].into_iter().enumerate() {
                turn(&p, right).unwrap();
                want = if right { want.rotate90() } else { want.rotate270() };
                assert!(alike(&seen(&p), &want.to_rgb8()), "{name} after {n}");
                let size = facts::read(&p).size.unwrap();
                assert_eq!(size, [want.width(), want.height()], "{name} after {n}");
            }
            assert_eq!(super::super::read(&p).unwrap().rating, 4, "{name}");
            // What is stored is the picture as it was.
            let mut r = image::ImageReader::open(&p).unwrap();
            r.no_limits();
            assert!(alike(&r.decode().unwrap().to_rgb8(), &picture()), "{name}");
        }
    }

    #[test]
    fn mirrored_ones_turn_too() {
        use image::metadata::Orientation;
        let start = DynamicImage::from(picture());
        for o in 1..=8 {
            let as_seen = |o: u16| { let mut i = start.clone(); i.apply_orientation(Orientation::from_exif(o as u8).unwrap()); i };
            assert_eq!(as_seen(o).rotate90(), as_seen(after(o, 1)), "{o}");
            assert_eq!(after(after(o, 1), 3), o);
        }
    }

    #[test]
    fn a_tiff_without_the_number_gets_one_and_a_strange_one_is_refused() {
        // Little-endian, with an ImageWidth, a Software text behind the directory, and an odd length.
        let old = [&b"II*\0\x08\0\0\0\x02\0"[..], &[0, 1, 3, 0, 1, 0, 0, 0, 48, 0, 0, 0], &[0x31, 1, 2, 0, 5, 0, 0, 0, 38, 0, 0, 0], &[0; 4], b"Tool\0"].concat();
        let (new, o) = with_orientation(&old, |o| after(o, 1)).unwrap();
        assert_eq!((o, &new[8..old.len()]), (6, &old[8..]));
        let (again, o) = with_orientation(&new, |o| after(o, 1)).unwrap();
        assert_eq!((o, again.len()), (3, new.len()));
        for cut in 0..old.len() - 5 { assert!(with_orientation(&old[..cut], |o| o).is_err(), "{cut}") }
        let mut bad = old.clone();
        bad[4] = 200;
        assert!(with_orientation(&bad, |o| o).is_err());
        assert!(with_orientation(b"MM\0+\0\x08\0\0\0\0\0\0\0\0\0\x10", |o| o).is_err(), "a kind of TIFF for very large files");
    }

    #[test]
    fn a_raw_photo_is_never_written_to() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.nef");
        let raw = alone(6);
        std::fs::write(&p, &raw).unwrap();
        assert_eq!(beside(&p), 0);
        turn(&p, true).unwrap();
        assert_eq!(beside(&p), 1);
        let side = std::fs::read_to_string(d.path().join("a.xmp")).unwrap();
        assert_eq!(xmp::orientation(&side), Some(3), "from 6, a quarter to the right");
        super::super::edit(&p, &[super::super::Edit::Rating(5)]).unwrap();
        turn(&p, false).unwrap();
        turn(&p, false).unwrap();
        assert_eq!((beside(&p), super::super::read(&p).unwrap().rating), (3, 5));
        assert_eq!(std::fs::read(&p).unwrap(), raw);
        // One that doesn't say how it was taken can't be put the other way up for sure.
        let odd = d.path().join("b.cr3");
        std::fs::write(&odd, b"\0\0\0\x18ftypcrx ").unwrap();
        assert!(turn(&odd, true).is_err() && !d.path().join("b.xmp").exists());
        for n in ["c.heic", "d.psd", "e.gif", "f.mp4"] { std::fs::write(d.path().join(n), b"x").unwrap(); assert!(turn(&d.path().join(n), true).unwrap_err().contains("can be rotated"), "{n}") }
    }
}
