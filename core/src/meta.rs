//! Where tags live: inside JPEGs and PNGs, in an `.xmp` sidecar for everything else.
//!
//! PNG follows two public documents:
//! - Portable Network Graphics (PNG) Specification, W3C: 5.2 to 5.6 for the
//!   signature, chunk layout, CRC and order, 11.3.3.4 for `iTXt`.
//!   <https://www.w3.org/TR/png/>
//! - Adobe XMP Specification Part 3, Storage in Files, on PNG: one uncompressed
//!   `iTXt` chunk with the keyword `XML:com.adobe.xmp`.
use crate::entry::{ext_of, is_raw, stamp, Stamp};
use crate::xmp::{self, Change, Tags};
use crate::fsutil;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::{fs, io};

const HEAD: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";

/// RAW uses the common `IMG_1.xmp` form. Other types keep their extension
/// (`art.png.xmp`), so `art.png` and `art.psd` never share one sidecar.
pub fn sidecar(path: &Path) -> PathBuf {
    if is_raw(&ext_of(path)) { return path.with_extension("xmp") }
    let mut s = OsString::from(path.as_os_str());
    s.push(".xmp");
    s.into()
}

/// Which files use each sidecar in a folder. RAW photos of one shot share one.
/// Sidecars that no file uses are left out.
pub fn by_sidecar(dir: &Path) -> HashMap<PathBuf, Vec<PathBuf>> {
    let all: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    let (sides, files): (Vec<_>, Vec<_>) = all.into_iter().partition(|p| ext_of(p) == "xmp");
    // Some disks ignore case, so `A.XMP` can belong to `a.dng`. If so, asking for the other spelling finds it.
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    let exact: HashSet<&PathBuf> = sides.iter().collect();
    let loose: HashMap<String, &PathBuf> = sides.iter().map(|s| (lower(s), s)).collect();
    let mut users: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for p in files {
        let side = sidecar(&p);
        let found = if exact.contains(&side) { Some(side) } else { loose.get(&lower(&side)).filter(|_| side.exists()).map(|s| s.to_path_buf()) };
        if let Some(s) = found.filter(|_| p.is_file()) { users.entry(s).or_default().push(p) }
    }
    users
}

fn is_jpeg(path: &Path) -> bool { matches!(ext_of(path).as_str(), "jpg" | "jpeg") }

struct Jpeg { insert_at: usize, packet: Option<std::ops::Range<usize>> }

/// Walks the header segments up to the image data.
fn jpeg(b: &[u8]) -> Result<Jpeg, String> {
    if !b.starts_with(&[0xFF, 0xD8]) { return Err("not a JPEG file".into()) }
    let mut p = 2;
    let mut found = Jpeg { insert_at: 2, packet: None };
    loop {
        if p + 4 > b.len() || b[p] != 0xFF { return Err("damaged JPEG header".into()) }
        let marker = b[p + 1];
        if marker == 0xFF { p += 1; continue }
        if marker == 0xDA || marker == 0xD9 { return Ok(found) }
        let len = u16::from_be_bytes([b[p + 2], b[p + 3]]) as usize;
        let end = p + 2 + len;
        if len < 2 || end > b.len() { return Err("damaged JPEG header".into()) }
        let body = &b[p + 4..end];
        if marker == 0xE1 && body.starts_with(HEAD) && found.packet.is_none() { found.packet = Some(p..end) }
        if marker == 0xE0 || (marker == 0xE1 && body.starts_with(b"Exif\0")) { found.insert_at = end }
        p = end;
    }
}

fn embedded(b: &[u8]) -> Result<Option<String>, String> {
    let Some(r) = jpeg(b)?.packet else { return Ok(None) };
    String::from_utf8(b[r.start + 4 + HEAD.len()..r.end].to_vec()).map(Some).map_err(|_| "XMP is not UTF-8".into())
}

fn is_png(path: &Path) -> bool { ext_of(path) == "png" }

