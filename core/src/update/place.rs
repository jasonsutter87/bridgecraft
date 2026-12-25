//! Where this copy of BridgeCraft is, and putting another version there. The new one
//! is unpacked beside it first, so that only names have to change. The old one is kept
//! until the new one has shown that it runs, and comes back if it doesn't.
use super::{archive, Keys, Offer, Version};
use crate::{files, fsutil};
use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const APP: &str = "BridgeCraft.app";
const EXE: &str = "BridgeCraft.exe";
const SERVER: &str = "bridgecraft-mcp";
/// Beside the app, for the new version and then for the old one.
const BESIDE: &str = ".BridgeCraft-update";
/// In there: what comes in, what went out, and a note while nobody knows yet whether the new one runs.
const NEW: &str = "new";
const OLD: &str = "old";
const UNPROVEN: &str = "unproven";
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

    /// Only one copy at a time changes what is here, whoever runs it and whatever their library.
    /// Ends when this is dropped, or when the program ends for any reason.
    pub fn turn(&self) -> Result<Turn, String> {
        let (around, lock) = (self.beside().parent().map(Path::to_owned).unwrap_or_default(), format!("{BESIDE}.lock"));
        let hold = || crate::attributes::hold_folder(&around, &lock);
        // A lock that just ended can be there a moment longer: in a program that is only starting, or still closing on Windows.
        let held = (0..10).find_map(|_| hold().inspect_err(|_| std::thread::sleep(Duration::from_millis(20))).ok());
        held.map_or_else(hold, Ok).map(Turn).map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => cant_change(),
            _ => "another copy of BridgeCraft is doing that now".into(),
        })
    }

    /// Unpacks the new version and puts it in place. If that fails, nothing has changed.
    pub fn install(&self, _: &Turn, offer: &Offer, package: &[u8], keys: &Keys) -> Result<(), String> {
        // These very bytes are what is unpacked, so nothing can change them in between.
        offer.check(package, keys)?;
        let done = self.swap_back().and_then(|_| self.unpack(package)).and_then(|_| self.swap_in(offer.version));
        // If even the way back failed, what is there may be all there is.
        if done.is_err() && self.swap_back().is_ok() { let _ = fs::remove_dir_all(self.beside()); }
        done.map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => cant_change(),
            io::ErrorKind::StorageFull => "There isn't enough room on this disk".into(),
            _ => format!("The new version couldn't be put in place: {e}"),
        })
    }

    fn unpack(&self, package: &[u8]) -> io::Result<()> {
        let (beside, new) = (self.beside(), self.beside().join(NEW));
        if fsutil::is_taken(&beside) { fs::remove_dir_all(&beside).map_err(|e| io::Error::other(format!("close other windows of BridgeCraft first ({e})")))? }
        private_folder().create(&beside)?;
        private_folder().create(&new)?;
        archive::unpack(package, &new, |f| self.belongs(f))?;
        if self.needed().iter().all(|n| new.join(n).is_file()) { Ok(()) } else { Err(io::Error::other("a program is missing")) }
    }

    /// Puts what was unpacked in place, and keeps what was there. At every moment there is
    /// a whole program under each name, also if this is cut short.
    pub fn swap_in(&self, version: Version) -> io::Result<()> {
        let (beside, app) = (self.beside(), match self { Place::App(a) | Place::Folder(a) => a });
        fsutil::replace_private(&beside.join(UNPROVEN), format!("{version} {}", id(app)?).as_bytes())?;
        if let Place::App(_) = self { return exchange_apps(&beside.join(NEW).join(APP), app) }
        let old = beside.join(OLD);
        if !old.is_dir() { private_folder().create(&old)? }
        for name in names(&beside.join(NEW))? { put(&beside.join(NEW).join(&name), &app.join(&name), &old.join(&name))? }
        Ok(())
    }

    /// Brings back the version before, if the one that is there hasn't shown yet that it runs.
    pub fn swap_back(&self) -> io::Result<()> {
        let beside = self.beside();
        let Some((_, was)) = self.unproven() else { return Ok(()) };
        match self {
            Place::App(app) => { let kept = beside.join(NEW).join(APP); if id(&kept).is_ok_and(|i| i == was) { exchange_apps(&kept, app)? } }
            Place::Folder(app) => for name in names(&beside.join(OLD)).unwrap_or_default() { put(&beside.join(OLD).join(&name), &app.join(&name), &beside.join(NEW).join(&name))? },
        }
        fs::remove_file(beside.join(UNPROVEN))
    }

    /// The version that was put in place without having run yet, and what tells the one before it.
    fn unproven(&self) -> Option<(Version, u64)> {
        let note = String::from_utf8(files::read(&self.beside().join(UNPROVEN), 100).ok()?).ok()?;
        let (version, id) = note.split_once(' ')?;
        Some((version.to_owned().try_into().ok()?, id.parse().ok()?))
    }

    /// Clears away what an update left. The way back stays until the version that was put in
    /// place, or a newer one, runs: `running` is this copy's own, once it has shown its window.
    pub fn tidy(&self, _: &Turn, running: Option<Version>) {
        if self.unproven().is_some_and(|(v, _)| running.is_none_or(|r| r < v)) { return }
        let beside = self.beside();
        // On Windows an old program that still runs stays. The next start tries again.
        if fsutil::is_taken(&beside) { let _ = fsutil::remove_if_there(&beside.join(UNPROVEN)); let _ = fs::remove_dir_all(beside); }
    }

    /// Starts the version that was put in place and waits until it says that it runs. If it
    /// doesn't, the one before it comes back.
    pub fn start(&self, turn: &Turn, version: Version, open: &Path, home: &Path, patience: Duration) -> Result<(), String> {
        let mark = started(home);
        let went = fsutil::remove_if_there(&mark).and_then(|_| {
            Command::new(self.exe()).arg(UPDATED).arg(open).env("BRIDGECRAFT_HOME", home).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
        });
        if went.is_ok_and(|child| runs_well(child, &mark, version, patience)) { let _ = fsutil::remove_if_there(&self.beside().join(UNPROVEN)); return Ok(()) }
        let back = self.swap_back();
        if back.is_ok() { self.tidy(turn, None) }
        Err(match back {
            Ok(()) => format!("Version {version} didn't start, so the one you have stays"),
            Err(e) => format!("Version {version} didn't start, and the one before it couldn't be put back from {}: {e}", fsutil::name_of(&self.beside())),
        })
    }
}
const BY_HAND: &str = "Download the new version and install it like the first time";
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

