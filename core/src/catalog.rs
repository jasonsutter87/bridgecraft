//! The catalog, for those who want one: what is in the folders that someone picked, kept on this
//! computer. Their photos can be found, seen and filtered while their drive isn't connected.
//! It is a copy of what the folders say. The files stay where they are, and nothing is written to them.
//!
//! Each picked folder has a folder of its own here, with one small file for each folder inside it. Paths
//! are kept from the picked folder on, so when a drive turns up elsewhere, one line changes.
mod check;
mod record;

use crate::disk as fs;
use crate::embeddings::sha256;
use crate::{files, fsutil, library, pictures};
use crate::tr;
use crate::words::t;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Component, Path, PathBuf};

pub use check::{Check, Move, Progress, Went};
pub use record::{offline_folder, Record};

/// For each folder inside a picked one, by its path from there on, what is in it. "" is the picked one itself.
pub type Shelves = BTreeMap<String, Vec<Record>>;

const VERSION: u32 = 1;
/// The list of picked folders, and one shelf: room for some hundred thousand files in one folder.
const LARGEST: u64 = 256 << 20;
const PICTURE: usize = 1 << 20;

/// A folder that someone picked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Top { pub id: String, pub path: PathBuf }

#[derive(Serialize, Deserialize)]
struct Shelf { version: u32, folder: String, files: Vec<Record> }

#[derive(Clone)]
pub struct Catalog { dir: PathBuf }

fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }
fn short_hash(text: &str) -> String { hex(&sha256(text.as_bytes())[..16]) }
/// Names made by `short_hash`. Nothing else is followed or deleted, whatever the files here say.
fn is_ours(name: &str) -> bool { name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit()) }

/// Where a file or folder is, from the picked folder on. Nothing if a name on the way isn't text.
pub fn inside(top: &Path, p: &Path) -> Option<String> {
    p.strip_prefix(top).ok()?.components().map(|c| c.as_os_str().to_str()).collect::<Option<Vec<_>>>().map(|all| all.join("/"))
}
pub fn place(top: &Path, inside: &str) -> PathBuf { inside.split('/').filter(|n| !n.is_empty()).fold(top.to_path_buf(), |p, n| p.join(n)) }
/// Whether a folder is another one, or somewhere in it.
pub fn is_within(folder: &str, up: &str) -> bool { up.is_empty() || folder == up || folder.strip_prefix(up).is_some_and(|rest| rest.starts_with('/')) }

impl Catalog {
    pub fn new(dir: PathBuf) -> Catalog { Catalog { dir } }
    fn list(&self) -> PathBuf { self.dir.join("folders.json") }
    fn home(&self, id: &str) -> PathBuf { self.dir.join(id) }

    /// The picked folders. None at all means that there is no catalog.
    pub fn tops(&self) -> Result<Vec<Top>, String> {
        match fsutil::twice(|| files::read(&self.list(), LARGEST)) {
            Ok(b) => serde_json::from_slice::<Vec<Top>>(&b).map(|all| all.into_iter().filter(|t| is_ours(&t.id)).collect()).map_err(|e| tr!("{name} is damaged: {why}", name = "folders.json", why = e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e.to_string()),
        }
    }
    /// Another window may have changed the list, so it is read again first, and the two take turns.
    fn change<T>(&self, change: impl FnOnce(&mut Vec<Top>) -> Result<T, String>) -> Result<T, String> {
        let _turn = library::turn(&self.list(), library::PATIENCE)?;
        let mut all = self.tops()?;
        let done = change(&mut all)?;
        let b = serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?;
        fsutil::replace_private(&self.list(), &b).map_err(|e| e.to_string())?;
        Ok(done)
    }

    /// Picks a folder. Not one that is in another or around it, or its photos would be there twice.
    pub fn add(&self, path: &Path) -> Result<Top, String> {
        if path.to_str().is_none() { return Err(t("its name has signs that can't be saved").into()) }
        self.change(|all| {
            fits(all, path, "")?;
            // The same folder may have been picked before, and be elsewhere now.
            let id = (0..).map(|n| short_hash(&format!("{n} {}", path.display()))).find(|id| all.iter().all(|t| t.id != *id)).unwrap_or_default();
            let top = Top { id, path: path.into() };
            all.push(top.clone());
            Ok(top)
        })
    }
    /// A picked folder is somewhere else now. All that is known about its files stays.
    pub fn relink(&self, id: &str, path: &Path) -> Result<(), String> {
        self.change(|all| {
            fits(all, path, id)?;
            if let Some(t) = all.iter_mut().find(|t| t.id == id) { t.path = path.into() }
            Ok(())
        })
    }
    /// Takes a folder out, with everything that was kept about it. The folder itself stays as it is.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.change(|all| { all.retain(|t| t.id != id); Ok(()) })?;
        if is_ours(id) { let _ = remove_all(&self.home(id)); }
        Ok(())
    }

