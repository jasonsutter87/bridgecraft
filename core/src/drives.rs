//! The drives of this computer. A drive can be slow, empty or gone, so only their
//! list is asked for at once. Everything else is asked on a thread for each drive,
//! and nothing here ever waits for an answer. No drive is looked into.
use crate::entry::{Entry, Kind};
use crate::{background::{self, Next}, clock::Instant, fsutil};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// What the place that holds the drives is called.
pub const COMPUTER: &str = if cfg!(windows) { "This PC" } else if cfg!(target_arch = "wasm32") { "This page" } else { "Computer" };
/// How long a drive has to answer before it is shown as slow.
pub const LIMIT: Duration = Duration::from_secs(3);

/// What a drive says about itself.
#[derive(Clone, Debug, PartialEq)]
pub struct About {
    /// The name of its volume, which may be empty.
    pub name: String,
    /// "Network drive" and the like.
    pub kind: &'static str,
}

/// Where the drives come from. Tests have some of their own.
pub trait Source: Send + Sync {
    /// The top folder of each. This must not wait for any drive.
    fn roots(&self) -> Vec<PathBuf>;
    /// None if the drive isn't ready. This may take any time.
    fn about(&self, root: &Path) -> Option<About>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State { Asking, Ready, NotReady, Slow }

#[derive(Clone, Debug, PartialEq)]
pub struct Drive { pub path: PathBuf, pub state: State, about: Option<About> }

impl Drive {
    fn new(path: PathBuf) -> Drive { Drive { path, state: State::Asking, about: None } }

    /// "Work Drive (D:)", or "Drive (D:)" for one without a name.
    pub fn label(&self) -> String {
        let kind = self.about.as_ref().map_or("Drive", |a| a.kind);
        let name = self.about.as_ref().map(|a| tidy(&a.name)).filter(|n| !n.is_empty());
        if let Some(l) = letter(&self.path) { return format!("{} ({l}:)", name.as_deref().unwrap_or(kind)) }
        name.unwrap_or_else(|| self.plain_label())
    }
    /// The same without what the volume is called: "Drive (D:)", or the name of its folder.
    pub fn plain_label(&self) -> String {
        if let Some(l) = letter(&self.path) { return format!("Drive ({l}:)") }
        self.path.file_name().map_or_else(|| if cfg!(target_arch = "wasm32") { "Memory" } else { "System disk" }.into(), |n| tidy(&n.to_string_lossy()))
    }
    /// What it is, or why it can't be used now.
    pub fn says(&self) -> &'static str {
        match self.state {
            State::NotReady => "Not ready",
            State::Slow => "Not answering",
            State::Asking | State::Ready => self.about.as_ref().map_or("Drive", |a| a.kind),
        }
    }
    pub fn is_away(&self) -> bool { matches!(self.state, State::NotReady | State::Slow) }

    /// To show it among files. It counts as a folder, since that is how it opens.
    pub fn entry(&self) -> Entry {
        Entry {
            path: self.path.clone(), name: self.label(), kind: Kind::Folder, type_name: self.says().into(), size: 0, created: None, modified: None,
            sidecar: None, online_only: false, sidecar_online_only: false, offline: false, hidden: false, drive: Some(self.state),
        }
    }
}

/// A volume's name as it can be shown. Whoever made the volume chose it, so it may be endless,
/// or have characters that can't be seen or that turn text around to look like another drive.
fn tidy(name: &str) -> String {
    const LONGEST: usize = 255;
    name.chars().filter(|c| !fsutil::unseen(*c)).take(LONGEST).collect::<String>().trim().to_owned()
}

/// The letter of `D:\`.
fn letter(root: &Path) -> Option<char> {
    match root.to_str()?.as_bytes() { [l, b':'] | [l, b':', b'\\' | b'/'] if l.is_ascii_alphabetic() => Some(l.to_ascii_uppercase() as char), _ => None }
}

/// Whether this is all of a drive and no ordinary folder, so that it can't be
/// renamed or thrown away. A link to a drive is only a link.
pub fn is_drive(path: &Path) -> bool {
    if path.parent().is_none() || path.file_name().is_none() { return true }
    // Windows drops dots and spaces at the end of a name, so `C:\...` is `C:\` to it.
    if cfg!(windows) && path.file_name().is_some_and(|n| n.to_string_lossy().trim_end_matches(['.', ' ']).is_empty()) { return true }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let disk = |p: &Path| std::fs::symlink_metadata(p).ok().filter(|m| m.is_dir()).map(|m| m.dev());
        // What is inside a drive says it is on another disk than the folder around it.
        let around = path.parent().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.dev());
        disk(path).is_some_and(|d| around.is_some_and(|a| a != d))
    }
    #[cfg(not(unix))]
    false
}

