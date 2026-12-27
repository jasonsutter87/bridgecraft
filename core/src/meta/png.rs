//! The XMP chunk in a PNG. Works on bytes and touches no files.
//!
//! Two public documents:
//! - Portable Network Graphics (PNG) Specification, W3C: 5.2 to 5.6 for the
//!   signature, chunk layout, CRC and order, 11.3.3.4 for `iTXt`.
//!   <https://www.w3.org/TR/png/>
//! - Adobe XMP Specification Part 3, Storage in Files, on PNG: one uncompressed
//!   `iTXt` chunk with the keyword `XML:com.adobe.xmp`.
use crate::words::t;
use crate::xmp::MOST_BYTES;
use std::io::{Read, Seek};

pub const START: &[u8] = b"\x89PNG\r\n\x1a\n";
const KEYWORD: &[u8] = b"XML:com.adobe.xmp\0";
/// Where the first chunk, `IHDR`, always ends: signature, then 13 bytes of
/// data with a length, a type and a CRC of 4 bytes each.
const HEADER: usize = 8 + 4 + 4 + 13 + 4;

pub struct Packet { at: std::ops::Range<usize>, pub text: String }

/// The text of an `iTXt` chunk, if it is the XMP one.
fn xmp_text(data: &[u8]) -> Result<Option<String>, String> {
    let Some(rest) = data.strip_prefix(KEYWORD) else { return Ok(None) };
    let [compressed, _, rest @ ..] = rest else { return Err(t("damaged XMP in this PNG").into()) };
    if *compressed != 0 { return Err(t("this PNG's XMP is compressed, which its specification doesn't allow").into()) }
    // A language and a translated keyword come before the text. Both are usually empty.
    let text = rest.splitn(3, |b| *b == 0).nth(2).ok_or(t("damaged XMP in this PNG"))?;
    String::from_utf8(text.to_vec()).map(Some).map_err(|_| t("XMP is not UTF-8").into())
}

/// Walks the chunks to find the XMP. With `all`, checks every chunk up to the
/// end; without, skips over the pixels and stops as soon as it has the XMP.
pub fn find(mut r: impl Read + Seek, all: bool) -> Result<Option<Packet>, String> {
    fn damaged() -> &'static str { t("damaged PNG file") }
    const LONGEST: u32 = i32::MAX as u32;
    let mut start = [0; 8];
    r.read_exact(&mut start).map_err(|_| t("not a PNG file"))?;
    if start != START { return Err(t("not a PNG file").into()) }
    let (mut at, mut found, mut pixels) = (start.len(), None, false);
    loop {
        let mut head = [0; 8];
        r.read_exact(&mut head).map_err(|_| damaged())?;
        let (len, kind) = (u32::from_be_bytes([head[0], head[1], head[2], head[3]]), &head[4..]);
        let end = at + 12 + len as usize;
        let first = at == start.len();
        let end_mark = kind == b"IEND";
        if (end_mark && len > 0) || len > LONGEST || first != (kind == b"IHDR") || (first && end != HEADER) { return Err(damaged().into()) }
        if !all && kind == b"iTXt" && len as usize > MOST_BYTES + 1024 {
            // Too much to read just to look. It only matters if it is the XMP.
            let mut name = [0; KEYWORD.len()];
            r.read_exact(&mut name).map_err(|_| damaged())?;
            if name == KEYWORD { return Err(t("its XMP has too many bytes to read safely").into()) }
            r.seek_relative(len as i64 - name.len() as i64 + 4).map_err(|e| e.to_string())?;
        } else if all || first || kind == b"iTXt" || end_mark {
            let mut data = Vec::new();
            r.by_ref().take(len as u64 + 4).read_to_end(&mut data).map_err(|e| e.to_string())?;
            if at + 8 + data.len() != end { return Err(damaged().into()) }
            let crc = data.split_off(len as usize);
            if crc_of(kind, &data).to_be_bytes() != crc[..] { return Err(damaged().into()) }
            if kind == b"iTXt" {
                if let Some(text) = xmp_text(&data)? {
                    if found.is_some() { return Err(t("this PNG has two XMP blocks").into()) }
                    found = Some(Packet { at: at..end, text });
                    if !all { return Ok(found) }
                }
            }
        } else { r.seek_relative(len as i64 + 4).map_err(|e| e.to_string())? }
        pixels |= kind == b"IDAT";
        if end_mark { return if pixels { Ok(found) } else { Err(damaged().into()) } }
        at = end;
    }
}

fn crc_of(kind: &[u8], data: &[u8]) -> u32 {
    let mut crc = crc32fast::Hasher::new();
    crc.update(kind);
    crc.update(data);
    crc.finalize()
}

/// The same picture with this XMP right after its header, in place of the `old` one.
pub fn with_xmp(b: &[u8], old: Option<Packet>, text: &str) -> Result<Vec<u8>, String> {
    // The keyword, two zeros for "not compressed", then no language and no translated keyword.
    let data = [KEYWORD, &[0, 0, 0, 0], text.as_bytes()].concat();
    let len = i32::try_from(data.len()).map_err(|_| t("this picture's metadata block is full"))?;
    let gap = old.map_or(HEADER..HEADER, |p| p.at);
    let crc = crc_of(b"iTXt", &data);
    Ok([&b[..HEADER], &len.to_be_bytes(), b"iTXt", &data, &crc.to_be_bytes(), &b[HEADER..gap.start], &b[gap.end..]].concat())
}

/// Where the data of the EXIF chunk is. Only for a file that `find` went through.
pub fn exif(b: &[u8]) -> Option<std::ops::Range<usize>> {
    let mut at = START.len();
    loop {
        let head = b.get(at..at + 8)?;
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if &head[4..] == b"eXIf" { return Some(at + 8..at + 8 + len).filter(|r| r.end <= b.len()) }
        at += 12 + len;
    }
}

/// The same picture with this EXIF right after its header, in place of what it had.
pub fn with_exif(b: &[u8], block: &[u8]) -> Result<Vec<u8>, String> {
    let len = i32::try_from(block.len()).map_err(|_| t("this picture's metadata block is full"))?;
    let gap = exif(b).map_or(HEADER..HEADER, |r| r.start - 8..r.end + 4);
    Ok([&b[..HEADER], &len.to_be_bytes(), b"eXIf", block, &crc_of(b"eXIf", block).to_be_bytes(), &b[HEADER..gap.start], &b[gap.end..]].concat())
}