#[cfg(target_os = "macos")]
fn exchange_apps(new: &Path, old: &Path) -> io::Result<()> { crate::attributes::exchange(new, old) }
#[cfg(not(target_os = "macos"))]
fn exchange_apps(_: &Path, _: &Path) -> io::Result<()> { Err(io::ErrorKind::Unsupported.into()) }
/// Tells two folders of the same name apart, on a Mac, where they are swapped whole.
#[cfg(unix)]
fn id(folder: &Path) -> io::Result<u64> { fs::metadata(folder).map(|m| std::os::unix::fs::MetadataExt::ino(&m)) }
#[cfg(not(unix))]
fn id(_: &Path) -> io::Result<u64> { Ok(0) }

/// The files in a folder, with the app last.
fn names(folder: &Path) -> io::Result<Vec<std::ffi::OsString>> {
    let mut all: Vec<_> = fs::read_dir(folder)?.collect::<io::Result<Vec<_>>>()?.into_iter().map(|f| f.file_name()).collect();
    all.sort_by_key(|n| n == EXE);
    Ok(all)
}
/// Gives `new` the name `at`, and what was there the name `kept`.
fn put(new: &Path, at: &Path, kept: &Path) -> io::Result<()> {
    if !fsutil::is_taken(at) { return fsutil::rename_new(new, at) }
    // From a time that was cut short right here.
    fsutil::remove_if_there(kept)?;
    crate::attributes::swap_and_keep(new, at, kept)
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
