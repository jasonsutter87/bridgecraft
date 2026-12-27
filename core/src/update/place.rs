//! Where this copy of BridgeCraft is, and putting another version there. The new one
//! is unpacked beside it first, so that only names have to change. The old one is kept
//! until the new one has shown that it runs, and comes back if it doesn't. Only the copy
//! that put it there brings it back: nothing that is found beside the app is ever put in.
use crate::words::t;
use crate::tr;
use super::{archive, Keys, Offer, Version};
use crate::entry::{stamp, Stamp};
use crate::{files, fsutil};
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const APP: &str = "BridgeCraft.app";
const EXE: &str = "BridgeCraft.exe";
const SERVER: &str = "bridgecraft-mcp";
/// Beside the app, and closed to others: what comes in, what went out, and whose turn it is.
const BESIDE: &str = ".BridgeCraft-update";
const NEW: &str = "new";
const OLD: &str = "old";
const LOCK: &str = "lock";
/// What the new version is told when it is started. It then says that it runs.
pub const UPDATED: &str = "--updated";

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// A Mac app, which is a folder and is swapped as a whole.
    App(PathBuf),
    /// Programs in a folder on Windows, installed or unpacked from the .zip.
    Folder(PathBuf),
}

impl Place {
    /// Or what to do instead, if this copy can't be replaced by itself.
    pub fn of(exe: &Path) -> Result<Place, String> {
        let around = exe.parent().unwrap_or(exe);
        if cfg!(target_os = "macos") {
            if exe.components().any(|c| c.as_os_str() == "AppTranslocation") { return Err("Move BridgeCraft to your Applications folder first, and open it there".into()) }
            let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app") && exe.strip_prefix(a).is_ok_and(|p| p == Path::new("Contents/MacOS/BridgeCraft")));
            return app.map(|a| Place::App(a.into())).ok_or_else(|| BY_HAND.into());
        }
        if cfg!(windows) {
            let ours = [EXE, "bridgecraft-mcp.exe", "THIRD-PARTY.txt"].iter().all(|n| around.join(n).is_file());
            return if ours { Ok(Place::Folder(around.into())) } else { Err(BY_HAND.into()) };
        }
        Err(if exe.starts_with("/usr") { "This copy came as a package for your system, so get the new .deb or .rpm and install it the same way" } else { "Get the new AppImage and put it in place of this one" }.into())
    }

    fn beside(&self) -> PathBuf { match self { Place::App(a) => a.with_file_name(BESIDE), Place::Folder(f) => f.join(BESIDE) } }
    fn exe(&self) -> PathBuf { match self { Place::App(a) => a.join("Contents/MacOS/BridgeCraft"), Place::Folder(f) => f.join(EXE) } }

    fn belongs(&self, file: &Path) -> bool {
        match self {
            Place::App(_) => file.starts_with(Path::new(APP).join("Contents")),
            Place::Folder(_) => file.components().count() == 1 && file.extension().is_some_and(|e| e == "exe" || e == "txt"),
        }
    }
    fn needed(&self) -> [PathBuf; 2] {
        let programs = Path::new(APP).join("Contents/MacOS");
        match self { Place::App(_) => [programs.join("BridgeCraft"), programs.join(SERVER)], Place::Folder(_) => [EXE.into(), format!("{SERVER}.exe").into()] }
    }

    /// Tells whether the app in place is still the one that a copy was started from.
    pub fn opened(&self) -> Option<Stamp> { stamp(&self.exe()) }

    /// Only one copy at a time changes what is here, whoever runs it and whatever their library,
    /// and only the one whose app is in place: `opened` is from when it started. The turn ends
    /// when this is dropped, or when the program ends for any reason.
    pub fn turn(&self, opened: Option<Stamp>) -> Result<Turn, String> {
        let is_in_place = || opened.is_some() && opened == self.opened();
        if !is_in_place() { return Err(changed().into()) }
        // A lock that just ended can be there a moment longer: in a program that is only starting.
        let held = (0..10).find_map(|_| self.hold().inspect_err(|_| std::thread::sleep(Duration::from_millis(20))).ok());
        let turn = held.map_or_else(|| self.hold(), Ok).map(Turn).map_err(|e| match e.kind() {
            // Someone else's unfinished one is there, and only they can clear it away.
            _ if self.is_of_another() => t("another user of this computer began to update BridgeCraft. When they open it once more, that is finished").to_owned(),
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => cant_change(),
            _ => t("another copy of BridgeCraft is doing that now").to_owned(),
        })?;
        if is_in_place() { Ok(turn) } else { Err(changed().into()) }
    }

