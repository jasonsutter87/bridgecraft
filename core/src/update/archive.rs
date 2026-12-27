//! Unpacks a package. It was checked before, so this is a second fence: a mistake in
//! making one can't write outside its folder either. It knows only what
//! `packaging/release.py` puts in: plain files and folders, with plain names.
use crate::words::t;
use crate::tr;
use flate2::read::GzDecoder;
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const BLOCK: usize = 512;
const MOST_FILES: usize = 200;
const MOST_BYTES: u64 = 800 * 1024 * 1024;

fn odd(what: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, tr!("the package is damaged: {why}", why = what)) }

/// Into a folder that is empty. `belongs` says which files may be in there.
pub fn unpack(package: &[u8], into: &Path, belongs: impl Fn(&Path) -> bool) -> io::Result<()> {
    let mut tar = GzDecoder::new(package).take(MOST_BYTES);
    for _ in 0..MOST_FILES {
        let mut head = [0; BLOCK];
        tar.read_exact(&mut head).map_err(|_| odd(t("it ends too soon")))?;
        if head == [0; BLOCK] { return Ok(()) }
        let Entry { path, size, folder, program } = Entry::read(&head)?;
        if !folder && !belongs(&path) { return Err(odd(t("it has a file that doesn't belong there"))) }
        let to = into.join(&path);
        if folder { fs::create_dir_all(&to)?; continue }
        if let Some(d) = to.parent() { fs::create_dir_all(d)? }
        let mut new = OpenOptions::new();
        new.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut new, if program { 0o755 } else { 0o644 });
        let _ = program;
        let mut f = new.open(&to)?;
        if io::copy(&mut (&mut tar).take(size), &mut f)? != size { return Err(odd(t("it ends too soon"))) }
        f.sync_all()?;
        let rest = (BLOCK as u64 - size % BLOCK as u64) % BLOCK as u64;
        io::copy(&mut (&mut tar).take(rest), &mut io::sink())?;
    }
    Err(odd(t("it has too many files")))
}

struct Entry { path: PathBuf, size: u64, folder: bool, program: bool }
impl Entry {
    fn read(head: &[u8; BLOCK]) -> io::Result<Entry> {
        const SUM: std::ops::Range<usize> = 148..156;
        let sum: u64 = head.iter().enumerate().map(|(i, b)| if SUM.contains(&i) { b' ' } else { *b } as u64).sum();
        if octal(&head[SUM])? != sum { return Err(odd(t("a file's name is wrong"))) }
        let folder = match head[156] { b'0' => false, b'5' => true, _ => return Err(odd(t("it has a link or something else that isn't a file"))) };
        let (start, name) = (text(&head[345..500])?, text(&head[..100])?);
        let path = if start.is_empty() { name.into() } else { format!("{start}/{name}") };
        let path = if folder { path.trim_end_matches('/') } else { &path };
        if !path.split('/').all(is_plain) { return Err(odd(t("a file has an odd name"))) }
        Ok(Entry { path: path.into(), size: octal(&head[124..136])?, folder, program: octal(&head[100..108])? & 0o100 != 0 })
    }
}

/// Windows opens a device for these, whatever comes after the dot.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().to_ascii_lowercase();
    ["con", "prn", "aux", "nul"].contains(&&*stem) || stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt"))
}
fn is_plain(name: &str) -> bool { !name.is_empty() && !name.starts_with(['.', '-']) && !is_device(name) && !name.ends_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) }
fn text(b: &[u8]) -> io::Result<&str> { std::str::from_utf8(b.split(|b| *b == 0).next().unwrap_or_default()).map_err(|_| odd(t("a file has an odd name"))) }
fn octal(b: &[u8]) -> io::Result<u64> { u64::from_str_radix(text(b)?.trim(), 8).map_err(|_| odd(t("a number is wrong"))) }
