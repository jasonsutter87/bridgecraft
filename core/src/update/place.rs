//! Where this copy of BridgeCraft is, and putting another version there. The new one
//! is unpacked beside it first, so that only names have to change. The old one is kept
//! until the new one has started well, and comes back if it doesn't.
use super::{archive, Keys, Offer, Version};
use crate::{files, fsutil};
use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const APP: &str = "BridgeCraft.app";
/// Goes last, so that the app is only the new one once everything else is.
const EXE: &str = "BridgeCraft.exe";
const SERVER: &str = "bridgecraft-mcp";
/// Beside the app: first it holds the new version, and after the swap the old one.
const BESIDE: &str = ".BridgeCraft-update";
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

    /// Unpacks the new version and puts it in place. If that fails, nothing has changed.
    pub fn install(&self, offer: &Offer, package: &[u8], keys: &Keys) -> Result<(), String> {
        // These very bytes are what is unpacked, so nothing can change them in between.
        offer.check(package, keys)?;
        let new = self.beside();
        let done = self.unpack(&new, package).and_then(|_| self.exchange());
        if done.is_err() { let _ = fs::remove_dir_all(&new); }
        done.map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => format!("You can't change the folder BridgeCraft is in. {BY_HAND}"),
            io::ErrorKind::StorageFull => "There isn't enough room on this disk".into(),
            _ => format!("The new version couldn't be put in place: {e}"),
        })
    }

    fn unpack(&self, to: &Path, package: &[u8]) -> io::Result<()> {
        if fsutil::is_taken(to) { fs::remove_dir_all(to)? }
        private_folder().create(to)?;
        archive::unpack(package, to, |f| self.belongs(f))?;
        if self.needed().iter().all(|n| to.join(n).is_file()) { Ok(()) } else { Err(io::Error::other("a program is missing")) }
    }

    /// Swaps the version in use with the one beside it. Doing it again brings the first one back.
    pub fn exchange(&self) -> io::Result<()> {
        match self {
            Place::App(a) => exchange_apps(&self.beside().join(APP), a),
            Place::Folder(f) => exchange_files(&self.beside(), f),
        }
    }

    /// Clears away what an update left. Only for whoever holds the turn, see `turn`.
    pub fn tidy(&self) {
        let old = self.beside();
        // On Windows an old program that still runs stays. The next start tries again.
        if fsutil::is_taken(&old) { let _ = fs::remove_dir_all(old); }
    }

    /// Starts the version that was put in place and waits until it says that it runs. If it
    /// doesn't, the one before it comes back.
    pub fn start(&self, version: Version, open: &Path, home: &Path, patience: Duration) -> Result<(), String> {
        let mark = started(home);
        let went = fsutil::remove_if_there(&mark).and_then(|_| {
            Command::new(self.exe()).arg(UPDATED).arg(open).env("BRIDGECRAFT_HOME", home).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
        });
        let ok = went.is_ok_and(|child| runs_well(child, &mark, version, patience));
        if ok { return Ok(()) }
        let back = self.exchange();
        if back.is_ok() { self.tidy() }
        Err(match back {
            Ok(()) => format!("Version {version} didn't start, so the one you have stays"),
            Err(e) => format!("Version {version} didn't start, and the one before it couldn't be put back from {}: {e}", fsutil::name_of(&self.beside())),
        })
    }
}
const BY_HAND: &str = "Download the new version and install it like the first time";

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

/// Windows can't replace a program that runs, but lets it have another name.
fn exchange_files(new: &Path, old: &Path) -> io::Result<()> {
    let mut names = fs::read_dir(new)?.collect::<io::Result<Vec<_>>>()?.into_iter().filter(|f| f.path().is_file()).map(|f| f.file_name()).collect::<Vec<_>>();
    names.sort_by_key(|n| n == EXE);
    for (n, name) in names.iter().enumerate() {
        let Err(e) = exchange_file(&new.join(name), &old.join(name)) else { continue };
        for name in names[..n].iter().rev() { let _ = exchange_file(&new.join(name), &old.join(name)); }
        return Err(e);
    }
    Ok(())
}
/// If only one of the two has the file, it goes to the other.
fn exchange_file(new: &Path, old: &Path) -> io::Result<()> {
    if !fsutil::is_taken(old) { return fsutil::rename_new(new, old) }
    if !fsutil::is_taken(new) { return fsutil::rename_new(old, new) }
    let aside = { let mut n = new.as_os_str().to_owned(); n.push(".aside"); PathBuf::from(n) };
    fsutil::rename_new(old, &aside)?;
    let done = fsutil::rename_new(new, old).and_then(|_| fsutil::rename_new(&aside, new).inspect_err(|_| { let _ = fsutil::rename_new(old, new); }));
    if done.is_err() { let _ = fsutil::rename_new(&aside, old); }
    done
}

/// Only this person may look inside, or put something there.
fn private_folder() -> DirBuilder {
    #[allow(unused_mut)]
    let mut b = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b
}

/// Only one window at a time fetches, installs or clears away. The turn ends when this
/// is dropped, or when the program ends for any reason.
pub fn turn(home: &Path) -> Option<fs::File> {
    let folder = home.join("updates");
    private_folder().recursive(true).create(&folder).ok()?;
    let mut how = fs::OpenOptions::new();
    crate::attributes::for_us_only(how.write(true).create(true).truncate(true));
    let lock = how.open(folder.join("lock")).ok()?;
    lock.try_lock().ok().map(|_| lock)
}
