//! "Open in": finds installed Craft and Adobe apps and passes files to them.
use crate::entry::ext_of;
#[cfg(unix)]
use crate::entry::Kind;
use crate::{disk, files};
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

fn list(d: &Path) -> Vec<PathBuf> { disk::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect() }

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
        if !disk::is_dir(&dir) || !known(&name) { continue }
        let own = format!("{name}.exe");
        let program = PROGRAMS.iter().copied().chain([own.as_str()]).map(|p| dir.join(p)).find(|p| disk::is_file(p));
        if let Some(path) = program { found.push(App { name, path }) }
    }
    sorted(found)
}

/// Linux: a program with a known name, in any case, in each folder and one folder down.
/// Only the whole name counts: `photocraft-cli` and `photocraft.png` are something else.
pub fn find_linux(roots: &[PathBuf]) -> Vec<App> {
    let mut found = Vec::new();
    for p in roots.iter().flat_map(|r| list(r)) {
        for c in if disk::is_dir(&p) { list(&p) } else { vec![p] } {
            let file = c.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            let name = file.strip_suffix(".appimage").unwrap_or(&file);
            let Some(app) = APPS.iter().find(|a| a.to_lowercase() == name) else { continue };
            if can_run(&c) { found.push(App { name: app.to_string(), path: c }) }
        }
    }
    sorted(found)
}

#[cfg(unix)]
fn can_run(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
#[cfg(not(unix))]
fn can_run(p: &Path) -> bool { disk::is_file(p) }

/// The Craft and Adobe apps on this computer.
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
    if cfg!(target_os = "linux") {
        let own = var("HOME").map(|h| h.join(".local"));
        let own = own.iter().flat_map(|l| [l.join("bin"), l.join("opt")]);
        return find_linux(&own.chain(["/usr/local/bin".into(), "/usr/bin".into()]).collect::<Vec<_>>());
    }
    vec![]
}

/// A small program that Photoshop makes from an action (File > Automate > Create Droplet).
/// It runs the action on the files it is given. Nothing tells it from other programs, so
/// the person says which ones to use.
pub fn droplet(path: &Path) -> Option<App> {
    let fits = if cfg!(target_os = "macos") { ext_of(path) == "app" && disk::is_dir(path) } else { cfg!(windows) && ext_of(path) == "exe" && disk::is_file(path) };
    fits.then(|| App { name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), path: path.into() })
}

pub fn open(app: &App, files: &[PathBuf]) -> Result<(), String> {
    if cfg!(target_os = "macos") {
        let at_start = takes_files_at_start(app);
        if at_start && is_running(app) { return Err(format!("{0} is open already, and only takes files when it starts. Close {0} and try again, or drag the files into it", app.name)) }
        return run(&mut mac_command(app, files, at_start))
    }
    start(Command::new(&app.path).args(files))
}

/// FilmCraft doesn't hear it when the Mac passes it a file, but it reads the files it is started with.
fn takes_files_at_start(app: &App) -> bool { app.name == "FilmCraft" }

fn mac_command(app: &App, files: &[PathBuf], at_start: bool) -> Command {
    let mut c = Command::new("/usr/bin/open");
    c.arg("-a").arg(&app.path).args(at_start.then_some("--args")).args(files);
    c
}

/// By the name of its program, which is the app's own.
fn is_running(app: &App) -> bool { Command::new("/usr/bin/pgrep").arg("-x").arg(&app.name).output().is_ok_and(|o| o.status.success()) }

/// Opens files in whatever app the system uses for them.
pub fn open_default(files: &[PathBuf]) -> Result<(), String> { system::open_default(files) }

