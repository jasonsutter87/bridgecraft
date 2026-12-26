//! What a photo tells about the person who took it, and copies that don't.
//!
//! A clean copy is made of the parts that are needed to draw the picture, and nothing else. So
//! what isn't known here is left out too. The picture's own data is taken over as it is.
//!
//! Sources: ITU T.81 for JPEG, the W3C PNG specification, Exif 2.32, the XMP specification part 2,
//! and the IPTC's Information Interchange Model for Photoshop's block in a JPEG.
use crate::entry::ext_of;
use crate::meta::turn;
use crate::{disk as fs, files, fsutil, xmp};
use exif::{Context, Exif, In, Tag};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What a photo can carry, the most private first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Carries { Place, Serial, Names, Preview, Behind, Date, Camera, Words, Other }
pub const ALL: [Carries; 9] = [Carries::Place, Carries::Serial, Carries::Names, Carries::Preview, Carries::Behind, Carries::Date, Carries::Camera, Carries::Words, Carries::Other];

impl Carries {
    pub fn name(self) -> &'static str {
        match self {
            Carries::Place => "Where it was taken", Carries::Serial => "Serial numbers", Carries::Names => "Names", Carries::Preview => "A small preview",
            Carries::Behind => "Something behind the picture", Carries::Date => "Dates", Carries::Camera => "Camera and software", Carries::Words => "Title, keywords and rating", Carries::Other => "Other details",
        }
    }
    /// Why it matters, where the name alone doesn't say.
    pub fn why(self) -> &'static str {
        match self {
            Carries::Serial => "They tell that photos came from the same camera",
            Carries::Preview => "It can show the picture as it was before it was cropped or changed",
            Carries::Behind => "Such as the short film that some phones add",
            Carries::Other => "BridgeCraft can't tell what all of it says",
            _ => "",
        }
    }
}

/// Each with what the photo says, if that can be put in words.
pub type Found = BTreeMap<Carries, Vec<String>>;

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub found: Found,
    /// Whether a clean copy can be made.
    pub can_clean: bool,
    /// Whether all of the file was understood. If not, it can carry more than what was found.
    pub complete: bool,
}

fn note(f: &mut Found, what: Carries, text: impl Into<String>) {
    const LONGEST: usize = 80;
    const MOST: usize = 12;
    let text: String = text.into().chars().filter(|c| !fsutil::unseen(*c)).take(LONGEST).collect();
    let all = f.entry(what).or_default();
    if !text.trim().is_empty() && all.len() < MOST && !all.contains(&text) { all.push(text) }
}

fn is_jpeg(p: &Path) -> bool { matches!(ext_of(p).as_str(), "jpg" | "jpeg") }
fn is_png(p: &Path) -> bool { ext_of(p) == "png" }

pub fn check(path: &Path) -> Result<Report, String> {
    let read = || files::read(path, files::LARGEST).map_err(|e| e.to_string());
    let mut found = Found::new();
    let clean = if is_jpeg(path) { let b = read()?; for p in jpeg_parts(&b)? { jpeg_part(&b, &p, &mut found) } true }
        else if is_png(path) { let b = read()?; for p in png_parts(&b)? { png_part(&b, &p, &mut found) } true }
        else { false };
    if !clean {
        let facts = crate::facts::read(path);
        if facts.spot.is_some() { note(&mut found, Carries::Place, "") }
        for (name, text) in facts.credits { note(&mut found, if matches!(name, "Creator" | "Copyright") { Carries::Names } else { Carries::Words }, text) }
        if let Some(t) = facts.taken { note(&mut found, Carries::Date, t) }
        if !matches!(ext_of(path).as_str(), "mp4" | "mov" | "psd" | "psb" | "pdf") {
            if let Ok(f) = files::open(path) {
                use std::io::Read;
                let mut r = std::io::BufReader::new(f.take(files::LARGEST));
                let mut b = vec![];
                // Most of them are a kind of TIFF, and the others keep one inside.
                let e = exif::Reader::new().continue_on_error(true).read_from_container(&mut std::io::Cursor::new({ let _ = r.read_to_end(&mut b); b }));
                if let Ok(e) = e.or_else(|e| e.distill_partial_result(|_| {})) { from_exif(&e, &mut found) }
            }
        }
    }
    Ok(Report { found, can_clean: clean, complete: clean })
}

