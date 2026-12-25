//! Folders and pictures for the tests. Every picture is made here; none is stored.
#![allow(dead_code)] // each test file uses its own share
use bridgecraft_core::rename::{self, Step};
use bridgecraft_core::xmp::Change;
use std::path::{Path, PathBuf};

/// A temporary folder, removed when the test ends however it ends.
pub struct Scratch { path: PathBuf, _keep: tempfile::TempDir }
impl std::ops::Deref for Scratch { type Target = PathBuf; fn deref(&self) -> &PathBuf { &self.path } }
pub fn scratch() -> Scratch {
    let keep = tempfile::tempdir().unwrap();
    Scratch { path: keep.path().canonicalize().unwrap(), _keep: keep }
}

/// BridgeCraft's own folder in these tests. All of them share it, as windows do.
pub fn home() -> &'static Path { Path::new(concat!(env!("CARGO_TARGET_TMPDIR"), "/home")) }
pub fn apply(steps: &[Step]) -> Result<(), String> { rename::apply(steps, home()) }

/// Header, one comment segment, then stand-in image data.
pub const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xFE, 0, 4, 9, 9, 0xFF, 0xDA, 0, 2, 7, 7, 7, 0xFF, 0xD9];

pub fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let body = [kind, data].concat();
    [&(data.len() as u32).to_be_bytes()[..], &body, &crc32fast::hash(&body).to_be_bytes()].concat()
}
/// A real one-pixel PNG, with a few extra chunks around the pixels.
pub fn png(before: &[u8], after: &[u8]) -> Vec<u8> {
    let pixels = [0x78, 0x9C, 0x63, 0x60, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01];
    [b"\x89PNG\r\n\x1a\n", &chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0])[..], &chunk(b"tEXt", b"Title\0Sea"),
        before, &chunk(b"IDAT", &pixels), after, &chunk(b"IEND", b"")].concat()
}
pub fn xmp_chunk(text: &str) -> Vec<u8> { chunk(b"iTXt", &[b"XML:com.adobe.xmp\0\0\0\0\0", text.as_bytes()].concat()) }
pub fn count(b: &[u8], what: &[u8]) -> usize { b.windows(what.len()).filter(|w| *w == what).count() }
pub fn rate(n: i8) -> Change { Change { rating: Some(n), ..Default::default() } }

/// A little-endian TIFF directory with one entry for each field, as Exif uses.
/// Long values go after the entries. `sub` becomes the Exif directory.
pub fn exif(main: &[(u16, u16, Vec<u8>)], sub: &[(u16, u16, Vec<u8>)]) -> Vec<u8> { exif_with_gps(main, sub, &[]) }

/// The same, with a GPS directory when there is anything to put in it.
pub fn exif_with_gps(main: &[(u16, u16, Vec<u8>)], sub: &[(u16, u16, Vec<u8>)], gps: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
    fn directory(at: usize, fields: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let (mut list, mut rest) = ((fields.len() as u16).to_le_bytes().to_vec(), vec![]);
        let after = at + 2 + fields.len() * 12 + 4;
        for (tag, kind, data) in fields {
            let each = match kind { 2 => 1, 3 => 2, 4 => 4, _ => 8 };
            list.extend([&tag.to_le_bytes()[..], &kind.to_le_bytes(), &((data.len() / each) as u32).to_le_bytes()].concat());
            if data.len() <= 4 { list.extend(data.iter().copied().chain([0; 4]).take(4)) }
            else { list.extend(((after + rest.len()) as u32).to_le_bytes()); rest.extend(data) }
        }
        [list, vec![0; 4], rest].concat()
    }
    let mut main = main.to_vec();
    main.push((0x8769, 4, vec![0; 4]));
    if !gps.is_empty() { main.push((0x8825, 4, vec![0; 4])) }
    let mut at = 8 + directory(8, &main).len();
    let mut rest = vec![];
    for (pointer, fields) in [(0x8769, sub), (0x8825, gps)] {
        let Some(p) = main.iter_mut().find(|f| f.0 == pointer) else { continue };
        p.2 = (at as u32).to_le_bytes().to_vec();
        let d = directory(at, fields);
        at += d.len();
        rest.push(d);
    }
    [b"II*\0\x08\0\0\0".to_vec(), directory(8, &main), rest.concat()].concat()
}
/// The four GPS fields that say where: a letter and three fractions, twice.
pub fn gps(ns: &str, lat: [(i32, i32); 3], ew: &str, lon: [(i32, i32); 3]) -> Vec<(u16, u16, Vec<u8>)> {
    let letter = |s: &str| [s.as_bytes(), b"\0"].concat();
    let three = |p: [(i32, i32); 3]| p.map(|(a, b)| ratio(a, b)).concat();
    vec![(1, 2, letter(ns)), (2, 5, three(lat)), (3, 2, letter(ew)), (4, 5, three(lon))]
}
pub fn jpeg_with_exif(exif: &[u8]) -> Vec<u8> { [&[0xFF, 0xD8][..], &segment(0xE1, &[b"Exif\0\0", exif].concat()), &[0xFF, 0xDA, 0, 2, 7, 0xFF, 0xD9]].concat() }
pub fn ratio(a: i32, b: i32) -> Vec<u8> { [a.to_le_bytes(), b.to_le_bytes()].concat() }
pub fn segment(marker: u8, body: &[u8]) -> Vec<u8> { [&[0xFF, marker][..], &(body.len() as u16 + 2).to_be_bytes(), body].concat() }

/// Runs an ignored test in a process of its own: some mistakes would end this one,
/// and others would never end. Says how it went wrong, if it did.
pub fn alone(test: &str, limit: std::time::Duration) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let start = std::time::Instant::now();
    let mut child = Command::new(std::env::current_exe().unwrap()).args(["--exact", test, "--ignored", "--test-threads=1"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    loop {
        if let Some(s) = child.try_wait().unwrap() { return if s.success() { Ok(()) } else { Err(s.to_string()) } }
        if start.elapsed() > limit { child.kill().unwrap(); child.wait().unwrap(); return Err("took too long".into()) }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