/// What a double-click may run rather than show. Shortcuts and web addresses are
/// here too, since they can lead to a program.
#[cfg(windows)]
const PROGRAMS: &[&str] = &[
    "exe", "com", "scr", "pif", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "ws", "wsf", "wsh", "wsc", "sct", "hta", "msi", "msp", "msu",
    "msix", "msixbundle", "appx", "appxbundle", "appinstaller", "application", "appref-ms", "cpl", "msc", "gadget", "reg", "inf", "scf", "xll",
    "chm", "jar", "jnlp", "py", "pyc", "pyo", "pyw", "pyz", "pyzw", "rb", "pl", "sh", "tcl", "ps1xml", "psc1", "mst", "vsto", "ppkg", "shb", "shs",
    "theme", "themepack", "deskthemepack", "rdp", "iso", "img", "vhd", "vhdx", "lnk", "url", "website", "settingcontent-ms", "library-ms", "searchconnector-ms", "search-ms", "diagcab",
];
#[cfg(target_os = "macos")]
const PROGRAMS: &[&str] = &[
    "command", "tool", "terminal", "term", "sh", "bash", "zsh", "csh", "ksh", "tcl", "dylib", "app", "pkg", "mpkg", "workflow", "action", "shortcut", "scptd", "jar", "jnlp", "py", "pyw",
    "prefpane", "saver", "qlgenerator", "mobileconfig", "configprofile", "webloc", "url", "fileloc", "inetloc", "ftploc", "afploc",
];
#[cfg(not(any(windows, target_os = "macos")))]
const PROGRAMS: &[&str] = &["desktop", "appimage", "run", "bin", "out", "sh", "bash", "zsh", "csh", "ksh", "tcl", "py", "pl", "rb", "jar", "jnlp", "deb", "rpm", "snap", "flatpak", "flatpakref", "flatpakrepo", "exe", "msi", "url"];

/// Documents that `Kind` doesn't name. Camera, USB and network disks often mark all
/// files as programs, and these shouldn't raise a question there.
#[cfg(unix)]
const OTHER_DOCUMENTS: &[&str] = &[
    "zip", "7z", "gz", "tar", "rar", "doc", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf", "csv", "json", "xml", "htm", "html", "css", "epub",
    "pages", "numbers", "key", "xmp", "log", "srt", "ttf", "otf", "cube", "eps", "jp2", "heif",
];
/// What the Adobe apps run when they are given it.
const SCRIPTS: &[&str] = &["jsx", "jsxbin", "jsxinc", "js", "psjs", "vbs", "scpt", "applescript"];

/// Whether sending this file to a creative app could run something.
pub fn may_run_in_app(path: &Path) -> bool {
    let real = disk::canonicalize(path).unwrap_or_else(|_| path.into());
    [path, &real].into_iter().any(|p| SCRIPTS.contains(&ending(p).as_str())) || may_run(path)
}

/// The ending without the dots and spaces after it, which some systems pass over.
fn ending(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    ext_of(Path::new(name))
}

/// Whether opening this file could run something, so the person should be asked first.
pub fn may_run(path: &Path) -> bool {
    let real = disk::canonicalize(path).unwrap_or_else(|_| path.into());
    [path, &real].into_iter().any(|p| PROGRAMS.contains(&ending(p).as_str()) || system::is_program(p)) || is_alias(&real)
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
    use windows::Win32::UI::Shell::{AssocIsDangerous, ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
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

    /// Windows also passes over dots and spaces at the end of a name, and keeps its own list of types.
    pub fn is_program(p: &Path) -> bool {
        if ext_of(p).is_empty() || p.to_string_lossy().ends_with([' ', '.']) { return true }
        // SAFETY: the name is a live, zero-ended string.
        unsafe { AssocIsDangerous(&HSTRING::from(format!(".{}", ext_of(p)))) }.as_bool()
    }
    pub fn marked_as_alias(_: &Path) -> bool { false }
}

#[cfg(unix)]
mod system {
    use super::*;

    pub fn open_default(files: &[PathBuf]) -> Result<(), String> {
        if cfg!(target_os = "macos") { return run(Command::new("/usr/bin/open").args(files)) }
        files.iter().try_for_each(|f| start(Command::new("xdg-open").arg(f)))
    }

    /// Marked as a program, and not a document by its exact ending: with a space
    /// after it, `.jpg` is none.
    pub fn is_program(p: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        let document = Kind::of(p) != Kind::Other || OTHER_DOCUMENTS.contains(&ext_of(p).as_str());
        !document && p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }

    /// In the Finder's own notes on a file: bytes 8 and 9 are flags.
    pub fn marked_as_alias(p: &Path) -> bool {
        const IS_ALIAS: u8 = 0x80;
        cfg!(target_os = "macos") && xattr::get(p, "com.apple.FinderInfo").ok().flatten().is_some_and(|i| i.get(8).is_some_and(|f| f & IS_ALIAS != 0))
    }
}

/// No page may start a program.
#[cfg(target_arch = "wasm32")]
mod system {
    use super::*;
    pub fn open_default(_: &[PathBuf]) -> Result<(), String> { Err("A page can't open files in other apps. The desktop app does".into()) }
    pub fn is_program(_: &Path) -> bool { false }
    pub fn marked_as_alias(_: &Path) -> bool { false }
}

#[cfg_attr(windows, allow(dead_code))] // only the Mac has such a helper
/// Waits for a short-lived helper and reports what it says went wrong.
fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}