/// The same picture without anything about it. None for a kind that can't be cleaned.
pub fn clean(path: &Path) -> Result<Vec<u8>, String> {
    let b = files::read(path, files::LARGEST).map_err(|e| e.to_string())?;
    if is_jpeg(path) { clean_jpeg(&b) } else if is_png(path) { clean_png(&b) } else { Err("BridgeCraft can't clean this kind of file yet".into()) }
}

/// Saves a clean copy in the folder, and looks at it again. What it still carries is said.
pub fn save_clean(path: &Path, folder: &Path) -> Result<(PathBuf, Found), String> {
    let new = clean(path)?;
    let to = fsutil::free_name(folder, path.file_name().ok_or("it has no name")?);
    let tmp = fsutil::temp_beside(&to);
    let done = fsutil::replace(&tmp, &new).and_then(|_| fsutil::rename_new(&tmp, &to));
    if let Err(e) = done { let _ = fs::remove_file(&tmp); return Err(e.to_string()) }
    let left = check(&to)?.found;
    Ok((to, left))
}

// JPEG

/// From where to where, its marker, and where what it says begins.
#[derive(Debug)]
struct Part { at: std::ops::Range<usize>, kind: [u8; 4], body: std::ops::Range<usize> }
/// Not a marker of a JPEG: the picture's own data, and what comes after its end.
const PIXELS: [u8; 4] = *b"data";
const REST: [u8; 4] = *b"rest";

fn jpeg_parts(b: &[u8]) -> Result<Vec<Part>, String> {
    const DAMAGED: &str = "it is a damaged JPEG";
    if !b.starts_with(&[0xFF, 0xD8]) { return Err("it isn't a JPEG, whatever its name says".into()) }
    let (mut p, mut all) = (2, vec![]);
    let one = |m: u8| [0, 0, 0, m];
    loop {
        if *b.get(p).ok_or(DAMAGED)? != 0xFF { return Err(DAMAGED.into()) }
        let marker = *b.get(p + 1).ok_or(DAMAGED)?;
        // Any number of these can come before a marker.
        if marker == 0xFF { p += 1; continue }
        if marker == 0xD9 {
            all.push(Part { at: p..p + 2, kind: one(marker), body: p + 2..p + 2 });
            // Zeros only fill up a block of the disk.
            if b[p + 2..].iter().any(|x| *x != 0) { all.push(Part { at: p + 2..b.len(), kind: REST, body: p + 2..b.len() }) }
            return Ok(all);
        }
        let len = b.get(p + 2..p + 4).map(|l| u16::from_be_bytes([l[0], l[1]]) as usize).filter(|l| *l >= 2).ok_or(DAMAGED)?;
        let end = p + 2 + len;
        if end > b.len() { return Err(DAMAGED.into()) }
        all.push(Part { at: p..end, kind: one(marker), body: p + 4..end });
        p = end;
        if marker != 0xDA { continue }
        // The pixels go on until a marker that isn't one of theirs.
        let stop = (p..b.len().saturating_sub(1)).find(|&i| b[i] == 0xFF && !matches!(b[i + 1], 0x00 | 0xD0..=0xD7 | 0xFF)).ok_or(DAMAGED)?;
        all.push(Part { at: p..stop, kind: PIXELS, body: p..stop });
        p = stop;
    }
}

const JFIF: &[u8] = b"JFIF\0";
const ICC: &[u8] = b"ICC_PROFILE\0";
const ADOBE: &[u8] = b"Adobe";
const EXIF: &[u8] = b"Exif\0";
const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const PHOTOSHOP: &[u8] = b"Photoshop 3.0\0";
/// The JFIF header without the small preview that it can have.
const JFIF_ALONE: usize = 14;