/// Whether a drive is mounted somewhere in this folder. What would happen to the folder
/// would happen to the drive as well.
#[cfg(unix)]
pub fn holds_a_drive(folder: &Path) -> bool {
    // Mount points are listed with all links followed. The folder may be a link itself, which holds nothing.
    let Some(real) = folder.parent().and_then(|p| std::fs::canonicalize(p).ok()).and_then(|p| Some(p.join(folder.file_name()?))) else { return false };
    if real.symlink_metadata().map_or(true, |m| !m.is_dir()) { return false }
    mount_points().iter().any(|m| m.starts_with(&real))
}
#[cfg(not(unix))]
pub fn holds_a_drive(_: &Path) -> bool { false }

/// An ordinary folder of this system with something mounted in it.
#[cfg(all(test, unix))]
pub fn folder_around_a_mount() -> Option<PathBuf> { mount_points().iter().filter_map(|m| m.parent()).find(|p| p.parent().is_some() && p.is_dir() && !is_drive(p)).map(Path::to_path_buf) }

#[cfg(target_os = "macos")]
fn mount_points() -> Vec<PathBuf> { crate::attributes::mount_points() }
#[cfg(all(unix, not(target_os = "macos")))]
fn mount_points() -> Vec<PathBuf> { in_table(&table()).collect() }

enum Note { Watch(bool), Answer(PathBuf, Option<About>), Stop }

/// Keeps the list up to date in the background.
pub struct Drives {
    pub source: Arc<dyn Source>,
    list: Arc<Mutex<Vec<Drive>>>,
    /// Counts the changes to the list.
    version: Arc<AtomicU64>,
    notes: mpsc::Sender<Note>,
    watched: bool,
}

impl Drives {
    /// Calls `changed` from another thread whenever the list differs.
    pub fn new(source: Arc<dyn Source>, limit: Duration, changed: impl Fn() + Send + 'static) -> Drives {
        let (notes, inbox) = mpsc::channel();
        let list: Vec<Drive> = source.roots().into_iter().map(Drive::new).collect();
        let list = Arc::new(Mutex::new(list));
        let version = Arc::new(AtomicU64::new(1));
        let mut keeper = Keeper { source: source.clone(), notes: notes.clone(), watched: false, asked: HashMap::new(), answered: HashMap::new(), limit };
        let (shared, count) = (list.clone(), version.clone());
        let mut now = shared.lock().unwrap().clone();
        background::keep(move || {
            let first = background::wait(&inbox, keeper.rest());
            if !first.into_iter().chain(inbox.try_iter()).all(|n| keeper.note(n, &mut now)) { return Next::Stop }
            keeper.look(&mut now);
            let mut list = shared.lock().unwrap();
            if *list == now { return Next::Rest }
            list.clone_from(&now);
            drop(list);
            count.fetch_add(1, Ordering::SeqCst);
            changed();
            Next::Rest
        });
        Drives { source, list, version, notes, watched: false }
    }

    pub fn list(&self) -> Vec<Drive> { self.list.lock().unwrap().clone() }
    pub fn get(&self, root: &Path) -> Option<Drive> { self.list.lock().unwrap().iter().find(|d| d.path == root).cloned() }
    pub fn version(&self) -> u64 { self.version.load(Ordering::SeqCst) }
    /// Drives are only asked about themselves while someone looks at them.
    pub fn watch(&mut self, on: bool) { if on != self.watched { self.watched = on; let _ = self.notes.send(Note::Watch(on)); } }

    /// The top folder of the drive that holds this path.
    pub fn root_of(&self, path: &Path) -> Option<PathBuf> {
        let list = self.list.lock().unwrap();
        list.iter().map(|d| &d.path).filter(|r| path.starts_with(r)).max_by_key(|r| r.components().count()).cloned()
    }
    pub fn is_root(&self, path: &Path) -> bool { path.parent().is_none() || self.list.lock().unwrap().iter().any(|d| d.path == path) }
}

