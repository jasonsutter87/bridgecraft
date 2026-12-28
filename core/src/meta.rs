//! Where tags live: inside JPEGs and PNGs, in an `.xmp` sidecar for everything else.
mod jpeg;
pub(crate) mod png;
pub mod turn;

use crate::words::t;
use crate::tr;
use crate::entry::{ext_of, shares_sidecar, stamp, Stamp};
use crate::geo::Spot;
use crate::xmp::{self, Change, Tags};
use crate::{background, disk as fs, files, fsutil};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::io;

/// Most RAW uses the common `IMG_1.xmp` form. Other types keep their extension
/// (`art.png.xmp`), so `art.png` and `art.psd` never share one sidecar.
pub fn sidecar(path: &Path) -> PathBuf {
    if shares_sidecar(&ext_of(path)) { return path.with_extension("xmp") }
    let mut s = OsString::from(path.as_os_str());
    s.push(".xmp");
    s.into()
}

/// Which files use each sidecar in a folder. RAW photos of one shot share one.
/// Sidecars that no file uses are left out.
pub fn by_sidecar(dir: &Path) -> HashMap<PathBuf, Vec<PathBuf>> { by_sidecar_of(&all_in(dir)) }

pub fn all_in(dir: &Path) -> Vec<PathBuf> { fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect() }

/// The same for a folder that was read already.
pub fn by_sidecar_of(all: &[PathBuf]) -> HashMap<PathBuf, Vec<PathBuf>> {
    let (sides, files): (Vec<_>, Vec<_>) = all.iter().partition(|p| ext_of(p) == "xmp");
    // Some disks ignore case, so `A.XMP` can belong to `a.dng`. If so, asking for the other spelling finds it.
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    let exact: HashSet<&PathBuf> = sides.iter().copied().collect();
    let loose: HashMap<String, &PathBuf> = sides.iter().map(|s| (lower(s), *s)).collect();
    let mut users: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for p in files {
        let side = sidecar(p);
        let found = if exact.contains(&side) { Some(side) } else { loose.get(&lower(&side)).filter(|_| fs::there_is(&side)).map(|s| s.to_path_buf()) };
        if let Some(s) = found.filter(|_| fs::is_file(p)) { users.entry(s).or_default().push(p.clone()) }
    }
    users
}

pub(crate) use png::{with_exif as png_with_exif, START as PNG_START};

fn is_jpeg(path: &Path) -> bool { matches!(ext_of(path).as_str(), "jpg" | "jpeg") }

fn is_png(path: &Path) -> bool { ext_of(path) == "png" }

/// Earlier versions kept PNG tags in a sidecar. Those are what the person last
/// chose, so they come before the file's own until a save moves them inside.
fn read_png(path: &Path) -> Result<Tags, String> {
    let file = BufReader::new(files::open(path).map_err(|e| e.to_string())?);
    let inside = png::find(file, false).and_then(|p| p.map_or(Ok(Change::default()), |p| xmp::present(&p.text)));
    match sidecar_text(path)? {
        Some(s) => Ok(xmp::present(&s)?.or(inside.unwrap_or_default()).into()),
        None => inside.map(Tags::from),
    }
}

fn write_png(path: &Path, change: &Change, was: Stamps) -> Result<(), Refused> {
    let b = files::read(path, files::LARGEST).map_err(|e| e.to_string())?;
    let old = png::find(Cursor::new(&b), true)?;
    let side = sidecar_text(path)?;
    let older = side.as_deref().map_or(Ok(Change::default()), xmp::present)?;
    let left = side.as_deref().map(xmp::strip).transpose()?;
    let base = old.as_ref().map(|p| p.text.as_str()).or(side.as_deref()).unwrap_or(xmp::EMPTY);
    let new = xmp::edit(base, &change.clone().or(older))?;
    let out = png::with_xmp(&b, old, &new)?;
    fsutil::replace_unchanged(path, &out, was[0])?;

    // The tags are inside now. Take them out of the sidecar, keep whatever other
    // apps put there, and drop it only if nothing at all is left.
    let (Some(had), Some(left)) = (side, left) else { return Ok(()) };
    let side = sidecar(path);
    let done = if left == xmp::EMPTY && stamp(&side) == was[1] { fs::remove_file(&side) }
        else if left != had { fsutil::replace_unchanged(&side, left.as_bytes(), was[1]) }
        else { Ok(()) };
    done.map_err(|e| Refused::Other(tr!("saved in the picture, but {name} still has the old tags: {why}", name = fsutil::name_of(&side), why = e)))
}

fn sidecar_text(path: &Path) -> Result<Option<String>, String> {
    match files::text(&sidecar(path), xmp::MOST_BYTES as u64) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(tr!("its .xmp file can't be used: {why}", why = e)),
    }
}

fn packet(path: &Path, bytes: Option<&[u8]>) -> Result<Option<String>, String> {
    if let Some(b) = bytes {
        if let Some(s) = jpeg::xmp(b)? { return Ok(Some(s)) }
    }
    sidecar_text(path)
}

