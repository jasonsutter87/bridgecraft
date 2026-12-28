//! What a picture's header says about it: pixels, colour, camera and credits.
//! Only headers are read, never pixels. Whatever a file doesn't say stays empty.
//!
//! Sources: PNG and its `iCCP`, `sRGB`, `pHYs` and `eXIf` chunks (W3C PNG
//! specification), JPEG segments (ITU T.81, JFIF 1.02), the ICC profile format
//! (ICC.1) and the Photoshop file header (Adobe's published format).
use crate::entry::{ext_of, Kind};
use crate::geo::{self, Spot};
use crate::{files, meta};
use exif::{Exif, In, Tag, Value};
use std::io::{BufReader, Read, Seek};
use std::path::Path;

pub const CM_PER_INCH: f64 = 2.54;

/// A name and what the file says, in the order to show them.
pub type Named = Vec<(&'static str, String)>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// Width and height as shown, after any rotation the file asks for.
    pub size: Option<[u32; 2]>,
    /// The largest picture that the camera put inside a RAW photo.
    pub preview: Option<[u32; 2]>,
    /// Bits for each channel.
    pub bits: Option<u32>,
    pub mode: Option<&'static str>,
    pub profile: Option<String>,
    /// Pixels per inch, across and down.
    pub dpi: Option<[f64; 2]>,
    pub taken: Option<String>,
    /// Quarter turns to the right that were asked for beside a RAW photo.
    pub turn: u8,
    pub camera: Named,
    /// Title, description, creator and copyright.
    pub credits: Named,
    /// Where it was taken. This is private: think before showing it anywhere but on the map.
    pub spot: Option<Spot>,
}

pub fn named<'a>(list: &'a Named, name: &str) -> Option<&'a str> { list.iter().find(|n| n.0 == name).map(|n| n.1.as_str()) }

/// The names and color modes that are used here.
const OWN_NAMES: [&str; 24] = ["Camera", "Lens", "Aperture", "Shutter", "Exposure bias", "ISO", "Focal length", "On 35 mm film", "Program", "Metering", "White balance", "Flash",
    "Title", "Description", "Creator", "Copyright", "Bitmap", "Grayscale", "Indexed", "RGB", "CMYK", "Multichannel", "Duotone", "Lab"];
/// The same name, if it is one of ours, for facts that were saved.
pub(crate) fn own_name(name: &str) -> Option<&'static str> { OWN_NAMES.into_iter().find(|n| *n == name) }

impl Facts {
    pub fn orientation(&self) -> Option<&'static str> {
        let [w, h] = self.size?;
        Some(match w.cmp(&h) { std::cmp::Ordering::Less => "Portrait", std::cmp::Ordering::Equal => "Square", _ => "Landscape" })
    }
    /// The nearest common shape, whichever way up, or "Other".
    pub fn aspect(&self) -> Option<&'static str> {
        const SHAPES: [(&str, f64); 9] = [("1:1", 1.0), ("5:4", 1.25), ("4:3", 4.0 / 3.0), ("7:5", 1.4), ("3:2", 1.5), ("16:10", 1.6), ("16:9", 16.0 / 9.0), ("2:1", 2.0), ("21:9", 21.0 / 9.0)];
        const CLOSE: f64 = 0.01;
        let [w, h] = self.size?;
        if w == 0 || h == 0 { return None }
        let shape = w.max(h) as f64 / w.min(h) as f64;
        Some(SHAPES.iter().find(|s| (shape / s.1 - 1.0).abs() < CLOSE).map_or("Other", |s| s.0))
    }
}

pub fn read(path: &Path) -> Facts { read_and_place(path, true) }

/// The same, but for the place it doesn't look at all, so that not even the time this
/// takes depends on whether there is one.
pub fn read_without_place(path: &Path) -> Facts { Facts { spot: None, ..read_and_place(path, false) } }

