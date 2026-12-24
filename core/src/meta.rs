//! Where tags live: inside JPEGs, in an `.xmp` sidecar for everything else.
use crate::entry::{ext_of, is_raw};
use crate::xmp::{self, Change, Tags};
use crate::fsutil;
use std::ffi::OsString;
use std::io::Read;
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

/// Enough of a JPEG to hold its header; the whole file when the header is longer.
fn jpeg_header(path: &Path) -> io::Result<Vec<u8>> {
    const HEADER: u64 = 512 * 1024;
    let mut b = Vec::new();
    fs::File::open(path)?.take(HEADER).read_to_end(&mut b)?;
    if jpeg(&b).is_err() { b = fs::read(path)? }
    Ok(b)
}

pub fn read(path: &Path) -> Result<Tags, String> {
    let bytes = if is_jpeg(path) { Some(jpeg_header(path).map_err(|e| e.to_string())?) } else { None };
    packet(path, bytes.as_deref())?.map_or(Ok(Tags::default()), |s| xmp::read(&s))
}

pub fn write(path: &Path, change: &Change) -> Result<(), String> {
    if !path.is_file() { return Err("only files can be tagged".into()) }
    let bytes = if is_jpeg(path) { Some(fs::read(path).map_err(|e| e.to_string())?) } else { None };
    let old = packet(path, bytes.as_deref())?;
    let new = xmp::edit(old.as_deref().unwrap_or(xmp::EMPTY), change)?;
    let Some(b) = bytes else {
        return fsutil::replace(&sidecar(path), new.as_bytes()).map_err(|e| e.to_string());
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
    fsutil::replace(path, &out).map_err(|e| e.to_string())
}