/// Title, description, creator and copyright. A file that can't be read has none.
pub fn credits(path: &Path) -> Vec<(&'static str, String)> { credits_and_spot(path, false).0 }

/// The same, and where the picture was taken if that is asked for. What the file
/// itself says comes before its sidecar.
pub(crate) fn credits_and_spot(path: &Path, ask: bool) -> (Vec<(&'static str, String)>, Option<Spot>) {
    let inside = if is_jpeg(path) { jpeg_header(path).ok().and_then(|b| jpeg::xmp(&b).ok().flatten()) }
        else if is_png(path) { files::open(path).ok().and_then(|f| png::find(BufReader::new(f), false).ok().flatten()).map(|p| p.text) }
        else { None };
    let mut spot = inside.as_deref().filter(|_| ask).and_then(xmp::spot);
    let side = if inside.is_none() || (ask && spot.is_none()) { sidecar_text(path).ok().flatten() } else { None };
    spot = spot.or_else(|| side.as_deref().filter(|_| ask).and_then(xmp::spot));
    (inside.or(side).and_then(|s| xmp::credits(&s).ok()).unwrap_or_default(), spot)
}

/// Enough of a JPEG to hold its header. Most are short; none is over the second limit.
fn jpeg_header(path: &Path) -> io::Result<Vec<u8>> {
    const HEADER: u64 = 512 * 1024;
    const LONGEST: u64 = 32 * 1024 * 1024;
    let (mut f, mut b) = (files::open(path)?, Vec::new());
    f.by_ref().take(HEADER).read_to_end(&mut b)?;
    if jpeg::xmp(&b).is_err() { f.take(LONGEST - HEADER).read_to_end(&mut b)?; }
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
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(match self { Refused::Changed => t("another app just changed this file"), Refused::Other(e) => e }) }
}
impl From<String> for Refused { fn from(e: String) -> Self { Refused::Other(e) } }
impl From<&str> for Refused { fn from(e: &str) -> Self { Refused::Other(e.into()) } }
impl From<io::Error> for Refused { fn from(e: io::Error) -> Self { if e.kind() == io::ErrorKind::ResourceBusy { Refused::Changed } else { Refused::Other(e.to_string()) } } }

#[derive(Clone, Debug, PartialEq)]
pub enum Edit { Rating(i8), Label(String), AddKeyword(String), RemoveKeyword(String) }

/// Makes edits in one save and returns all the file's tags. Reads them first, so
/// an edit never undoes another app's, and starts again if one saves meanwhile.
pub fn edit(path: &Path, edits: &[Edit]) -> Result<Tags, String> { edit_from(path, edits).map(|(_, new)| new) }

/// The same, with the tags as they were just before.
pub fn edit_from(path: &Path, edits: &[Edit]) -> Result<(Tags, Tags), String> { fsutil::twice(|| edit_now(path, edits)) }

fn edit_now(path: &Path, edits: &[Edit]) -> Result<(Tags, Tags), String> {
    const TRIES: u32 = 5;
    here(path)?;
    for n in 1.. {
        let was = stamps(path);
        let old = read(path)?;
        let mut tags = old.clone();
        let change = combine(&mut tags, edits);
        if change == Change::default() { return Ok((old, tags)) }
        match save(path, &change, was) {
            Ok(()) => return Ok((old, tags)),
            Err(Refused::Changed) if n < TRIES => background::pause(std::time::Duration::from_millis(10 * n as u64)),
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

/// Nothing is saved for a file that is online only, not even beside it: it may
/// have tags already, and those would be lost.
fn here(path: &Path) -> Result<(), String> {
    if files::is_online_only(path) { return Err(files::online_only().into()) }
    if files::is_online_only(&sidecar(path)) { return Err(t("its .xmp file is online only, so it has to be downloaded first").into()) }
    Ok(())
}

/// Refuses if the file or its sidecar is no longer as it `was`.
fn save(path: &Path, change: &Change, was: Stamps) -> Result<(), Refused> {
    here(path)?;
    if !fs::is_file(path) { return Err(t("only files can be tagged").into()) }
    if is_png(path) { return write_png(path, change, was) }
    let bytes = if is_jpeg(path) { Some(files::read(path, files::LARGEST).map_err(|e| e.to_string())?) } else { None };
    let old = packet(path, bytes.as_deref())?;
    let new = xmp::edit(old.as_deref().unwrap_or(xmp::EMPTY), change)?;
    let Some(b) = bytes else {
        return Ok(fsutil::replace_unchanged(&sidecar(path), new.as_bytes(), was[1])?);
    };
    Ok(fsutil::replace_unchanged(path, &jpeg::with_xmp(&b, &new)?, was[0])?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_damaged_photo_is_not_read_to_its_end() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.jpg");
        fs::write(&p, [0xFF, 0xD8, 0, 0]).unwrap();
        fs::File::options().write(true).open(&p).unwrap().set_len(64 * 1024 * 1024).unwrap();
        assert!(jpeg_header(&p).unwrap().len() <= 32 * 1024 * 1024);
        assert!(read(&p).unwrap_err().contains("damaged"));
    }
}