impl Drop for Drives { fn drop(&mut self) { let _ = self.notes.send(Note::Stop); } }

struct Keeper {
    source: Arc<dyn Source>,
    notes: mpsc::Sender<Note>,
    watched: bool,
    /// Drives that haven't answered yet, and since when. None is asked twice at once,
    /// so a stuck drive costs one thread however often it is looked at.
    asked: HashMap<PathBuf, Instant>,
    answered: HashMap<PathBuf, Instant>,
    limit: Duration,
}

impl Keeper {
    /// How long until there may be something to do.
    fn rest(&self) -> Duration {
        const IDLE: Duration = Duration::from_millis(1500);
        const WAITING: Duration = Duration::from_millis(200);
        if self.watched && !self.asked.is_empty() { WAITING.min(self.limit) } else { IDLE }
    }

    /// False when it is time to stop.
    fn note(&mut self, n: Note, list: &mut [Drive]) -> bool {
        match n {
            Note::Stop => return false,
            Note::Watch(on) => { self.watched = on; if on { self.answered.clear() } }
            Note::Answer(root, about) => {
                self.asked.remove(&root);
                self.answered.insert(root.clone(), Instant::now());
                if let Some(d) = list.iter_mut().find(|d| d.path == root) {
                    d.state = if about.is_some() { State::Ready } else { State::NotReady };
                    d.about = about;
                }
            }
        }
        true
    }

    fn look(&mut self, list: &mut Vec<Drive>) {
        const READY_AGAIN: Duration = Duration::from_secs(30);
        const AWAY_AGAIN: Duration = Duration::from_secs(5);
        let roots = self.source.roots();
        self.answered.retain(|r, _| roots.contains(r));
        *list = roots.into_iter().map(|r| list.iter().find(|d| d.path == r).cloned().unwrap_or_else(|| Drive::new(r))).collect();
        if !self.watched { return }
        for d in list {
            if let Some(since) = self.asked.get(&d.path) {
                if since.elapsed() >= self.limit { d.state = State::Slow }
                continue;
            }
            let again = if d.state == State::Ready { READY_AGAIN } else { AWAY_AGAIN };
            if self.answered.get(&d.path).is_none_or(|t| t.elapsed() >= again) { self.ask(&d.path) }
        }
    }

    fn ask(&mut self, root: &Path) {
        let (source, notes, at) = (self.source.clone(), self.notes.clone(), root.to_path_buf());
        let started = background::once("drive", move || {
            let about = source.about(&at);
            let _ = notes.send(Note::Answer(at, about));
        });
        if started { self.asked.insert(root.into(), Instant::now()); }
    }
}

/// The real drives.
pub struct System;

impl System {
    pub fn new() -> System {
        #[cfg(windows)]
        windows_only::no_disk_questions();
        System
    }
}
impl Default for System { fn default() -> System { System::new() } }

#[cfg(windows)]
impl Source for System {
    fn roots(&self) -> Vec<PathBuf> { windows_only::letters().map(|l| format!("{l}:\\").into()).collect() }
    fn about(&self, root: &Path) -> Option<About> { windows_only::about(root) }
}

#[cfg(target_os = "macos")]
impl Source for System {
    /// The startup disk, and what the system has put in `/Volumes`.
    fn roots(&self) -> Vec<PathBuf> {
        let others = volumes().filter(|v| v.file_type().is_ok_and(|t| t.is_dir()) && !v.file_name().as_encoded_bytes().starts_with(b".")).map(|v| v.path());
        let mut all: Vec<PathBuf> = std::iter::once("/".into()).chain(others).collect();
        all.sort();
        all
    }
    fn about(&self, root: &Path) -> Option<About> {
        if !std::fs::metadata(root).ok()?.is_dir() { return None }
        // The startup disk is there as well, as a link that has its name.
        let startup = || volumes().find(|v| std::fs::read_link(v.path()).is_ok_and(|to| to == root)).map(|v| v.file_name());
        let name = root.file_name().map(|n| n.to_os_string()).or_else(startup).unwrap_or_default();
        Some(About { name: name.to_string_lossy().into_owned(), kind: "Drive" })
    }
}
#[cfg(target_os = "macos")]
fn volumes() -> impl Iterator<Item = std::fs::DirEntry> { std::fs::read_dir("/Volumes").into_iter().flatten().flatten() }