/// Starts a program and leaves it running. It gets no input or output of ours:
/// for the assistant's server, those carry the conversation.
fn start(cmd: &mut Command) -> Result<(), String> {
    #[cfg(windows)]
    {
        // Our choice that Windows asks no questions about empty drives is for this app alone.
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows::Win32::System::Threading::CREATE_DEFAULT_ERROR_MODE.0);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filmcraft_is_started_with_its_files() {
        let words = |name: &str| {
            let app = App { name: name.into(), path: "/A.app".into() };
            mac_command(&app, &["/v 1.mp4".into()], takes_files_at_start(&app)).get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        assert_eq!(words("FilmCraft"), ["-a", "/A.app", "--args", "/v 1.mp4"]);
        assert_eq!(words("PhotoCraft"), ["-a", "/A.app", "/v 1.mp4"]);
    }
    #[cfg(unix)]
    #[test]
    fn linux_apps_are_programs_with_the_whole_name() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let make = |name: &str, mode: u32| {
            let p = d.path().join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "x").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
            p
        };
        let (photo, film) = (make("opt/photo/photocraft", 0o755), make("bin/FilmCraft.AppImage", 0o755));
        for n in ["opt/photo/photocraft.png", "opt/photo/photocraft-cli", "opt/light/lightcraft.desktop", "opt/light/lightcraft.svg"] { make(n, 0o755); }
        make("bin/effectcraft", 0o644);
        let found = find_linux(&[d.path().join("bin"), d.path().join("opt"), d.path().join("missing")]);
        assert_eq!(found, [App { name: "FilmCraft".into(), path: film }, App { name: "PhotoCraft".into(), path: photo }]);
    }
    #[test]
    fn a_script_for_a_creative_app_is_known() {
        for n in ["a.jsx", "a.JSXBIN", "a.js", "a.jsx "] { assert!(may_run_in_app(Path::new(n)), "{n}") }
        for n in ["a.psd", "a.jpg", "a.aep", "jsx.png"] { assert!(!may_run_in_app(Path::new(n)), "{n}") }
    }
    #[test]
    fn what_a_double_click_would_run_is_known() {
        let d = tempfile::tempdir().unwrap();
        let make = |name: &str| { let p = d.path().join(name); std::fs::write(&p, "x").unwrap(); p };
        for n in ["a.jpg", "b.PSD", "c.pdf", "d.txt", "e.zip", "f.command.jpg", "g,h.mp4"] { assert!(!may_run(&make(n)), "{n}") }
        let here: &[&str] = if cfg!(windows) { &["a.exe", "a.CMD", "a.jpg.lnk", "a.js", "a", "a.pyc", "a.theme", "a.vhdx", "a.hta", "a.ade"] } else if cfg!(target_os = "macos") { &["a.command", "a.TOOL", "a.pkg", "a.webloc", "a.tcl", "a.term", "a.dylib", "a.command ", "a.command. ."] } else { &["a.desktop", "a.AppImage", "a.sh", "a.zsh", "a.out", "a.flatpak", "a.sh "] };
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
            // A disk that marks everything asks only about what isn't a document.
            let marked = |name: &str| { let p = make(name); std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o777)).unwrap(); may_run(&p) };
            for n in ["m.jpg", "m.CR3", "m.heic", "m.psd", "m.mov", "m.pdf", "m.zip", "m.xlsx", "m.xmp"] { assert!(!marked(n), "{n}") }
            for n in ["m.jpg ", "m.jpg.", "m.xyz", "m"] { assert!(marked(n), "{n:?}") }
            symlink(d.path().join(here[0]), d.path().join("holiday.jpg")).unwrap();
            assert!(may_run(&d.path().join("holiday.jpg")), "a link to a program");
        }
    }
}