/// Which way up a RAW photo was taken, 1 to 8. None if there is no telling.
pub(crate) fn orientation(raw: &Path) -> Option<u16> {
    let Some(e) = tiff(BufReader::new(files::open(raw).ok()?)) else { return crate::embedded::way_up(raw).map(u16::from).filter(|o| (1..=8).contains(o)) };
    Some(number(&e, Tag::Orientation).map(|o| o as u16).filter(|o| (1..=8).contains(o)).unwrap_or(1))
}

fn read_and_place(path: &Path, place: bool) -> Facts {
    let kind = Kind::of(path);
    let mut f = Facts::default();
    let mut exif = None;
    if matches!(kind, Kind::Image | Kind::Raw | Kind::Layered) {
        if let Ok(file) = files::open(path) {
            let r = BufReader::new(file);
            exif = match ext_of(path).as_str() {
                "jpg" | "jpeg" => jpeg(r, &mut f),
                "png" => png(r, &mut f),
                "psd" | "psb" => photoshop(r, &mut f),
                "heic" | "avif" | "webp" => exif::Reader::new().read_from_container(&mut r.take(LARGEST)).ok(),
                "tif" | "tiff" => tiff(r),
                _ if kind == Kind::Raw => tiff(r),
                _ => None,
            };
        }
        if f.size.is_none() && kind != Kind::Raw {
            f.size = files::open(path).ok().and_then(|r| imagesize::reader_size(BufReader::new(r)).ok()).and_then(|s| Some([s.width.try_into().ok()?, s.height.try_into().ok()?]));
        }
    }
    if kind == Kind::Raw { f.preview = crate::embedded::largest_size(path) }
    if let Some(e) = &exif { from_exif(e, kind, &ext_of(path), &mut f) }
    f.turn = meta::turn::beside(path);
    if f.turn % 2 == 1 { if let Some(s) = &mut f.size { s.reverse() } }
    let (credits, spot) = meta::credits_and_spot(path, place && f.spot.is_none());
    f.spot = f.spot.or(spot);
    for (name, value) in credits {
        match f.credits.iter_mut().find(|c| c.0 == name) { Some(c) => c.1 = value, None => f.credits.push((name, value)) }
    }
    f.credits.sort_by_key(|c| crate::xmp::CREDITS.iter().position(|x| x.1 == c.0));
    f
}

/// The largest header block worth reading. A damaged length can't ask for more.
const MOST: u64 = 4 * 1024 * 1024;
/// These keep their details anywhere in the file, in a block that says how long it is.
const LARGEST: u64 = 256 * 1024 * 1024;

fn block(r: &mut impl Read, len: u64) -> Option<Vec<u8>> {
    if len > MOST { return None }
    let mut b = Vec::new();
    r.take(len).read_to_end(&mut b).ok()?;
    (b.len() as u64 == len).then_some(b)
}
fn be16(b: &[u8], at: usize) -> Option<u32> { Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?).into()) }
fn be32(b: &[u8], at: usize) -> Option<u32> { Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?)) }
/// Exif is a small TIFF file. Keeps what is readable when part of it isn't.
fn raw_exif(b: Vec<u8>) -> Option<Exif> {
    exif::Reader::new().continue_on_error(true).read_raw(b).or_else(|e| e.distill_partial_result(|_| {})).ok()
}