#[cfg(not(any(windows, target_os = "macos")))]
impl Source for System {
    fn roots(&self) -> Vec<PathBuf> {
        mounted(&table())
    }
    fn about(&self, root: &Path) -> Option<About> {
        if !crate::disk::is_dir(root) { return None }
        Some(About { name: root.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), kind: "Drive" })
    }
}

/// The system's own table of what is mounted. Reading that asks no drive anything.
#[cfg(not(any(windows, target_os = "macos")))]
fn table() -> String {
    String::from_utf8_lossy(&crate::files::read(Path::new("/proc/self/mounts"), crate::files::LARGEST).unwrap_or_default()).into_owned()
}
#[cfg(any(test, not(any(windows, target_os = "macos"))))]
fn in_table(table: &str) -> impl Iterator<Item = PathBuf> + '_ { table.lines().filter_map(|l| l.split(' ').nth(1)).map(|p| PathBuf::from(plain(p))) }

/// `/` and the usual places for other drives.
#[cfg(any(test, not(any(windows, target_os = "macos"))))]
fn mounted(table: &str) -> Vec<PathBuf> {
    // On Fedora Atomic systems, such as Bazzite, `/mnt` is a link, and the table has the real place.
    const PLACES: [&str; 4] = ["/media", "/run/media", "/mnt", "/var/mnt"];
    let mut all: Vec<PathBuf> = in_table(table).filter(|p| PLACES.iter().any(|d| p.starts_with(d))).chain(std::iter::once("/".into())).collect();
    all.sort();
    all.dedup();
    all
}
/// The table writes a space in a name as `\040`.
#[cfg(any(test, not(any(windows, target_os = "macos"))))]
fn plain(name: &str) -> String {
    let (mut out, mut rest) = (vec![], name.as_bytes());
    while let Some((&b, after)) = rest.split_first() {
        let code = after.get(..3).filter(|_| b == b'\\').and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 8).ok());
        out.push(code.unwrap_or(b));
        rest = if code.is_some() { &after[3..] } else { after };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(windows)]
mod windows_only {
    use super::About;
    use std::path::Path;
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    use windows::Win32::System::Diagnostics::Debug::{SetErrorMode, SetThreadErrorMode, SEM_FAILCRITICALERRORS};