const PNG_START: &[u8] = b"\x89PNG\r\n\x1a\n";
const PNG_KEYWORD: &[u8] = b"XML:com.adobe.xmp\0";
/// Where the first chunk, `IHDR`, always ends: signature, then 13 bytes of
/// data with a length, a type and a CRC of 4 bytes each.
const PNG_HEADER: usize = 8 + 4 + 4 + 13 + 4;

struct Packet { at: std::ops::Range<usize>, text: String }

/// The text of an `iTXt` chunk, if it is the XMP one.
fn png_xmp(data: &[u8]) -> Result<Option<String>, String> {
    let Some(rest) = data.strip_prefix(PNG_KEYWORD) else { return Ok(None) };
    let [compressed, _, rest @ ..] = rest else { return Err("damaged XMP in this PNG".into()) };
    if *compressed != 0 { return Err("this PNG's XMP is compressed, which its specification doesn't allow".into()) }
    // A language and a translated keyword come before the text. Both are usually empty.
    let text = rest.splitn(3, |b| *b == 0).nth(2).ok_or("damaged XMP in this PNG")?;
    String::from_utf8(text.to_vec()).map(Some).map_err(|_| "XMP is not UTF-8".into())
}

/// Walks the chunks to find the XMP. With `all`, checks every chunk up to the
/// end; without, skips over the pixels and stops as soon as it has the XMP.
fn png(mut r: impl Read + Seek, all: bool) -> Result<Option<Packet>, String> {
    const DAMAGED: &str = "damaged PNG file";
    const LONGEST: u32 = i32::MAX as u32;
    let mut start = [0; 8];
    r.read_exact(&mut start).map_err(|_| "not a PNG file")?;
    if start != PNG_START { return Err("not a PNG file".into()) }
    let (mut at, mut found, mut pixels) = (start.len(), None, false);
    loop {
        let mut head = [0; 8];
        r.read_exact(&mut head).map_err(|_| DAMAGED)?;
        let (len, kind) = (u32::from_be_bytes([head[0], head[1], head[2], head[3]]), &head[4..]);
        let end = at + 12 + len as usize;
        let first = at == start.len();
        if len > LONGEST || first != (kind == b"IHDR") || (first && end != PNG_HEADER) { return Err(DAMAGED.into()) }
        if all || first || kind == b"iTXt" || kind == b"IEND" {
            let mut data = Vec::new();
            r.by_ref().take(len as u64 + 4).read_to_end(&mut data).map_err(|e| e.to_string())?;
            if at + 8 + data.len() != end { return Err(DAMAGED.into()) }
            let crc = data.split_off(len as usize);
            if png_crc(kind, &data).to_be_bytes() != crc[..] { return Err(DAMAGED.into()) }
            if kind == b"iTXt" {
                if let Some(text) = png_xmp(&data)? {
                    if found.is_some() { return Err("this PNG has two XMP blocks".into()) }
                    found = Some(Packet { at: at..end, text });
                    if !all { return Ok(found) }
                }
            }
        } else { r.seek_relative(len as i64 + 4).map_err(|e| e.to_string())? }
        pixels |= kind == b"IDAT";
        if kind == b"IEND" { return if pixels { Ok(found) } else { Err(DAMAGED.into()) } }
        at = end;
    }
}

fn png_crc(kind: &[u8], data: &[u8]) -> u32 {
    let mut crc = crc32fast::Hasher::new();
    crc.update(kind);
    crc.update(data);
    crc.finalize()
}

/// Earlier versions kept PNG tags in a sidecar. Those are what the person last
/// chose, so they come before the file's own until a save moves them inside.
fn read_png(path: &Path) -> Result<Tags, String> {
    let file = BufReader::new(fs::File::open(path).map_err(|e| e.to_string())?);
    let inside = png(file, false).and_then(|p| p.map_or(Ok(Change::default()), |p| xmp::present(&p.text)));
    match sidecar_text(path)? {
        Some(s) => Ok(xmp::present(&s)?.or(inside.unwrap_or_default()).into()),
        None => inside.map(Tags::from),
    }
}

