//! The model's files: fetched once, from a release of ours, after the person said yes. A download
//! that was cut off goes on where it was. A file is only used if it is the very one we made.
use crate::lang::t;
use crate::tr;
use crate::text::size_words;
use bridgecraft_core::{files, fsutil};
use bridgecraft_sight::ModelFile;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;

const FROM: &str = "https://github.com/jasonsutter87/bridgecraft/releases/download/photo-search-1/";
/// What stays free on the disk.
const KEEP_FREE: u64 = 500 << 20;
/// How often it goes on by itself after it was cut off, if something came each time.
const TRIES: usize = 30;

/// Gets a file from an address, without its first bytes, and hands it over in pieces. Tests bring their own.
pub type Fetch = Arc<dyn Fn(&str, u64, &mut dyn FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> + Send + Sync>;

pub fn size(all: &[ModelFile]) -> u64 { all.iter().map(|f| f.len).sum() }
fn len(file: &Path) -> u64 { fs::metadata(file).map_or(0, |m| m.len()) }
fn part(folder: &Path, f: &ModelFile) -> PathBuf { folder.join(format!("{}.part", f.name)) }

/// Whether all are there, going by their size. What is in them is checked when they are opened.
pub fn is_here(folder: &Path, all: &[ModelFile]) -> bool { all.iter().all(|f| len(&folder.join(f.name)) == f.len) }
/// The unfinished one goes first, so that a download that ends right now can't bring the finished one back.
pub fn remove(folder: &Path, all: &[ModelFile]) {
    for f in all { for p in [part(folder, f), folder.join(f.name)] { let _ = fsutil::remove_if_there(&p); } }
}

/// Deletes those that aren't the very ones we made, and says whether there were any.
pub fn remove_wrong(folder: &Path, all: &[ModelFile]) -> bool {
    let wrong: Vec<PathBuf> = all.iter().map(|f| (folder.join(f.name), f)).filter(|(p, f)| File::open(p).is_ok_and(|file| f.is_in(&file).is_ok_and(|is| !is))).map(|w| w.0).collect();
    for p in &wrong { let _ = fsutil::remove_if_there(p); }
    !wrong.is_empty()
}

/// Fetches what isn't here yet. `told` hears how many bytes there are by then. `Ok(false)` if it was stopped.
pub fn fetch(folder: &Path, all: &[ModelFile], fetch: &Fetch, stop: &AtomicBool, told: &dyn Fn(u64)) -> Result<bool, String> {
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    fsutil::close_to_others(folder);
    let have = |f: &ModelFile| if len(&folder.join(f.name)) == f.len { f.len } else { len(&part(folder, f)).min(f.len) };
    let left = size(all) - all.iter().map(have).sum::<u64>();
    if files::room(folder).is_some_and(|r| r < left + KEEP_FREE) { return Err(tr!("there isn't enough room. It needs {size}", size = size_words(left + KEEP_FREE))) }
    let mut before = 0;
    for f in all {
        if len(&folder.join(f.name)) != f.len && !one(folder, f, fetch, stop, &|n| told(before + n))? { return Ok(false) }
        before += f.len;
        told(before);
    }
    Ok(true)
}

fn one(folder: &Path, f: &ModelFile, fetch: &Fetch, stop: &AtomicBool, told: &dyn Fn(u64)) -> Result<bool, String> {
    let at = part(folder, f);
    // Not only for appending, because Windows then doesn't let us make it shorter.
    let mut file = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&at).map_err(|e| e.to_string())?;
    if file.try_lock().is_err() { return Err(t("another window is doing that now").into()) }
    let mut have = file.metadata().map_err(|e| e.to_string())?.len();
    if have > f.len { have = 0; file.set_len(0).map_err(|e| e.to_string())? }
    file.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    let mut tries = 0;
    while have < f.len {
        if stop.load(SeqCst) { return Ok(false) }
        let before = have;
        let went = fetch(&format!("{FROM}{}", f.name), have, &mut |piece| {
            if stop.load(SeqCst) { return Err(String::new()) }
            if have + piece.len() as u64 > f.len { return Err(damaged()) }
            file.write_all(piece).map_err(|e| e.to_string())?;
            have += piece.len() as u64;
            told(have);
            Ok(())
        });
        if stop.load(SeqCst) { return Ok(false) }
        tries += 1;
        match went {
            Err(why) if have == before || tries >= TRIES => { if why == damaged() { let _ = file.set_len(0); } return Err(why) }
            Ok(()) if have == before => return Err(damaged()),
            _ => {}
        }
    }
    finish(file, &at, &folder.join(f.name), f)?;
    Ok(true)
}

/// Gives a file its name once it is known to be the right one.
fn finish(mut file: File, at: &Path, to: &Path, f: &ModelFile) -> Result<(), String> {
    file.sync_all().and_then(|()| file.seek(SeekFrom::Start(0))).map_err(|e| e.to_string())?;
    // Through the same handle: Windows lets no other one read while it is locked.
    if !f.is_in(&file).map_err(|e| e.to_string())? { let _ = file.set_len(0); return Err(damaged()) }
    // Closed first, because Windows may not rename an open file.
    drop(file);
    fs::rename(at, to).map_err(|e| e.to_string())
}
pub fn damaged() -> String { t("the download was damaged. Try again").into() }