    /// Without this, Windows opens a window of its own that asks for a disk when any
    /// part of the app touches an empty drive.
    pub fn no_disk_questions() {
        // SAFETY: two plain system calls with numbers. The first gives what was set before.
        unsafe { let before = SetErrorMode(SEM_FAILCRITICALERRORS); SetErrorMode(before | SEM_FAILCRITICALERRORS); }
    }
    pub fn letters() -> impl Iterator<Item = char> {
        // SAFETY: takes nothing and gives one bit for each letter.
        let bits = unsafe { GetLogicalDrives() };
        ('A'..='Z').enumerate().filter(move |(n, _)| bits & (1 << n) != 0).map(|l| l.1)
    }
    pub fn about(root: &Path) -> Option<About> {
        const LONGEST: usize = 261;
        let (root, mut name) = (HSTRING::from(root), [0u16; LONGEST]);
        // SAFETY: the root is a live, zero-ended string, and `name` is ours to write to and says how long it is.
        let kind = unsafe {
            let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None);
            GetVolumeInformationW(&root, Some(&mut name), None, None, None, None).ok()?;
            GetDriveTypeW(&root)
        };
        let end = name.iter().position(|c| *c == 0).unwrap_or(LONGEST);
        // The numbers of Windows' drive types.
        let kind = match kind { 2 => "Removable drive", 4 => "Network drive", 5 => "Disc drive", _ => "Drive" };
        Some(About { name: String::from_utf16_lossy(&name[..end]), kind })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_have_the_name_and_the_letter() {
        let label = |path: &str, name: &str, kind| Drive { path: path.into(), state: State::Ready, about: Some(About { name: name.into(), kind }) }.label();
        assert_eq!(label("D:\\", "Work Drive", "Drive"), "Work Drive (D:)");
        assert_eq!((label("E:\\", "", "Drive"), label("z:/", " ", "Network drive")), ("Drive (E:)".into(), "Network drive (Z:)".into()));
        assert_eq!((label("/Volumes/Card", "Card", "Drive"), label("/", "", "Drive")), ("Card".into(), "System disk".into()));
        assert_eq!(Drive::new("F:\\".into()).label(), "Drive (F:)", "before it answers");
        // A name can't pass for another drive, or for none, or take up the whole window.
        assert_eq!(label("D:\\", "\u{202e}yalp\u{202c}\u{7}\n Card\u{200b}", "Drive"), "yalp Card (D:)");
        assert_eq!((label("D:\\", "\u{200f}\u{1}", "Drive"), label("D:\\", &"a".repeat(9000), "Drive").len()), ("Drive (D:)".into(), 260));
    }
    #[test]
    fn mounts_are_read_from_the_table() {
        let table = "/dev/a / ext4 rw 0 0\nproc /proc proc rw 0 0\n/dev/b /media/ann/Work\\040Drive exfat rw 0 0\n/dev/c /run/media/ann/Card vfat rw 0 0\nnas:/x /mnt/nas nfs rw 0 0\n/dev/b /mnt/nas nfs rw 0 0\n/dev/d /home ext4 rw 0 0\n/dev/e /mntx ext4 rw 0 0\nodd\n";
        assert_eq!(mounted(table), ["/", "/media/ann/Work Drive", "/mnt/nas", "/run/media/ann/Card"].map(PathBuf::from));
        assert_eq!((mounted(""), plain("a\\9z\\04")), (vec!["/".into()], "a\\9z\\04".into()));
    }
    #[test]
    fn drives_of_an_atomic_system_are_listed_once() {
        let table = "composefs / overlay ro 0 0\n/dev/a /sysroot btrfs ro 0 0\n/dev/a /var btrfs rw 0 0\n/dev/a /var/home btrfs rw 0 0\n/dev/b /var/mnt/Games ext4 rw 0 0\n/dev/c /var/mnt/My\\040Photos btrfs rw 0 0\noverlay /var/lib/containers/storage/overlay overlay rw 0 0\n/dev/d /run/media/ann/Stick vfat rw 0 0\n";
        assert_eq!(mounted(table), ["/", "/run/media/ann/Stick", "/var/mnt/Games", "/var/mnt/My Photos"].map(PathBuf::from));
    }
    #[test]
    fn the_real_ones_can_be_listed_and_asked() {
        let s = System::new();
        let roots = s.roots();
        assert!(!roots.is_empty() && roots.iter().all(|r| r.is_absolute()));
        let here = std::env::current_dir().unwrap();
        let ours = roots.iter().filter(|r| here.starts_with(r)).max_by_key(|r| r.components().count()).unwrap();
        assert!(s.about(ours).is_some() && is_drive(ours));
        assert_eq!(s.about(Path::new(if cfg!(windows) { "?:\\" } else { "/Volumes/none here" })), None);
    }
    #[cfg(unix)]
    #[test]
    fn a_folder_with_a_drive_in_it_is_known() {
        let mounted = mount_points();
        assert!(mounted.contains(&"/".into()) && mounted.iter().all(|m| m.is_absolute()), "{mounted:?}");
        // `/dev` is a disk of its own on every system here, and only the root is around it.
        assert!(holds_a_drive(Path::new("/dev")) && !holds_a_drive(Path::new("/none here")));
        if let Some(p) = folder_around_a_mount() { assert!(holds_a_drive(&p) && !is_drive(&p), "{}", p.display()) }
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("sub")).unwrap();
        std::os::unix::fs::symlink("/", d.path().join("link")).unwrap();
        for n in ["sub", "link", "none"] { assert!(!holds_a_drive(&d.path().join(n)), "{n}") }
    }
    #[test]
    fn only_drives_are_drives() {
        let d = tempfile::tempdir().unwrap();
        let sub = d.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(d.path().join("a.jpg"), "").unwrap();
        assert!(!is_drive(&sub) && !is_drive(&d.path().join("a.jpg")) && !is_drive(&d.path().join("none")));
        assert!(is_drive(Path::new("/")));
        for top in if cfg!(windows) { &["C:\\", "D:", "\\\\server\\share\\"][..] } else { &["/dev"][..] } { assert!(is_drive(Path::new(top)), "{top}") }
        #[cfg(windows)]
        for top in ["C:\\...", "C:\\ ", "C:\\. ."] { assert!(is_drive(Path::new(top)), "{top}") }
        #[cfg(unix)]
        { std::os::unix::fs::symlink("/", d.path().join("link")).unwrap(); assert!(!is_drive(&d.path().join("link"))) }
    }
}
