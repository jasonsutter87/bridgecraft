//! A disk in memory, for the browser. It has the parts of `std::fs` that BridgeCraft
//! uses, under the same names. It starts empty, and is gone when the page is closed.
use crate::clock;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

/// What all files together may take. The page needs room for the pictures on screen as well.
const MOST_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone)]
enum Item { Folder(SystemTime), File(Arc<Mutex<Contents>>) }
/// An open file keeps these when it gets another name, as on other disks.
struct Contents { bytes: Vec<u8>, created: SystemTime, modified: SystemTime }

type Tree = BTreeMap<PathBuf, Item>;
static TREE: Mutex<Tree> = Mutex::new(BTreeMap::new());

fn tree() -> MutexGuard<'static, Tree> { TREE.lock().unwrap_or_else(|e| e.into_inner()) }
fn is_top(p: &Path) -> bool { p.parent().is_none() }
fn missing<T>() -> io::Result<T> { Err(ErrorKind::NotFound.into()) }
fn has_folder(t: &Tree, p: &Path) -> bool { is_top(p) || matches!(t.get(p), Some(Item::Folder(_))) }
/// A new name needs a folder to be in.
fn check_place(t: &Tree, p: &Path) -> io::Result<()> { if p.parent().is_some_and(|d| has_folder(t, d)) { Ok(()) } else { missing() } }
fn used(t: &Tree) -> u64 { t.values().map(|i| if let Item::File(c) = i { c.lock().unwrap().bytes.len() as u64 } else { 0 }).sum() }

/// How many bytes there is still room for.
pub fn room() -> u64 { MOST_BYTES.saturating_sub(used(&tree())) }

#[derive(Clone, Debug)]
pub struct Metadata { len: u64, folder: bool, created: SystemTime, modified: SystemTime }
impl Metadata {
    fn of(i: &Item) -> Metadata {
        match i {
            Item::Folder(t) => Metadata { len: 0, folder: true, created: *t, modified: *t },
            Item::File(c) => { let c = c.lock().unwrap(); Metadata { len: c.bytes.len() as u64, folder: false, created: c.created, modified: c.modified } }
        }
    }
    #[allow(clippy::len_without_is_empty)] // as in the standard library
    pub fn len(&self) -> u64 { self.len }
    pub fn is_dir(&self) -> bool { self.folder }
    pub fn is_file(&self) -> bool { !self.folder }
    pub fn created(&self) -> io::Result<SystemTime> { Ok(self.created) }
    pub fn modified(&self) -> io::Result<SystemTime> { Ok(self.modified) }
    pub fn permissions(&self) -> Permissions { Permissions }
}
/// Everything may be read and changed.
pub struct Permissions;
impl Permissions { pub fn readonly(&self) -> bool { false } }

pub fn metadata(p: &Path) -> io::Result<Metadata> {
    if is_top(p) { return Ok(Metadata::of(&Item::Folder(SystemTime::UNIX_EPOCH))) }
    tree().get(p).map(Metadata::of).ok_or(ErrorKind::NotFound.into())
}
/// There are no links here.
pub fn symlink_metadata(p: &Path) -> io::Result<Metadata> { metadata(p) }
pub fn is_symlink(_: &Path) -> bool { false }
pub fn is_file(p: &Path) -> bool { metadata(p).is_ok_and(|m| m.is_file()) }
pub fn is_dir(p: &Path) -> bool { metadata(p).is_ok_and(|m| m.is_dir()) }
pub fn there_is(p: &Path) -> bool { metadata(p).is_ok() }
pub fn canonicalize(p: &Path) -> io::Result<PathBuf> { metadata(p).map(|_| p.to_path_buf()) }

pub struct DirEntry { path: PathBuf, about: Metadata }
impl DirEntry {
    pub fn path(&self) -> PathBuf { self.path.clone() }
    pub fn file_name(&self) -> OsString { self.path.file_name().unwrap_or_default().into() }
    pub fn metadata(&self) -> io::Result<Metadata> { Ok(self.about.clone()) }
    /// This knows as much about it.
    pub fn file_type(&self) -> io::Result<Metadata> { self.metadata() }
}
pub fn read_dir(dir: &Path) -> io::Result<std::vec::IntoIter<io::Result<DirEntry>>> {
    let t = tree();
    if !has_folder(&t, dir) { return missing() }
    let all: Vec<_> = t.iter().filter(|(p, _)| p.parent() == Some(dir)).map(|(p, i)| Ok(DirEntry { path: p.clone(), about: Metadata::of(i) })).collect();
    Ok(all.into_iter())
}