/// What a decoder needs: frames, tables, pixels, and what says how to read the colours.
fn jpeg_needs(b: &[u8], p: &Part) -> bool {
    let body = &b[p.body.clone()];
    match p.kind {
        PIXELS => true,
        REST => false,
        [.., 0xE0] => body.starts_with(JFIF) && body.len() == JFIF_ALONE,
        [.., 0xE2] => body.starts_with(ICC),
        [.., 0xEE] => body.starts_with(ADOBE) && body.len() == 12,
        [.., m] => matches!(m, 0xC0..=0xCF | 0xD9..=0xDF),
    }
}

fn jpeg_part(b: &[u8], p: &Part, f: &mut Found) {
    let body = &b[p.body.clone()];
    if jpeg_needs(b, p) { return }
    match p.kind {
        REST => note(f, Carries::Behind, crate::entry::size_text(body.len() as u64)),
        [.., 0xE0] if body.starts_with(JFIF) => note(f, Carries::Preview, ""),
        [.., 0xE1] if body.starts_with(EXIF) => exif_block(body.get(6..).unwrap_or_default(), f),
        [.., 0xE1] if body.starts_with(XMP) => xmp_block(&body[XMP.len()..], f),
        [.., 0xED] if body.starts_with(PHOTOSHOP) => iptc(&body[PHOTOSHOP.len()..], f),
        [.., 0xFE] => note(f, Carries::Words, String::from_utf8_lossy(body)),
        _ => note(f, Carries::Other, ""),
    }
}

fn clean_jpeg(b: &[u8]) -> Result<Vec<u8>, String> {
    let parts = jpeg_parts(b)?;
    let up = parts.iter().find(|p| p.kind == [0, 0, 0, 0xE1] && b[p.body.clone()].starts_with(EXIF)).and_then(|p| way_up(b.get(p.body.start + 6..p.body.end)?));
    let mut out = vec![0xFF, 0xD8];
    let mut turned = up.is_none();
    for p in &parts {
        let is_jfif = p.kind == [0, 0, 0, 0xE0] && b[p.body.clone()].starts_with(JFIF) && p.body.len() >= JFIF_ALONE;
        // The JFIF header stays first.
        if let (false, false, Some(o)) = (turned, is_jfif, up) {
            let block = [b"Exif\0\0".as_slice(), &turn::alone(o)].concat();
            out.extend([&[0xFF, 0xE1], (block.len() as u16 + 2).to_be_bytes().as_slice(), &block].concat());
            turned = true;
        }
        if is_jfif {
            // No columns and no rows of a preview.
            out.extend([&[0xFF, 0xE0, 0, JFIF_ALONE as u8 + 2], &b[p.body.start..p.body.start + 12], &[0, 0]].concat());
        } else if jpeg_needs(b, p) { out.extend(&b[p.at.clone()]) }
    }
    Ok(out)
}

// PNG

fn png_parts(b: &[u8]) -> Result<Vec<Part>, String> {
    const DAMAGED: &str = "it is a damaged PNG";
    if !b.starts_with(crate::meta::PNG_START) { return Err("it isn't a PNG, whatever its name says".into()) }
    let (mut p, mut all) = (crate::meta::PNG_START.len(), vec![]);
    loop {
        let head = b.get(p..p + 8).ok_or(DAMAGED)?;
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let end = p.checked_add(12).and_then(|e| e.checked_add(len)).filter(|e| *e <= b.len()).ok_or(DAMAGED)?;
        let kind = [head[4], head[5], head[6], head[7]];
        all.push(Part { at: p..end, kind, body: p + 8..end - 4 });
        p = end;
        if kind == *b"IEND" {
            if b[p..].iter().any(|x| *x != 0) { all.push(Part { at: p..b.len(), kind: REST, body: p..b.len() }) }
            return Ok(all);
        }
    }
}

/// The picture, its colours, and the frames of one that moves.
fn png_needs(kind: &[u8; 4]) -> bool {
    [b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"cHRM", b"gAMA", b"iCCP", b"sBIT", b"sRGB", b"cICP", b"mDCV", b"cLLI", b"bKGD", b"pHYs", b"acTL", b"fcTL", b"fdAT"].contains(&kind)
}

