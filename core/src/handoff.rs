//! "Open in": finds installed Craft and Adobe apps and passes files to them.
use crate::entry::ext_of;
use crate::files;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Names to look for. Adobe adds the year, so these match as prefixes.
pub const APPS: [&str; 8] = [
    "PhotoCraft", "LightCraft", "EffectCraft", "FilmCraft",
    "Adobe Photoshop", "Adobe Lightroom", "Adobe After Effects", "Adobe Premiere Pro",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App { pub name: String, pub path: PathBuf }

fn list(d: &Path) -> Vec<PathBuf> { std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect() }

/// True for a known app name, with or without a year or "Classic"/"CC" after it.
fn known(name: &str) -> bool {
    APPS.iter().any(|a| name.strip_prefix(a).is_some_and(|rest| {
        rest.split_whitespace().all(|w| w == "Classic" || w == "CC" || w.chars().all(|c| c.is_ascii_digit()))
            && (rest.is_empty() || rest.starts_with(' '))
    }))
}

fn sorted(mut v: Vec<App>) -> Vec<App> {
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v.dedup_by(|a, b| a.name == b.name);
    v
}

/// Mac: looks in each root and one folder down, where Adobe installs.
pub fn find_mac(roots: &[PathBuf]) -> Vec<App> {
    let is_app = |p: &Path| p.extension().is_some_and(|e| e == "app");
    let mut found = Vec::new();
    for p in roots.iter().flat_map(|r| list(r)) {
        for c in if is_app(&p) { vec![p] } else { list(&p) } {
            let name = c.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            if is_app(&c) && known(&name) { found.push(App { name, path: c }) }
        }
    }
    sorted(found)
}

/// Windows: a program folder with a known name, and the program inside it.
/// Adobe's program names don't always match the folder, so those are listed.
pub fn find_windows(roots: &[PathBuf]) -> Vec<App> {
    const PROGRAMS: [&str; 5] = ["Photoshop.exe", "Lightroom.exe", "Support Files/AfterFX.exe", "Adobe Premiere Pro.exe", "lightroom.exe"];
    let mut found = Vec::new();
    for dir in roots.iter().flat_map(|r| list(r)) {
        let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !dir.is_dir() || !known(&name) { continue }
        let own = format!("{name}.exe");
        let program = PROGRAMS.iter().copied().chain([own.as_str()]).map(|p| dir.join(p)).find(|p| p.is_file());
        if let Some(path) = program { found.push(App { name, path }) }
    }
    sorted(found)
}

/// The Craft and Adobe apps on this computer. Linux isn't covered yet.
pub fn installed() -> Vec<App> {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        let home = var("HOME").map(|h| h.join("Applications"));
        return find_mac(&[Some("/Applications".into()), home].into_iter().flatten().collect::<Vec<_>>());
    }
    if cfg!(windows) {
        let files = var("ProgramFiles");
        let own = var("LOCALAPPDATA").map(|d| d.join("Programs"));
        return find_windows(&[files.clone().map(|f| f.join("Adobe")), files, own].into_iter().flatten().collect::<Vec<_>>());
    }
    vec![]
}

pub fn open(app: &App, files: &[PathBuf]) -> Result<(), String> {
    if cfg!(target_os = "macos") { return run(Command::new("/usr/bin/open").arg("-a").arg(&app.path).args(files)) }
    start(Command::new(&app.path).args(files))
}

/// Opens files in whatever app the system uses for them.
pub fn open_default(files: &[PathBuf]) -> Result<(), String> { system::open_default(files) }

/// What a double-click may run rather than show. Shortcuts and web addresses are
/// here too, since they can lead to a program.
#[cfg(windows)]
const PROGRAMS: &[&str] = &[
    "exe", "com", "scr", "pif", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "ws", "wsf", "wsh", "wsc", "sct", "hta", "msi", "msp", "msu",
    "msix", "msixbundle", "appx", "appxbundle", "appinstaller", "application", "appref-ms", "cpl", "msc", "gadget", "reg", "inf", "scf", "xll",
    "chm", "jar", "jnlp", "py", "pyw", "pyz", "rb", "pl", "lnk", "url", "website", "settingcontent-ms", "library-ms", "search-ms", "diagcab",
];
#[cfg(target_os = "macos")]
const PROGRAMS: &[&str] = &[
    "command", "tool", "terminal", "sh", "bash", "zsh", "csh", "app", "pkg", "mpkg", "workflow", "action", "shortcut", "scptd", "jar", "jnlp", "py", "pyw",
    "prefpane", "saver", "qlgenerator", "mobileconfig", "configprofile", "webloc", "url", "fileloc", "inetloc", "ftploc", "afploc",
];
#[cfg(not(any(windows, target_os = "macos")))]
const PROGRAMS: &[&str] = &["desktop", "appimage", "run", "bin", "sh", "bash", "py", "pl", "rb", "jar", "jnlp", "deb", "rpm", "snap", "flatpakref", "exe", "msi", "url"];

/// Whether opening this file could run something, so the person should be asked first.
pub fn may_run(path: &Path) -> bool {
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.into());
    [path, &real].into_iter().any(|p| PROGRAMS.contains(&ext_of(p).as_str()) || system::runs_without_ending(p)) || is_alias(&real)
}