    fn is_of_another(&self) -> bool { fs::symlink_metadata(self.beside()).is_ok_and(|m| !crate::attributes::is_ours(&m)) }

    /// The lock is inside our own folder, so that nobody else can hold it.
    fn hold(&self) -> io::Result<fs::File> {
        let beside = self.beside();
        if !fs::symlink_metadata(&beside).is_ok_and(|m| crate::attributes::is_only_ours(&m)) {
            if fsutil::is_taken(&beside) { fs::remove_dir_all(&beside).or_else(|_| fs::remove_file(&beside))? }
            private_folder().create(&beside)?;
        }
        let mut how = fs::OpenOptions::new();
        crate::attributes::for_us_only(how.write(true).create(true).truncate(false));
        let lock = how.open(beside.join(LOCK))?;
        lock.try_lock()?;
        // Whoever had it before may just have cleared it away.
        if Some(lock.metadata()?.modified()?) != stamp(&beside.join(LOCK)).and_then(|s| s.1) { return Err(io::ErrorKind::WouldBlock.into()) }
        Ok(lock)
    }

    /// Unpacks the new version and puts it in place. If that fails, nothing has changed.
    pub fn install(&self, _: &Turn, offer: &Offer, package: &[u8], keys: &Keys) -> Result<(), String> {
        // These very bytes are what is unpacked, so nothing can change them in between.
        offer.check(package, keys)?;
        self.unpack(package).inspect_err(|_| self.clear()).and_then(|_| self.swap_in()).map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => cant_change(),
            io::ErrorKind::StorageFull => t("There isn't enough room on this disk").into(),
            io::ErrorKind::Unsupported => format!("BridgeCraft can't replace itself on this kind of disk. {BY_HAND}, or move it to your Mac's own disk"),
            _ => tr!("The new version couldn't be put in place: {why}", why = e),
        })
    }

    fn unpack(&self, package: &[u8]) -> io::Result<()> {
        let new = self.beside().join(NEW);
        // From an update that was cut short. The copy that asks is in place and runs, so nobody needs it.
        for left in [&new, &self.beside().join(OLD)] {
            if fsutil::is_taken(left) { fs::remove_dir_all(left).map_err(|e| io::Error::other(tr!("close other windows of BridgeCraft first ({why})", why = e)))? }
        }
        private_folder().create(&new)?;
        archive::unpack(package, &new, |f| self.belongs(f))?;
        if self.needed().iter().all(|n| new.join(n).is_file()) { Ok(()) } else { Err(io::Error::other(t("a program is missing"))) }
    }

    /// Puts what was unpacked in place, and keeps what was there. At every moment there is
    /// a whole program under each name, also if this is cut short.
    pub fn swap_in(&self) -> io::Result<()> {
        let new = self.beside().join(NEW);
        let Place::Folder(_) = self else { return self.exchange().inspect_err(|_| self.clear()) };
        private_folder().recursive(true).create(self.beside().join(OLD))?;
        let mut done = vec![];
        for name in names(&new)? {
            if let Err(e) = self.put(NEW, &name, OLD) {
                if self.put_back(&done).is_ok() { self.clear() }
                return Err(e);
            }
            done.push(name);
        }
        Ok(())
    }

    /// Undoes `swap_in`. Only for who did that, in the same turn.
    pub fn swap_back(&self) -> io::Result<()> {
        if let Place::App(_) = self { return self.exchange() }
        self.put_back(&names(&self.beside().join(OLD))?)
    }
    fn put_back(&self, names: &[OsString]) -> io::Result<()> { names.iter().try_for_each(|n| self.put(OLD, n, NEW)) }

    /// Gives a file from one of our folders its place in the app's, and keeps what was there in the other.
    fn put(&self, from: &str, name: &OsStr, kept: &str) -> io::Result<()> {
        let (Place::App(app) | Place::Folder(app)) = self;
        let (new, at, kept) = (self.beside().join(from).join(name), app.join(name), self.beside().join(kept).join(name));
        if !fsutil::is_taken(&at) { return fsutil::rename_new(&new, &at) }
        // From a time that was cut short right here.
        fsutil::remove_if_there(&kept)?;
        crate::attributes::swap_and_keep(&new, &at, &kept)
    }
    fn exchange(&self) -> io::Result<()> {
        let (Place::App(app) | Place::Folder(app)) = self;
        crate::attributes::exchange(&self.beside().join(NEW).join(APP), app)
    }

    /// Clears away what an update left. For the version that is in place, once it has shown its
    /// window: until then the one before it stays.
    pub fn tidy(&self, opened: Option<Stamp>) {
        if !fsutil::is_taken(&self.beside()) { return }
        let Ok(turn) = self.turn(opened) else { return };
        self.clear();
        drop(turn);
        // Some disks keep a file that is still open, such as the lock.
        let _ = fs::remove_dir(self.beside());
    }
    /// On Windows an old program that still runs stays. The next start tries again.
    fn clear(&self) { let _ = fs::remove_dir_all(self.beside()); }

    /// Starts the version that was put in place and waits until it says that it runs. If it
    /// doesn't, the one before it comes back.
    pub fn start(&self, _: &Turn, version: Version, open: &Path, home: &Path, patience: Duration) -> Result<(), String> {
        let mark = started(home);
        let went = fsutil::remove_if_there(&mark).and_then(|_| {
            Command::new(self.exe()).arg(UPDATED).arg(open).env("BRIDGECRAFT_HOME", home).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
        });
        if went.is_ok_and(|child| runs_well(child, &mark, version, patience)) { return Ok(()) }
        let back = self.swap_back().inspect(|_| self.clear());
        Err(match back {
            Ok(()) => tr!("Version {version} didn't start, so the one you have stays", version),
            Err(e) => tr!("Version {version} didn't start, and the one before it couldn't be put back from {folder}: {why}", version, folder = fsutil::name_of(&self.beside()), why = e),
        })
    }
}
fn changed() -> &'static str { t("another version was put in its place since this window opened. Close it and open BridgeCraft again") }
/// For a copy that can't replace itself.
pub const BY_HAND: &str = "Download the new version and install it like the first time";
fn cant_change() -> String { format!("You can't change the folder BridgeCraft is in. {BY_HAND}") }