fn png_part(b: &[u8], p: &Part, f: &mut Found) {
    let body = &b[p.body.clone()];
    if png_needs(&p.kind) { return }
    match &p.kind {
        &REST => note(f, Carries::Behind, crate::entry::size_text(body.len() as u64)),
        b"eXIf" => exif_block(body, f),
        b"tIME" => note(f, Carries::Date, ""),
        b"iTXt" | b"tEXt" | b"zTXt" => {
            let (name, text) = body.split_at(body.iter().position(|x| *x == 0).unwrap_or(body.len()));
            match name {
                // A zero, two bytes about compression, a language and a translated name come first.
                b"XML:com.adobe.xmp" => xmp_block(text.get(3..).and_then(|t| t.splitn(3, |x| *x == 0).nth(2)).unwrap_or_default(), f),
                b"Author" | b"Copyright" => note(f, Carries::Names, String::from_utf8_lossy(text)),
                b"Creation Time" => note(f, Carries::Date, String::from_utf8_lossy(text)),
                b"Software" | b"Source" => note(f, Carries::Camera, String::from_utf8_lossy(text)),
                // Programs that make pictures write their whole instructions here.
                _ => note(f, Carries::Words, String::from_utf8_lossy(name)),
            }
        }
        _ => note(f, Carries::Other, ""),
    }
}

fn clean_png(b: &[u8]) -> Result<Vec<u8>, String> {
    let parts = png_parts(b)?;
    let up = parts.iter().find(|p| p.kind == *b"eXIf").and_then(|p| way_up(&b[p.body.clone()]));
    let mut out = crate::meta::PNG_START.to_vec();
    for p in parts.iter().filter(|p| png_needs(&p.kind)) { out.extend(&b[p.at.clone()]) }
    match up { Some(o) => crate::meta::png_with_exif(&out, &turn::alone(o)), None => Ok(out) }
}

// What the blocks say

fn read_exif(b: &[u8]) -> Option<Exif> { exif::Reader::new().continue_on_error(true).read_raw(b.to_vec()).or_else(|e| e.distill_partial_result(|_| {})).ok() }

/// Which way up it goes, unless that is as it is.
fn way_up(block: &[u8]) -> Option<u16> {
    read_exif(block)?.get_field(Tag::Orientation, In::PRIMARY)?.value.get_uint(0).filter(|o| (2..=8).contains(o)).map(|o| o as u16)
}

fn exif_block(b: &[u8], f: &mut Found) {
    // Ours: it says which way up, and no more.
    if (1..=8).any(|o| turn::alone(o) == b) { return }
    match read_exif(b) { Some(e) => from_exif(&e, f), None => note(f, Carries::Other, "") }
}

fn from_exif(e: &Exif, f: &mut Found) {
    for x in e.fields() {
        let text = || x.display_value().to_string().trim_matches('"').trim().to_owned();
        if x.ifd_num != In::PRIMARY { note(f, Carries::Preview, ""); continue }
        match x.tag {
            Tag::GPSVersionID => {}
            t if t.context() == Context::Gps => note(f, Carries::Place, match t { Tag::GPSLatitude | Tag::GPSLongitude => text(), _ => String::new() }),
            Tag::BodySerialNumber | Tag::LensSerialNumber | Tag::ImageUniqueID => note(f, Carries::Serial, text()),
            // The camera's own notes, which often have its number.
            Tag::MakerNote => note(f, Carries::Serial, "maybe in the camera's own notes"),
            Tag::Artist | Tag::Copyright | Tag::CameraOwnerName => note(f, Carries::Names, text()),
            Tag::DateTime | Tag::DateTimeOriginal | Tag::DateTimeDigitized => note(f, Carries::Date, text()),
            Tag::OffsetTime | Tag::OffsetTimeOriginal | Tag::OffsetTimeDigitized | Tag::SubSecTime | Tag::SubSecTimeOriginal | Tag::SubSecTimeDigitized => note(f, Carries::Date, ""),
            Tag::Make | Tag::Model | Tag::LensMake | Tag::LensModel | Tag::Software => note(f, Carries::Camera, text()),
            Tag::ImageDescription | Tag::UserComment => note(f, Carries::Words, text()),
            // About the picture alone.
            Tag::Orientation | Tag::XResolution | Tag::YResolution | Tag::ResolutionUnit | Tag::YCbCrPositioning | Tag::ExifVersion | Tag::FlashpixVersion | Tag::ColorSpace
                | Tag::PixelXDimension | Tag::PixelYDimension | Tag::ComponentsConfiguration | Tag::ImageWidth | Tag::ImageLength => {}
            t if t.context() == Context::Exif => note(f, Carries::Camera, ""),
            _ => note(f, Carries::Other, ""),
        }
    }
}

