//! The XMP block in a JPEG's header. Works on bytes and touches no files.
use crate::words::t;

const HEAD: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";

const EXIF: &[u8] = b"Exif\0\0";

struct Jpeg { insert_at: usize, packet: Option<std::ops::Range<usize>>, exif: Option<std::ops::Range<usize>>, after_jfif: usize }

/// Walks the header segments up to the image data.
fn walk(b: &[u8]) -> Result<Jpeg, String> {
    if !b.starts_with(&[0xFF, 0xD8]) { return Err(t("not a JPEG file").into()) }
    let mut p = 2;
    let mut found = Jpeg { insert_at: 2, packet: None, exif: None, after_jfif: 2 };
    loop {
        if p + 4 > b.len() || b[p] != 0xFF { return Err(t("damaged JPEG header").into()) }
        let marker = b[p + 1];
        if marker == 0xFF { p += 1; continue }
        if marker == 0xDA || marker == 0xD9 { return Ok(found) }
        let len = u16::from_be_bytes([b[p + 2], b[p + 3]]) as usize;
        let end = p + 2 + len;
        if len < 2 || end > b.len() { return Err(t("damaged JPEG header").into()) }
        let body = &b[p + 4..end];
        if marker == 0xE1 && body.starts_with(HEAD) && found.packet.is_none() { found.packet = Some(p..end) }
        if marker == 0xE1 && body.starts_with(EXIF) && found.exif.is_none() { found.exif = Some(p..end) }
        if marker == 0xE0 && p == 2 { found.after_jfif = end }
        if marker == 0xE0 || (marker == 0xE1 && body.starts_with(b"Exif\0")) { found.insert_at = end }
        p = end;
    }
}

/// The XMP in the header, if there is any.
pub fn xmp(b: &[u8]) -> Result<Option<String>, String> {
    let Some(r) = walk(b)?.packet else { return Ok(None) };
    String::from_utf8(b[r.start + 4 + HEAD.len()..r.end].to_vec()).map(Some).map_err(|_| t("XMP is not UTF-8").into())
}

/// The same picture with this XMP in place of what it had.
pub fn with_xmp(b: &[u8], text: &str) -> Result<Vec<u8>, String> {
    let len = 2 + HEAD.len() + text.len();
    let Ok(size) = u16::try_from(len) else { return Err(t("this photo's metadata block is full").into()) };
    let at = walk(b)?;
    let gap = at.packet.unwrap_or(at.insert_at..at.insert_at);
    Ok([&b[..gap.start], &[0xFF, 0xE1], &size.to_be_bytes(), HEAD, text.as_bytes(), &b[gap.end..]].concat())
}

/// The EXIF in the header, without the name in front of it.
pub fn exif(b: &[u8]) -> Result<Option<&[u8]>, String> { Ok(walk(b)?.exif.map(|r| &b[r.start + 4 + EXIF.len()..r.end])) }

/// The same picture with this EXIF in place of what it had.
pub fn with_exif(b: &[u8], block: &[u8]) -> Result<Vec<u8>, String> {
    let Ok(size) = u16::try_from(2 + EXIF.len() + block.len()) else { return Err(t("this photo's metadata block is full").into()) };
    let at = walk(b)?;
    let gap = at.exif.unwrap_or(at.after_jfif..at.after_jfif);
    Ok([&b[..gap.start], &[0xFF, 0xE1], &size.to_be_bytes(), EXIF, block, &b[gap.end..]].concat())
}