    fn shelf(&self, id: &str, folder: &str) -> PathBuf { self.home(id).join(format!("{}.json", short_hash(folder))) }
    /// Everything known about a picked folder. A damaged file costs only its own folder, which is read again.
    pub fn shelves(&self, id: &str) -> Shelves {
        fs::read_dir(self.home(id).as_path()).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json") && p.file_stem().and_then(|s| s.to_str()).is_some_and(is_ours))
            .filter_map(|p| read_shelf(&p)).map(|s| (s.folder, s.files)).collect()
    }
    fn save(&self, id: &str, folder: &str, all: &[Record]) -> io::Result<()> {
        let file = self.shelf(id, folder);
        if all.is_empty() { return fsutil::remove_if_there(&file) }
        library::make_home(&file).map_err(io::Error::other)?;
        let mut files = all.to_vec();
        files.sort_by(|a, b| a.name.cmp(&b.name));
        fsutil::replace_private(&file, &serde_json::to_vec(&Shelf { version: VERSION, folder: folder.into(), files })?)
    }

    /// Saves what our own changes made of some files of a folder. If the folder is being compared, that finds it out itself.
    pub fn keep(&self, id: &str, folder: &str, new: &[Record]) {
        // It may have been taken out just now.
        if !fs::is_dir(&self.home(id)) { return }
        let Ok(_turn) = library::turn(&self.home(id).join("check.json"), library::PATIENCE) else { return };
        let Some(mut all) = self.files_in(id, folder) else { return };
        let new: HashMap<&str, &Record> = new.iter().map(|r| (r.name.as_str(), r)).collect();
        for was in &mut all { if let Some(r) = new.get(was.name.as_str()) { *was = (*r).clone() } }
        // Without room on the disk, the files are read again next time.
        let _ = self.save(id, folder, &all);
    }
    fn files_in(&self, id: &str, folder: &str) -> Option<Vec<Record>> { read_shelf(&self.shelf(id, folder)).map(|s| s.files) }

    /// Where a file's small picture is.
    pub fn picture(&self, id: &str, r: &Record) -> Option<PathBuf> { r.picture.as_deref().filter(|p| is_ours(p)).map(|p| self.picture_at(id, p)) }
    fn picture_at(&self, id: &str, name: &str) -> PathBuf { self.home(id).join("pictures").join(&name[..2]).join(format!("{name}.jpg")) }
    fn keep_picture(&self, id: &str, name: &str, img: RgbaImage) -> io::Result<()> {
        let file = self.picture_at(id, name);
        library::make_home(&file).map_err(io::Error::other)?;
        fsutil::replace_private(&file, &pictures::jpeg(img, PICTURE).map_err(io::Error::other)?)
    }
    fn all_pictures(&self, id: &str) -> impl Iterator<Item = PathBuf> {
        let list = |d: PathBuf| fs::read_dir(d.as_path()).into_iter().flatten().flatten().map(|e| e.path());
        list(self.home(id).join("pictures")).flat_map(list).filter(|p| p.extension().is_some_and(|x| x == "jpg"))
    }
    /// Deletes the pictures of files that are gone or changed.
    fn tidy(&self, id: &str, all: &Shelves) {
        let used: HashSet<&str> = all.values().flatten().filter_map(|r| r.picture.as_deref()).collect();
        for p in self.all_pictures(id) { if p.file_stem().and_then(|s| s.to_str()).is_some_and(|n| is_ours(n) && !used.contains(n)) { let _ = fs::remove_file(&p); } }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn remove_all(folder: &Path) -> io::Result<()> { std::fs::remove_dir_all(folder) }
/// A page has no catalog.
#[cfg(target_arch = "wasm32")]
fn remove_all(_: &Path) -> io::Result<()> { Ok(()) }

/// What a shelf says is only used if it stays in the picked folder, whoever wrote it.
fn read_shelf(file: &Path) -> Option<Shelf> {
    let mut s = serde_json::from_slice::<Shelf>(&files::read(file, LARGEST).ok()?).ok()?;
    let is_its = file.file_stem().is_some_and(|n| n.to_str() == Some(&short_hash(&s.folder)));
    if s.version != VERSION || !is_its || !(s.folder.is_empty() || s.folder.split('/').all(is_name)) { return None }
    s.files.retain(|r| is_name(&r.name));
    Some(s)
}
/// Whether it names one thing in a folder, and not a way to somewhere else.
fn is_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!((parts.next(), parts.next()), (Some(Component::Normal(n)), None) if n == name)
}

/// Whether a folder can be one of the picked ones, besides the one that is `but`.
fn fits(all: &[Top], path: &Path, but: &str) -> Result<(), String> {
    match all.iter().filter(|t| t.id != but).find(|t| path.starts_with(&t.path) || t.path.starts_with(path)) {
        Some(t) if path.starts_with(&t.path) => Err(tr!("it is in the catalog already, with {folder}", folder = fsutil::name_of(&t.path))),
        Some(t) => Err(tr!("{folder} in it is in the catalog already. Take that out first", folder = fsutil::name_of(&t.path))),
        None => Ok(()),
    }
}