/// A Finder alias can have any name, and leads to something else.
pub fn is_alias(path: &Path) -> bool {
    let mut b = vec![];
    let read = files::open(path).and_then(|f| f.take(12).read_to_end(&mut b)).is_ok();
    (read && b.starts_with(b"book") && b.ends_with(b"mark")) || system::marked_as_alias(path)
}

/// The shell doesn't take the `\\?\` form that `canonicalize` gives.
#[cfg(windows)]
pub(crate) fn plain(path: &Path) -> String {
    let p = path.to_string_lossy();
    p.strip_prefix(r"\\?\UNC\").map(|r| format!(r"\\{r}")).or_else(|| p.strip_prefix(r"\\?\").map(str::to_owned)).unwrap_or_else(|| p.into_owned())
}

#[cfg(windows)]
mod system {
    use super::*;
    use crate::icons::Session;
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use std::time::Duration;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    /// The same request a double-click in Explorer makes. The name is handed over
    /// as it is: a command line would be split up at commas and spaces.
    fn double_click(file: &Path) -> Result<(), String> {
        let name = HSTRING::from(plain(file));
        let folder = HSTRING::from(file.parent().map(plain).unwrap_or_default());
        let mut ask = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC,
            lpFile: PCWSTR(name.as_ptr()), lpDirectory: PCWSTR(folder.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default()
        };
        // SAFETY: the size is right, both names live until after the call, and all else is empty.
        unsafe { ShellExecuteExW(&mut ask) }.map_err(|e| e.message())
    }

    /// On a thread of its own, because Windows may ask the person which app to use
    /// and the window shouldn't freeze meanwhile.
    pub fn open_default(files: &[PathBuf]) -> Result<(), String> {
        const PATIENCE: Duration = Duration::from_secs(3);
        let (files, (tell, told)) = (files.to_vec(), channel());
        std::thread::spawn(move || {
            let _shell = Session::start();
            let _ = tell.send(files.iter().try_for_each(|f| double_click(f)));
        });
        match told.recv_timeout(PATIENCE) {
            Ok(done) => done,
            Err(RecvTimeoutError::Timeout) => Ok(()),
            Err(RecvTimeoutError::Disconnected) => Err("Windows couldn't open it".into()),
        }
    }

    /// Windows also passes over dots and spaces at the end of a name.
    pub fn runs_without_ending(p: &Path) -> bool { ext_of(p).is_empty() || p.to_string_lossy().ends_with([' ', '.']) }
    pub fn marked_as_alias(_: &Path) -> bool { false }
}

#[cfg(unix)]
mod system {
    use super::*;

    pub fn open_default(files: &[PathBuf]) -> Result<(), String> {
        if cfg!(target_os = "macos") { return run(Command::new("/usr/bin/open").args(files)) }
        files.iter().try_for_each(|f| start(Command::new("xdg-open").arg(f)))
    }

    /// A file with no ending runs if it is marked as a program.
    pub fn runs_without_ending(p: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        ext_of(p).is_empty() && p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }

    /// In the Finder's own notes on a file: bytes 8 and 9 are flags.
    pub fn marked_as_alias(p: &Path) -> bool {
        const IS_ALIAS: u8 = 0x80;
        cfg!(target_os = "macos") && xattr::get(p, "com.apple.FinderInfo").ok().flatten().is_some_and(|i| i.get(8).is_some_and(|f| f & IS_ALIAS != 0))
    }
}

#[cfg_attr(windows, allow(dead_code))] // only the Mac has such a helper
/// Waits for a short-lived helper and reports what it says went wrong.
fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}

/// Starts a program and leaves it running. It gets no input or output of ours:
/// for the assistant's server, those carry the conversation.
fn start(cmd: &mut Command) -> Result<(), String> { cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop).map_err(|e| e.to_string()) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_a_double_click_would_run_is_known() {
        let d = tempfile::tempdir().unwrap();
        let make = |name: &str| { let p = d.path().join(name); std::fs::write(&p, "x").unwrap(); p };
        for n in ["a.jpg", "b.PSD", "c.pdf", "d.txt", "e.zip", "f.command.jpg", "g,h.mp4"] { assert!(!may_run(&make(n)), "{n}") }
        let here: &[&str] = if cfg!(windows) { &["a.exe", "a.CMD", "a.jpg.lnk", "a.js", "a"] } else if cfg!(target_os = "macos") { &["a.command", "a.TOOL", "a.pkg", "a.webloc"] } else { &["a.desktop", "a.AppImage", "a.sh"] };
        for n in here { assert!(may_run(&make(n)), "{n}") }
        std::fs::write(d.path().join("alias.jpg"), b"book\0\0\0\0mark\0\0\0\0").unwrap();
        assert!(may_run(&d.path().join("alias.jpg")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::{symlink, PermissionsExt};
            let bare = make("README");
            assert!(!may_run(&bare));
            std::fs::set_permissions(&bare, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(may_run(&bare));
            symlink(d.path().join(here[0]), d.path().join("holiday.jpg")).unwrap();
            assert!(may_run(&d.path().join("holiday.jpg")), "a link to a program");
        }
    }
}