fn xmp_block(b: &[u8], f: &mut Found) {
    let Some(all) = std::str::from_utf8(b).ok().and_then(|t| xmp::said(t).ok()) else { return note(f, Carries::Other, "") };
    for (name, text) in all {
        let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
        let (what, text) = if has(&["GPS", "City", "Country", "State", "Location", "Sublocation"]) { (Carries::Place, text) }
            else if has(&["Serial", "UniqueID"]) { (Carries::Serial, text) }
            else if has(&["creator", "rights", "Credit", "Artist", "Owner", "Author", "Person", "CreatorContactInfo", "Copyright", "Source"]) && name != "CreatorTool" { (Carries::Names, text) }
            else if has(&["Date", "when"]) { (Carries::Date, text) }
            else if name == "image" || has(&["Thumbnail"]) { (Carries::Preview, String::new()) }
            else if has(&["Make", "Model", "Lens", "Software", "CreatorTool", "softwareAgent"]) { (Carries::Camera, text) }
            else if has(&["Rating", "Label", "subject", "title", "description", "Headline", "hierarchicalSubject", "Caption"]) { (Carries::Words, text) }
            else if name == "Orientation" { continue }
            else { (Carries::Other, String::new()) };
        note(f, what, text);
    }
}

/// Photoshop's block: pieces with a number each. Number 0x0404 holds what news agencies write.
fn iptc(mut b: &[u8], f: &mut Found) {
    while let Some(rest) = b.strip_prefix(b"8BIM") {
        let piece = (|| {
            let id = u16::from_be_bytes([*rest.first()?, *rest.get(1)?]);
            // A name with its length before it, filled up to an even number.
            let name = 1 + *rest.get(2)? as usize;
            let at = 2 + name + name % 2;
            let len = u32::from_be_bytes(rest.get(at..at + 4)?.try_into().ok()?) as usize;
            Some((id, rest.get(at + 4..at.checked_add(4)?.checked_add(len)?)?, rest.get(at + 4 + len + len % 2..).unwrap_or_default()))
        })();
        let Some((id, held, next)) = piece else { return note(f, Carries::Other, "") };
        match id {
            0x0404 => news(held, f),
            0x0409 | 0x040C => note(f, Carries::Preview, ""),
            // Pixels per inch, and a checksum.
            0x03ED | 0x0425 => {}
            _ => note(f, Carries::Other, ""),
        }
        b = next;
    }
}
fn news(mut b: &[u8], f: &mut Found) {
    while let [0x1C, record, field, a, c, rest @ ..] = b {
        let len = u16::from_be_bytes([*a, *c]) as usize;
        let Some(held) = rest.get(..len) else { return note(f, Carries::Other, "") };
        let text = String::from_utf8_lossy(held);
        match (record, field) {
            (1, _) | (2, 0) => {}
            (2, 26 | 27 | 90 | 92 | 95 | 100 | 101) => note(f, Carries::Place, text),
            (2, 80 | 85 | 110 | 115 | 116 | 118 | 122) => note(f, Carries::Names, text),
            (2, 30 | 35 | 37 | 38 | 47 | 55 | 60 | 62 | 63) => note(f, Carries::Date, text),
            (2, 65 | 70) => note(f, Carries::Camera, text),
            _ => note(f, Carries::Words, text),
        }
        b = &rest[len..];
    }
}

#[cfg(test)]
mod tests;