fn write_png(path: &Path, change: &Change, was: Stamps) -> Result<(), Refused> {
    let b = fs::read(path).map_err(|e| e.to_string())?;
    let old = png(Cursor::new(&b), true)?;
    let side = sidecar_text(path)?;
    let older = side.as_deref().map_or(Ok(Change::default()), xmp::present)?;
    let left = side.as_deref().map(xmp::strip).transpose()?;
    let base = old.as_ref().map(|p| p.text.as_str()).or(side.as_deref()).unwrap_or(xmp::EMPTY);
    let new = xmp::edit(base, &change.clone().or(older))?;

    // The keyword, two zeros for "not compressed", then no language and no translated keyword.
    let data = [PNG_KEYWORD, &[0, 0, 0, 0], new.as_bytes()].concat();
    let len = i32::try_from(data.len()).map_err(|_| "this picture's metadata block is full")?;
    let gap = old.map_or(PNG_HEADER..PNG_HEADER, |p| p.at);
    let mut out = Vec::with_capacity(b.len() + data.len() + 12);
    out.extend_from_slice(&b[..PNG_HEADER]);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(b"iTXt");
    out.extend_from_slice(&data);
    out.extend_from_slice(&png_crc(b"iTXt", &data).to_be_bytes());
    out.extend_from_slice(&b[PNG_HEADER..gap.start]);
    out.extend_from_slice(&b[gap.end..]);
    fsutil::replace_unchanged(path, &out, was[0])?;

    // The tags are inside now. Take them out of the sidecar, keep whatever other
    // apps put there, and drop it only if nothing at all is left.
    let (Some(had), Some(left)) = (side, left) else { return Ok(()) };
    let side = sidecar(path);
    let done = if left == xmp::EMPTY { fs::remove_file(&side) } else if left != had { fsutil::replace_unchanged(&side, left.as_bytes(), was[1]) } else { Ok(()) };
    done.map_err(|e| Refused::Other(format!("saved in the picture, but {} still has the old tags: {e}", side.display())))
}

fn sidecar_text(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(sidecar(path)) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn packet(path: &Path, bytes: Option<&[u8]>) -> Result<Option<String>, String> {
    if let Some(b) = bytes {
        if let Some(s) = embedded(b)? { return Ok(Some(s)) }
    }
    sidecar_text(path)
}

/// Title, description, creator and copyright. A file that can't be read has none.
pub fn credits(path: &Path) -> Vec<(&'static str, String)> {
    let inside = if is_jpeg(path) { jpeg_header(path).ok().and_then(|b| embedded(&b).ok().flatten()) }
        else if is_png(path) { fs::File::open(path).ok().and_then(|f| png(BufReader::new(f), false).ok().flatten()).map(|p| p.text) }
        else { None };
    inside.or_else(|| sidecar_text(path).ok().flatten()).and_then(|s| xmp::credits(&s).ok()).unwrap_or_default()
}

/// Enough of a JPEG to hold its header; the whole file when the header is longer.
fn jpeg_header(path: &Path) -> io::Result<Vec<u8>> {
    const HEADER: u64 = 512 * 1024;
    let mut b = Vec::new();
    fs::File::open(path)?.take(HEADER).read_to_end(&mut b)?;
    if jpeg(&b).is_err() { b = fs::read(path)? }
    Ok(b)
}

pub fn read(path: &Path) -> Result<Tags, String> {
    if is_png(path) { return read_png(path) }
    let bytes = if is_jpeg(path) { Some(jpeg_header(path).map_err(|e| e.to_string())?) } else { None };
    packet(path, bytes.as_deref())?.map_or(Ok(Tags::default()), |s| xmp::read(&s))
}

pub fn write(path: &Path, change: &Change) -> Result<(), String> { save(path, change, stamps(path)).map_err(|e| e.to_string()) }

/// How the picture and its sidecar are now. Take these before reading either.
type Stamps = [Option<Stamp>; 2];
fn stamps(path: &Path) -> Stamps { [stamp(path), stamp(&sidecar(path))] }

/// Why tags weren't saved. If another app got there first, it is worth trying again.
enum Refused { Changed, Other(String) }
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(match self { Refused::Changed => "another app just changed this file", Refused::Other(e) => e }) }
}
impl From<String> for Refused { fn from(e: String) -> Self { Refused::Other(e) } }
impl From<&str> for Refused { fn from(e: &str) -> Self { Refused::Other(e.into()) } }
impl From<io::Error> for Refused { fn from(e: io::Error) -> Self { if e.kind() == io::ErrorKind::ResourceBusy { Refused::Changed } else { Refused::Other(e.to_string()) } } }