pub fn create_dir(p: &Path) -> io::Result<()> {
    let mut t = tree();
    check_place(&t, p)?;
    if t.contains_key(p) { return Err(ErrorKind::AlreadyExists.into()) }
    t.insert(p.into(), Item::Folder(clock::now()));
    Ok(())
}
pub fn create_dir_all(p: &Path) -> io::Result<()> {
    if is_dir(p) { return Ok(()) }
    if let Some(d) = p.parent() { create_dir_all(d)? }
    create_dir(p)
}

pub fn remove_file(p: &Path) -> io::Result<()> {
    let mut t = tree();
    match t.get(p) { Some(Item::File(_)) => { t.remove(p); Ok(()) } Some(_) => Err(ErrorKind::IsADirectory.into()), None => missing() }
}

/// Only an empty one.
pub fn remove_dir(p: &Path) -> io::Result<()> {
    let mut t = tree();
    if !has_folder(&t, p) { return if t.contains_key(p) { Err(ErrorKind::NotADirectory.into()) } else { missing() } }
    if t.keys().any(|k| k != p && k.starts_with(p)) { return Err(ErrorKind::DirectoryNotEmpty.into()) }
    t.remove(p);
    Ok(())
}

/// Replaces a file that has the name already, but never a folder.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut t = tree();
    if !t.contains_key(from) { return missing() }
    check_place(&t, to)?;
    if from == to { return Ok(()) }
    if to.starts_with(from) { return Err(ErrorKind::InvalidInput.into()) }
    if has_folder(&t, to) { return Err(ErrorKind::AlreadyExists.into()) }
    let going: Vec<PathBuf> = t.keys().filter(|p| p.starts_with(from)).cloned().collect();
    for p in going {
        let Some(item) = t.remove(&p) else { continue };
        let inside = p.strip_prefix(from).unwrap_or(Path::new(""));
        // Joining nothing would leave a slash at the end.
        t.insert(if inside.as_os_str().is_empty() { to.into() } else { to.join(inside) }, item);
    }
    Ok(())
}
/// Reports how many bytes that was.
pub fn copy(from: &Path, to: &Path) -> io::Result<u64> {
    let mut b = vec![];
    File::open(from)?.read_to_end(&mut b)?;
    write(to, &b)?;
    Ok(b.len() as u64)
}
/// A file has one name here.
pub fn hard_link(_: &Path, _: &Path) -> io::Result<()> { Err(ErrorKind::Unsupported.into()) }

pub struct File { contents: Arc<Mutex<Contents>>, at: usize }
/// Nobody else is there to wait for.
pub enum TryLockError { Error(io::Error), WouldBlock }
impl File {
    pub fn open(p: &Path) -> io::Result<File> {
        match tree().get(p) { Some(Item::File(c)) => Ok(File { contents: c.clone(), at: 0 }), Some(_) => Err(ErrorKind::IsADirectory.into()), None => missing() }
    }
    pub fn options() -> OpenOptions { OpenOptions::new() }
    pub fn metadata(&self) -> io::Result<Metadata> { Ok(Metadata::of(&Item::File(self.contents.clone()))) }
    pub fn set_permissions(&self, _: Permissions) -> io::Result<()> { Ok(()) }
    pub fn set_modified(&self, t: SystemTime) -> io::Result<()> { self.contents.lock().unwrap().modified = t; Ok(()) }
    pub fn sync_all(&self) -> io::Result<()> { Ok(()) }
    pub fn try_lock(&self) -> Result<(), TryLockError> { Ok(()) }
}

/// Files are opened for writing with this. It remembers what matters here: whether
/// the file must be new, or may be there and is emptied or added to.
pub struct OpenOptions { new: bool, add: bool }
impl OpenOptions {
    #[allow(clippy::new_without_default)] // as in the standard library
    pub fn new() -> OpenOptions { OpenOptions { new: false, add: false } }
    pub fn read(&mut self, _: bool) -> &mut Self { self }
    pub fn write(&mut self, _: bool) -> &mut Self { self }
    pub fn append(&mut self, on: bool) -> &mut Self { self.add = on; self }
    pub fn create(&mut self, _: bool) -> &mut Self { self }
    pub fn truncate(&mut self, _: bool) -> &mut Self { self }
    pub fn create_new(&mut self, on: bool) -> &mut Self { self.new = on; self }
    pub fn open(&self, p: &Path) -> io::Result<File> {
        let mut t = tree();
        check_place(&t, p)?;
        if self.new && t.contains_key(p) { return Err(ErrorKind::AlreadyExists.into()) }
        if has_folder(&t, p) { return Err(ErrorKind::IsADirectory.into()) }
        if let (true, Some(Item::File(c))) = (self.add, t.get(p)) { return Ok(File { contents: c.clone(), at: 0 }) }
        let now = clock::now();
        let contents = Arc::new(Mutex::new(Contents { bytes: vec![], created: now, modified: now }));
        t.insert(p.into(), Item::File(contents.clone()));
        Ok(File { contents, at: 0 })
    }
}