fn jpeg(mut r: impl Read + Seek, f: &mut Facts) -> Option<Exif> {
    const JFIF: &[u8] = b"JFIF\0";
    const ICC: &[u8] = b"ICC_PROFILE\0";
    let (mut exif, mut parts) = (None, Vec::new());
    if block(&mut r, 2)? != [0xFF, 0xD8] { return None }
    while let Some(m) = block(&mut r, 2) {
        if m[0] != 0xFF { break }
        if m[1] == 0xFF { if r.seek_relative(-1).is_err() { break } continue }
        if matches!(m[1], 0xDA | 0xD9) { break }
        let Some(len) = block(&mut r, 2).and_then(|b| be16(&b, 0)).filter(|l| *l >= 2) else { break };
        let len = len as i64 - 2;
        // Frame headers, leaving out the tables that share their number range.
        let frame = matches!(m[1], 0xC0..=0xCF) && !matches!(m[1], 0xC4 | 0xC8 | 0xCC);
        if !frame && !matches!(m[1], 0xE0..=0xE2) { if r.seek_relative(len).is_err() { break } continue }
        let Some(b) = block(&mut r, len as u64) else { break };
        if frame {
            if let (Some(h), Some(w), [bits, ..]) = (be16(&b, 1), be16(&b, 3), &b[..]) {
                (f.size, f.bits) = (Some([w, h]).filter(|s| s[1] > 0), Some(*bits as u32));
                f.mode = match b.get(5) { Some(1) => Some("Grayscale"), Some(3) => Some("RGB"), Some(4) => Some("CMYK"), _ => None };
            }
        } else if m[1] == 0xE0 && b.starts_with(JFIF) {
            if let (Some(unit), Some(x), Some(y)) = (b.get(7), be16(&b, 8), be16(&b, 10)) {
                let to_inch = match unit { 1 => 1.0, 2 => CM_PER_INCH, _ => 0.0 };
                f.dpi = Some([x as f64 * to_inch, y as f64 * to_inch]).filter(|d| d[0] > 0.0 && d[1] > 0.0);
            }
        } else if m[1] == 0xE1 && b.starts_with(b"Exif\0\0") && exif.is_none() { exif = raw_exif(b[6..].to_vec()) }
        // A long profile is split up; each part carries its number.
        else if m[1] == 0xE2 && b.starts_with(ICC) && b.len() > ICC.len() + 2 { parts.push((b[ICC.len()], b[ICC.len() + 2..].to_vec())) }
    }
    parts.sort_by_key(|p| p.0);
    f.profile = profile_name(&parts.into_iter().flat_map(|p| p.1).collect::<Vec<_>>());
    exif
}

fn png(mut r: impl Read + Seek, f: &mut Facts) -> Option<Exif> {
    let mut exif = None;
    if block(&mut r, 8)? != meta::png::START { return None }
    while let Some(head) = block(&mut r, 8) {
        let (len, kind) = (be32(&head, 0)? as u64, &head[4..]);
        if matches!(kind, b"IDAT" | b"IEND") { break }
        if !matches!(kind, b"IHDR" | b"pHYs" | b"iCCP" | b"sRGB" | b"eXIf") { if r.seek_relative(len as i64 + 4).is_err() { break } continue }
        let Some(b) = block(&mut r, len) else { break };
        if r.seek_relative(4).is_err() { break }
        match kind {
            b"IHDR" => {
                f.size = be32(&b, 0).zip(be32(&b, 4)).map(|(w, h)| [w, h]);
                f.bits = b.get(8).map(|d| *d as u32);
                f.mode = match b.get(9) { Some(0 | 4) => Some("Grayscale"), Some(2 | 6) => Some("RGB"), Some(3) => Some("Indexed"), _ => None };
            }
            b"pHYs" => if b.get(8) == Some(&1) { f.dpi = be32(&b, 0).zip(be32(&b, 4)).map(|(x, y)| [x as f64 * CM_PER_INCH / 100.0, y as f64 * CM_PER_INCH / 100.0]).filter(|d| d[0] > 0.0 && d[1] > 0.0) },
            b"sRGB" => f.profile = Some("sRGB".into()),
            b"eXIf" => exif = raw_exif(b),
            _ => {
                // A name, a compression method, then the profile itself.
                let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
                let mut icc = Vec::new();
                let _ = flate2::read::ZlibDecoder::new(b.get(end + 2..).unwrap_or(&[])).take(MOST).read_to_end(&mut icc);
                f.profile = profile_name(&icc).or_else(|| Some(b[..end].iter().map(|c| *c as char).collect()));
            }
        }
    }
    exif
}