#[derive(Clone, Debug, PartialEq)]
pub enum Edit { Rating(i8), Label(String), AddKeyword(String), RemoveKeyword(String) }

/// Makes edits in one save and returns all the file's tags. Reads them first, so
/// an edit never undoes another app's, and starts again if one saves meanwhile.
pub fn edit(path: &Path, edits: &[Edit]) -> Result<Tags, String> {
    const TRIES: u32 = 5;
    for n in 1.. {
        let was = stamps(path);
        let mut tags = read(path)?;
        let change = combine(&mut tags, edits);
        if change == Change::default() { return Ok(tags) }
        match save(path, &change, was) {
            Ok(()) => return Ok(tags),
            Err(Refused::Changed) if n < TRIES => std::thread::sleep(std::time::Duration::from_millis(10 * n as u64)),
            Err(e) => return Err(e.to_string()),
        }
    }
    unreachable!()
}

/// Applies the edits to `tags`, and says what that changes in the file.
fn combine(tags: &mut Tags, edits: &[Edit]) -> Change {
    let mut change = Change::default();
    for e in edits {
        match e {
            Edit::Rating(r) => { tags.rating = *r; change.rating = Some(*r) }
            Edit::Label(l) => { tags.label = l.clone(); change.label = Some(l.clone()) }
            Edit::AddKeyword(k) if tags.keywords.contains(k) => {}
            Edit::AddKeyword(k) => { tags.keywords.push(k.clone()); change.keywords = Some(tags.keywords.clone()) }
            Edit::RemoveKeyword(k) => { tags.keywords.retain(|x| x != k); change.keywords = Some(tags.keywords.clone()) }
        }
    }
    change
}

/// Refuses if the file or its sidecar is no longer as it `was`.
fn save(path: &Path, change: &Change, was: Stamps) -> Result<(), Refused> {
    if !path.is_file() { return Err("only files can be tagged".into()) }
    if is_png(path) { return write_png(path, change, was) }
    let bytes = if is_jpeg(path) { Some(fs::read(path).map_err(|e| e.to_string())?) } else { None };
    let old = packet(path, bytes.as_deref())?;
    let new = xmp::edit(old.as_deref().unwrap_or(xmp::EMPTY), change)?;
    let Some(b) = bytes else {
        return Ok(fsutil::replace_unchanged(&sidecar(path), new.as_bytes(), was[1])?);
    };
    let len = 2 + HEAD.len() + new.len();
    if len > u16::MAX as usize { return Err("this photo's metadata block is full".into()) }
    let at = jpeg(&b)?;
    let r = at.packet.unwrap_or(at.insert_at..at.insert_at);
    let mut out = Vec::with_capacity(b.len() + len);
    out.extend_from_slice(&b[..r.start]);
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&(len as u16).to_be_bytes());
    out.extend_from_slice(HEAD);
    out.extend_from_slice(new.as_bytes());
    out.extend_from_slice(&b[r.end..]);
    Ok(fsutil::replace_unchanged(path, &out, was[0])?)
}