/// See `Place::turn`.
pub struct Turn(#[allow(dead_code)] fs::File);

/// Where a new version says that it runs.
pub fn started(home: &Path) -> PathBuf { home.join("updates/started") }

fn runs_well(mut child: Child, mark: &Path, version: Version, patience: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < patience {
        if !matches!(child.try_wait(), Ok(None)) { return false }
        if files::read(mark, 100).is_ok_and(|v| v == version.to_string().as_bytes()) { return true }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

/// The files in a folder, with the app last.
fn names(folder: &Path) -> io::Result<Vec<OsString>> {
    let mut all: Vec<_> = fs::read_dir(folder)?.collect::<io::Result<Vec<_>>>()?.into_iter().map(|f| f.file_name()).collect();
    all.sort_by_key(|n| n == EXE);
    Ok(all)
}
/// Only this person may look inside, or put something there.
fn private_folder() -> DirBuilder {
    #[allow(unused_mut)]
    let mut b = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b
}

/// Only one window of a library at a time looks, fetches or installs. The turn ends when this
/// is dropped, or when the program ends for any reason.
pub fn turn(home: &Path) -> Option<fs::File> {
    let folder = home.join("updates");
    private_folder().recursive(true).create(&folder).ok()?;
    let mut how = fs::OpenOptions::new();
    crate::attributes::for_us_only(how.write(true).create(true).truncate(true));
    let lock = how.open(folder.join("lock")).ok()?;
    lock.try_lock().ok().map(|_| lock)
}