fn photoshop(mut r: impl Read + Seek, f: &mut Facts) -> Option<Exif> {
    let b = block(&mut r, 26).filter(|b| b.starts_with(b"8BPS"))?;
    f.size = be32(&b, 18).zip(be32(&b, 14)).map(|(w, h)| [w, h]);
    f.bits = be16(&b, 22);
    f.mode = match be16(&b, 24) {
        Some(0) => Some("Bitmap"), Some(1) => Some("Grayscale"), Some(2) => Some("Indexed"), Some(3) => Some("RGB"), Some(4) => Some("CMYK"),
        Some(7) => Some("Multichannel"), Some(8) => Some("Duotone"), Some(9) => Some("Lab"), _ => None,
    };
    // Next a colour table, then a list of numbered blocks, each padded to an even length.
    const RESOLUTION: u32 = 1005;
    const PROFILE: u32 = 1039;
    const EXIF: u32 = 1058;
    let table = be32(&block(&mut r, 4)?, 0)?;
    r.seek_relative(table.into()).ok()?;
    let mut left = be32(&block(&mut r, 4)?, 0)? as u64;
    let mut exif = None;
    while left >= 12 {
        let Some(head) = block(&mut r, 7).filter(|h| h.starts_with(b"8BIM")) else { break };
        let name = head[6] as u64 | 1; // with its length byte, an even count
        let Some(len) = r.seek_relative(name as i64).ok().and_then(|_| block(&mut r, 4)).and_then(|b| be32(&b, 0)) else { break };
        let even = len as u64 + (len as u64 & 1);
        let id = be16(&head, 4)?;
        if matches!(id, RESOLUTION | PROFILE | EXIF) {
            let Some(b) = block(&mut r, even) else { break };
            match id {
                // Always per inch, as 16.16 fixed point.
                RESOLUTION => f.dpi = be32(&b, 0).zip(be32(&b, 8)).map(|(x, y)| [x as f64 / 65536.0, y as f64 / 65536.0]).filter(|d| d[0] > 0.0 && d[1] > 0.0),
                PROFILE => f.profile = profile_name(&b),
                _ => exif = raw_exif(b),
            }
        } else if r.seek_relative(even as i64).is_err() { break }
        left = left.saturating_sub(7 + name + 4 + even);
    }
    exif
}

/// TIFF, and the RAW formats built on it. Their directory is usually near the
/// start; when it isn't, the details are left out rather than reading it all.
fn tiff(r: impl Read) -> Option<Exif> {
    let mut b = Vec::new();
    r.take(MOST / 4).read_to_end(&mut b).ok()?;
    raw_exif(b)
}

/// An ICC profile's own description. Version 2 stores it as ASCII, version 4 as
/// UTF-16 in several languages; the first one will do.
fn profile_name(icc: &[u8]) -> Option<String> {
    const TAGS: usize = 128;
    let count = be32(icc, TAGS)?.min(200) as usize;
    let tag = (0..count).map(|i| TAGS + 4 + i * 12).find(|at| icc.get(*at..at + 4) == Some(b"desc"))?;
    let d = icc.get(be32(icc, tag + 4)? as usize..)?;
    let name = match d.get(..4)? {
        b"desc" => String::from_utf8_lossy(d.get(12..12usize.checked_add(be32(d, 8)? as usize)?)?).into_owned(),
        b"mluc" => {
            let (len, at) = (be32(d, 20)? as usize, be32(d, 24)? as usize);
            let text = d.get(at..at.checked_add(len)?)?;
            String::from_utf16_lossy(&text.as_chunks().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>())
        }
        _ => return None,
    };
    let name = name.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_owned();
    (!name.is_empty()).then_some(name)
}

/// A number, or nothing for the zero-by-zero that cameras write for "unknown".
fn number(e: &Exif, tag: Tag) -> Option<f64> {
    let n = match &e.get_field(tag, In::PRIMARY)?.value {
        Value::Rational(v) => v.first()?.to_f64(),
        Value::SRational(v) => v.first()?.to_f64(),
        v => v.get_uint(0)? as f64,
    };
    n.is_finite().then_some(n)
}

