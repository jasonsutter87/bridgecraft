//! Reads the catalogs of other photo apps: which stars, labels and keywords a photo has there.
//! A catalog is only ever read. The words for what goes wrong are the app's.
mod capture_one;
mod darktable;
mod digikam;
pub mod places;
pub mod plan;
mod sql;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// More than anyone has. A catalog with more is refused, so that a strange file can't fill the memory.
pub const MOST_PHOTOS: usize = 2_000_000;
const MOST_FOLDERS: usize = 500_000;
const MOST_WORDS: usize = 500_000;
/// For all photos together.
const MOST_LINKS: usize = 20_000_000;
/// For one photo.
const MOST_KEYWORDS: usize = 1000;
/// In letters. Each keyword is written to every photo that has it, so a long one would fill the disk.
const LONGEST_WORD: usize = 200;
/// More albums than this stay behind.
const MOST_ALBUMS: usize = 10_000;
/// More different labels aren't counted.
const MOST_LABELS: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App { Digikam, Darktable, CaptureOne }
impl App {
    pub fn name(self) -> &'static str { match self { App::Digikam => "digiKam", App::Darktable => "darktable", App::CaptureOne => "Capture One" } }
}

/// The files that are a catalog.
const DIGIKAM: &str = "digikam4.db";
const DARKTABLE: &str = "library.db";
/// Capture One's are named by the person, and end in this. A session is another kind, which nobody has checked.
const CAPTURE_ONE: &str = "cocatalogdb";
const SESSION: &str = "cosessiondb";

/// Why a catalog isn't used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    Missing,
    /// A file, but of none of the apps.
    Unknown,
    /// The app has it open, or didn't close it well. What isn't in the file yet would be missing.
    InUse,
    /// Its layout is one that nobody has checked.
    Version(App, i64),
    /// Of Capture One, and not a catalog.
    Session,
    TooLarge,
    Stopped,
    Damaged(String),
}
impl From<rusqlite::Error> for Refused {
    fn from(e: rusqlite::Error) -> Refused {
        match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::OperationInterrupted) => Refused::Stopped,
            Some(rusqlite::ErrorCode::NotADatabase) => Refused::Unknown,
            Some(rusqlite::ErrorCode::TooBig | rusqlite::ErrorCode::OutOfMemory) => Refused::TooLarge,
            _ => Refused::Damaged(e.to_string()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub path: PathBuf,
    /// The path begins at the top of some drive, and the catalog doesn't say which.
    pub on_some_drive: bool,
    /// The app keeps these photos itself, in the folder of its catalog.
    pub in_catalog: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Photo {
    /// An index into the folders.
    pub folder: u32,
    pub name: String,
    /// 1 to 5 stars, -1 for a rejected one, or 0.
    pub rating: i8,
    /// As BridgeCraft calls it.
    pub label: Option<&'static str>,
    /// Indexes into the words.
    pub keywords: Vec<u32>,
}

impl Photo {
    fn give(&mut self, word: u32) { if self.keywords.len() < MOST_KEYWORDS && !self.keywords.contains(&word) { self.keywords.push(word) } }
}

fn is_word(text: &str) -> bool { !text.is_empty() && text.chars().nth(LONGEST_WORD).is_none() }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Album {
    pub name: String,
    /// Indexes into the photos, each once.
    pub photos: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub app: App,
    pub folders: Vec<Folder>,
    pub words: Vec<String>,
    /// Those that have something there, or are in an album.
    pub photos: Vec<Photo>,
    /// Those with photos in them. Of Capture One only, no other has any.
    pub albums: Vec<Album>,
    /// It may have albums, but not where we look.
    pub no_albums: bool,
    /// Labels that BridgeCraft doesn't have, and how many photos have each.
    pub other_labels: Vec<(String, usize)>,
    /// Edits of a photo that is there already. Only the first counts.
    pub versions: usize,
    /// darktable has its keywords in a second file, and that isn't there.
    pub no_words: bool,
}
impl Catalog {
    fn new(app: App) -> Catalog { Catalog { app, folders: vec![], words: vec![], photos: vec![], albums: vec![], no_albums: false, other_labels: vec![], versions: 0, no_words: false } }
    fn count_other(&mut self, label: &str) {
        let full = self.other_labels.len() >= MOST_LABELS;
        match self.other_labels.iter_mut().find(|l| l.0 == label) { Some(l) => l.1 += 1, None if !full => self.other_labels.push((label.into(), 1)), None => {} }
    }
    /// Lets go of the photos that nothing is known about.
    fn tidy(&mut self) {
        let mut keep: Vec<bool> = self.photos.iter().map(Photo::has_something).collect();
        for &p in self.albums.iter().flat_map(|a| &a.photos) { keep[p as usize] = true }
        let mut now = 0;
        let place: Vec<u32> = keep.iter().map(|k| { now += *k as u32; now.saturating_sub(1) }).collect();
        for p in self.albums.iter_mut().flat_map(|a| &mut a.photos) { *p = place[*p as usize] }
        let mut kept = keep.into_iter();
        self.photos.retain(|_| kept.next() == Some(true));
    }
}

/// Reads a catalog, given its file or the folder it is in. Ends early when told to `stop`.
pub fn read(at: &Path, stop: &Arc<AtomicBool>) -> Result<Catalog, Refused> {
    let file = find(at).ok_or(Refused::Missing)?;
    if ends_in(&file, SESSION) { return Err(Refused::Session) }
    let before = bridgecraft_core::entry::stamp(&file);
    let db = sql::Db::open(&file, stop)?;
    let mut found = if db.has(&["AlbumRoots", "Albums", "Images", "Settings"])? { digikam::read(&db) }
        else if db.has(&["db_info", "film_rolls", "images"])? { darktable::read(&db, &file, stop) }
        else if db.has(&["ZVERSIONINFO", "ZENTITIES", "ZIMAGE"])? { capture_one::read(&db, &file) }
        else { Err(Refused::Unknown) }?;
    // The app wrote to it meanwhile, so what was read may be half of the one and half of the other.
    if bridgecraft_core::entry::stamp(&file) != before { return Err(Refused::InUse) }
    found.tidy();
    Ok(found)
}

fn find(at: &Path) -> Option<PathBuf> {
    if at.is_file() { return Some(at.into()) }
    [DIGIKAM, DARKTABLE].map(|name| at.join(name)).into_iter().find(|p| p.is_file()).or_else(|| only_one(at, CAPTURE_ONE)).or_else(|| only_one(at, SESSION))
}

fn ends_in(p: &Path, end: &str) -> bool { p.extension().is_some_and(|e| e.eq_ignore_ascii_case(end)) }
/// The file in a folder that ends so. Of several, nobody can tell which is meant.
fn only_one(at: &Path, end: &str) -> Option<PathBuf> {
    let mut all = std::fs::read_dir(at).ok()?.flatten().map(|e| e.path()).filter(|p| ends_in(p, end) && p.is_file());
    all.next().filter(|_| all.next().is_none())
}

/// The catalogs in the places where the apps usually have them.
pub fn usual(home: &Path) -> Vec<(App, PathBuf)> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData").join("Local"));
    let darktable = if cfg!(windows) { local.join("darktable") } else { home.join(".config").join("darktable") };
    let pictures = home.join("Pictures");
    [(App::Digikam, pictures.join(DIGIKAM)), (App::Digikam, pictures.join("digiKam").join(DIGIKAM)), (App::Darktable, darktable.join(DARKTABLE))]
        .into_iter().filter(|(_, p)| p.is_file()).collect()
}