impl Read for File {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let c = self.contents.lock().unwrap();
        let n = c.bytes.get(self.at..).unwrap_or_default().read(into)?;
        self.at += n;
        Ok(n)
    }
}
impl Seek for File {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let (from, by) = match to { SeekFrom::Start(n) => (0, i64::try_from(n).unwrap_or(i64::MAX)), SeekFrom::Current(n) => (self.at, n), SeekFrom::End(n) => (self.contents.lock().unwrap().bytes.len(), n) };
        self.at = (from as i64).checked_add(by).and_then(|n| usize::try_from(n).ok()).ok_or(ErrorKind::InvalidInput)?;
        Ok(self.at as u64)
    }
}
/// Only ever at the end: BridgeCraft writes whole files.
impl Write for File {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if b.len() as u64 > room() { return Err(io::Error::new(ErrorKind::StorageFull, "this page has no room for more files")) }
        let mut c = self.contents.lock().unwrap();
        c.bytes.extend_from_slice(b);
        c.modified = clock::now();
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

/// Makes or replaces a file.
pub fn write(p: &Path, bytes: &[u8]) -> io::Result<()> { OpenOptions::new().open(p)?.write_all(bytes) }

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<String> { read_dir(dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect() }

    #[test]
    fn a_folder_moves_with_all_that_is_in_it() {
        let top = Path::new("/moves");
        create_dir_all(&top.join("a/b")).unwrap();
        write(&top.join("a/b/x.png"), b"x").unwrap();
        write(&top.join("ab.png"), b"not in a").unwrap();
        rename(&top.join("a"), &top.join("c")).unwrap();
        assert_eq!((names(top), names(&top.join("c/b"))), (vec!["ab.png".to_owned(), "c".into()], vec!["x.png".into()]));
        assert!(!there_is(&top.join("a")) && is_file(&top.join("c/b/x.png")));
        assert!(rename(&top.join("c"), &top.join("c/b/c")).is_err(), "not into itself");
    }
    #[test]
    fn only_an_empty_folder_can_be_removed() {
        let top = Path::new("/removes");
        create_dir_all(&top.join("a")).unwrap();
        write(&top.join("a/x"), b"x").unwrap();
        assert!(remove_dir(&top.join("a")).is_err() && remove_dir(&top.join("a/x")).is_err() && remove_dir(&top.join("b")).is_err());
        remove_file(&top.join("a/x")).unwrap();
        remove_dir(&top.join("a")).unwrap();
        assert!(names(top).is_empty());
    }
    #[test]
    fn a_file_is_replaced_by_a_rename_and_a_folder_never() {
        let top = Path::new("/replaces");
        create_dir_all(&top.join("folder")).unwrap();
        for n in ["one", "two"] { write(&top.join(n), n.as_bytes()).unwrap() }
        rename(&top.join("one"), &top.join("two")).unwrap();
        let mut text = String::new();
        File::open(&top.join("two")).unwrap().read_to_string(&mut text).unwrap();
        assert_eq!((text.as_str(), names(top)), ("one", vec!["folder".into(), "two".into()]));
        assert!(rename(&top.join("two"), &top.join("folder")).is_err());
    }
    #[test]
    fn nothing_is_made_where_there_is_no_folder_or_twice() {
        let top = Path::new("/makes");
        assert!(write(&top.join("x"), b"").is_err() && create_dir(&top.join("y")).is_err() && read_dir(top).is_err());
        create_dir(top).unwrap();
        write(&top.join("x"), b"").unwrap();
        assert_eq!(OpenOptions::new().create_new(true).open(&top.join("x")).err().map(|e| e.kind()), Some(ErrorKind::AlreadyExists));
        assert!(File::open(top).is_err() && remove_file(top).is_err() && write(top, b"").is_err());
        remove_file(&top.join("x")).unwrap();
        assert!(names(top).is_empty());
    }
    #[test]
    fn reading_can_start_anywhere_and_ends_at_the_end() {
        write(Path::new("/reads"), b"0123456789").unwrap();
        let (mut f, mut b) = (File::open(Path::new("/reads")).unwrap(), vec![]);
        assert_eq!(f.seek(SeekFrom::End(-3)).unwrap(), 7);
        f.read_to_end(&mut b).unwrap();
        assert_eq!(b, b"789");
        assert!(f.seek(SeekFrom::Current(-11)).is_err());
        assert_eq!((f.seek(SeekFrom::Start(99)).unwrap(), f.read(&mut [0; 4]).unwrap()), (99, 0));
    }
    #[test]
    fn it_is_not_endless() {
        assert!(room() > 0 && room() <= MOST_BYTES);
        let p = Path::new("/full");
        let e = OpenOptions::new().open(p).unwrap().write(&vec![0; MOST_BYTES as usize + 1]).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::StorageFull);
    }
}