fn words(e: &Exif, tag: Tag) -> Option<String> {
    let field = e.get_field(tag, In::PRIMARY)?;
    let s = match &field.value {
        Value::Ascii(v) if tag != Tag::DateTimeOriginal => v.iter().map(|b| String::from_utf8_lossy(b)).collect::<Vec<_>>().join(", "),
        _ => field.display_value().to_string(),
    };
    let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_owned();
    (!s.is_empty()).then_some(s)
}

/// A number above zero. Many cameras write zero for "unknown".
fn some(e: &Exif, tag: Tag) -> Option<f64> { number(e, tag).filter(|n| *n > 0.0) }
fn whole(e: &Exif, tag: Tag) -> Option<u32> { some(e, tag).map(|n| n as u32) }
/// Leaves out what the file doesn't say.
fn said<const N: usize>(rows: [(&'static str, Option<String>); N]) -> Named { rows.into_iter().filter_map(|(n, v)| Some((n, v?))).collect() }

fn from_exif(e: &Exif, kind: Kind, ext: &str, f: &mut Facts) {
    if kind == Kind::Raw { f.size = whole(e, Tag::PixelXDimension).zip(whole(e, Tag::PixelYDimension)).map(|(w, h)| [w, h]) }
    // HEIC and AVIF carry their own rotation, which the size already follows.
    let turned = number(e, Tag::Orientation).is_some_and(|o| (5.0..=8.0).contains(&o)) && !matches!(ext, "heic" | "avif");
    if turned { if let Some(s) = &mut f.size { s.reverse() } }
    if matches!(ext, "tif" | "tiff") { tiff_colour(e, f) }
    if f.dpi.is_none() && kind != Kind::Raw { f.dpi = exif_dpi(e) }
    f.spot = spot(e);
    f.taken = words(e, Tag::DateTimeOriginal);
    f.camera = camera(e);
    f.credits = said([("Creator", words(e, Tag::Artist)), ("Copyright", words(e, Tag::Copyright))]);
}

/// The camera's position, if all of it is there and makes sense.
fn spot(e: &Exif) -> Option<Spot> {
    let one = |tag, letter, direction| {
        let Value::Rational(parts) = &e.get_field(tag, In::PRIMARY)?.value else { return None };
        let Value::Ascii(letter) = &e.get_field(letter, In::PRIMARY)?.value else { return None };
        // Nothing divided by nothing means that the camera didn't know.
        let parts = parts.iter().map(|p| (p.denom != 0).then(|| p.to_f64())).collect::<Option<Vec<_>>>()?;
        geo::degrees(&parts, *letter.first()?.first()? as char, direction)
    };
    Spot::new(one(Tag::GPSLatitude, Tag::GPSLatitudeRef, geo::LATITUDE)?, one(Tag::GPSLongitude, Tag::GPSLongitudeRef, geo::LONGITUDE)?)
}

fn tiff_colour(e: &Exif, f: &mut Facts) {
    const PROFILE: Tag = Tag(exif::Context::Tiff, 34675);
    if let Some(Value::Undefined(icc, _)) = e.get_field(PROFILE, In::PRIMARY).map(|p| &p.value) { f.profile = profile_name(icc) }
    f.bits = whole(e, Tag::BitsPerSample);
    f.mode = match number(e, Tag::PhotometricInterpretation).map(|n| n as u32) {
        Some(0 | 1) => Some("Grayscale"), Some(2 | 6) => Some("RGB"), Some(3) => Some("Indexed"), Some(5) => Some("CMYK"), Some(8) => Some("Lab"), _ => None,
    };
}

fn exif_dpi(e: &Exif) -> Option<[f64; 2]> {
    // 2 is inches and also what a missing unit means; 3 is centimetres; 1 is no unit.
    let to_inch = match number(e, Tag::ResolutionUnit).map_or(2, |u| u as u32) { 2 => 1.0, 3 => CM_PER_INCH, _ => return None };
    some(e, Tag::XResolution).zip(some(e, Tag::YResolution)).map(|(x, y)| [x * to_inch, y * to_inch])
}

fn camera(e: &Exif) -> Named {
    let maker = words(e, Tag::Make).unwrap_or_default();
    let model = words(e, Tag::Model).map(|m| if m.to_lowercase().starts_with(&maker.to_lowercase()) { m } else { format!("{maker} {m}") });
    let shutter = some(e, Tag::ExposureTime).map(|t| if t < 0.4 { format!("1/{:.0} s", 1.0 / t) } else { format!("{} s", short(t)) });
    let bias = number(e, Tag::ExposureBiasValue).map(|b| if b.abs() < 0.05 { "0 EV".into() } else { format!("{b:+.1} EV") });
    let balance = number(e, Tag::WhiteBalance).and_then(|n| match n as u32 { 0 => Some("Auto".into()), 1 => Some("Manual".into()), _ => None });
    said([
        ("Camera", model),
        ("Lens", words(e, Tag::LensModel)),
        ("Aperture", some(e, Tag::FNumber).map(|n| format!("f/{}", short(n)))),
        ("Shutter", shutter),
        ("Exposure bias", bias),
        ("ISO", whole(e, Tag::PhotographicSensitivity).map(|n| n.to_string())),
        ("Focal length", some(e, Tag::FocalLength).map(|n| format!("{} mm", short(n)))),
        ("On 35 mm film", whole(e, Tag::FocalLengthIn35mmFilm).map(|n| format!("{n} mm"))),
        ("Program", words(e, Tag::ExposureProgram)),
        ("Metering", words(e, Tag::MeteringMode)),
        ("White balance", balance),
        ("Flash", words(e, Tag::Flash)),
    ])
}

/// At most one decimal, and none when it is zero.
fn short(n: f64) -> String { let s = format!("{n:.1}"); s.strip_suffix(".0").map(str::to_owned).unwrap_or(s) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_names_in_both_versions() {
        let icc = |desc: Vec<u8>| [vec![0; 128], vec![0, 0, 0, 1], b"desc".to_vec(), vec![0, 0, 0, 144, 0, 0, 0, desc.len() as u8], desc].concat();
        let old = [&b"desc\0\0\0\0\0\0\0\x05"[..], b"sRGB\0"].concat();
        let new = [&b"mluc\0\0\0\0\0\0\0\x01\0\0\0\x0cenUS\0\0\0\x04\0\0\0\x1c"[..], &[0, b'P', 0, b'3']].concat();
        assert_eq!(profile_name(&icc(old)).as_deref(), Some("sRGB"));
        assert_eq!(profile_name(&icc(new)).as_deref(), Some("P3"));
        for n in 0..160 { profile_name(&vec![0xFF; n]); }
    }
    /// A new one that isn't in the list would be lost when it is saved.
    #[test]
    fn every_name_is_known_again() {
        let code = include_str!("facts.rs").split("mod tests").next().unwrap();
        // Values such as "Auto" become text of their own, so any will do.
        let after = |start: &str| code.split(start).skip(1).filter_map(|s| s.split_once('"')).filter(|(_, rest)| !rest.starts_with(".into")).map(|(name, _)| name).map(str::to_owned).collect::<Vec<_>>();
        let found = [after("=> Some(\""), after("        (\""), crate::xmp::CREDITS.map(|c| c.1.to_owned()).into()].concat();
        assert!(found.len() > 25, "{found:?}");
        for n in found { assert!(own_name(&n).is_some(), "{n}") }
    }
    #[test]
    fn shapes() {
        let of = |w, h| { let f = Facts { size: Some([w, h]), ..Default::default() }; (f.orientation().unwrap(), f.aspect().unwrap()) };
        assert_eq!(of(6000, 4000), ("Landscape", "3:2"));
        assert_eq!(of(2304, 4096), ("Portrait", "16:9"));
        assert_eq!(of(500, 500), ("Square", "1:1"));
        assert_eq!(of(1000, 100), ("Landscape", "Other"));
        assert_eq!(Facts::default().aspect(), None);
    }
}
