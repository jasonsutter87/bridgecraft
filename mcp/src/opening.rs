//! Opening a file may run it. So only types known to be documents are opened,
//! and only by their usual app or a creative app that is installed.
use crate::folders::Folders;
use bridgecraft_core::entry::ext_of;
use bridgecraft_core::{files, handoff};
use std::fs;
use std::path::{Path, PathBuf};

/// Not here on purpose: SVG and HTML, which a browser would run scripts from.
const DOCUMENTS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff", "heic", "avif", "jxl", "tga", "exr", "hdr",
    "dng", "cr2", "cr3", "arw", "nef", "raf", "rw2", "rwl", "pef", "orf", "srw",
    "psd", "psb", "pcraft", "ora", "xcf", "kra",
    "mp4", "mov", "m4v", "mkv", "webm", "avi", "mxf",
    "wav", "mp3", "aif", "aiff", "flac", "m4a", "ogg", "opus",
    "pdf", "ai", "indd", "txt", "md", "docx",
    "aep", "prproj", "ecproj", "fcproj",
];

pub fn open(folders: &Folders, asked: &[String], app: Option<&str>) -> Result<Vec<PathBuf>, String> {
    let files = asked.iter().map(|a| document(folders, a).map_err(|e| format!("{a}: {e}"))).collect::<Result<Vec<_>, _>>()?;
    let Some(name) = app else { return handoff::open_default(&files).map(|_| files) };
    let app = handoff::installed().into_iter().find(|a| a.name == name).ok_or("no such app. bridgecraft_apps lists them")?;
    handoff::open(&app, &files).map(|_| files)
}

/// The file itself, past any link, if it is a document.
fn document(folders: &Folders, asked: &str) -> Result<PathBuf, String> {
    let mut path = folders.file(asked)?;
    if path.is_symlink() { path = folders.file(fs::canonicalize(&path).map_err(|e| e.to_string())?.to_str().unwrap_or_default().trim_start_matches(r"\\?\"))? }
    if !DOCUMENTS.contains(&ext_of(&path).as_str()) { return Err("this type of file can't be opened from here".into()) }
    if leads_elsewhere(&path) { return Err("its name says document, but it would open something else".into()) }
    Ok(path)
}

/// Finder aliases can have any name, and a file can carry its own choice of app.
fn leads_elsewhere(path: &Path) -> bool {
    use std::io::Read;
    let mut b = vec![];
    let Ok(_) = files::open(path).and_then(|f| f.take(12).read_to_end(&mut b)) else { return true };
    (b.starts_with(b"book") && b.ends_with(b"mark")) || mac_marks(path)
}

#[cfg(target_os = "macos")]
fn mac_marks(path: &Path) -> bool {
    /// In the Finder's own notes on a file: bytes 8 and 9 are flags.
    const IS_ALIAS: u8 = 0x80;
    let has = |name: &str| xattr::get(path, name).ok().flatten();
    has("com.apple.LaunchServices.OpenWith").is_some() || has("com.apple.FinderInfo").is_some_and(|i| i.get(8).is_some_and(|f| f & IS_ALIAS != 0))
}
#[cfg(not(target_os = "macos"))]
fn mac_marks(_: &Path) -> bool { false }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_documents_are_opened() {
        let d = tempfile::tempdir().unwrap();
        let f = Folders::new(&[d.path().to_path_buf()], true, Path::new("/none"), d.path().join("none")).unwrap();
        let root = f.list()[0].clone();
        let ask = |name: &str| document(&f, root.join(name).to_str().unwrap());
        for n in ["a.jpg", "b.PSD", "c.pdf", "d.jpg.pdf"] { fs::write(root.join(n), "x").unwrap(); assert!(ask(n).is_ok(), "{n}") }
        for n in ["a", "a.exe", "a.jpg.exe", "a.com", "a.scr", "a.bat", "a.cmd", "a.ps1", "a.vbs", "a.js", "a.hta", "a.msi", "a.lnk", "a.url", "a.reg", "a.sh", "a.command", "a.tool",
            "a.terminal", "a.workflow", "a.scpt", "a.pkg", "a.dmg", "a.webloc", "a.desktop", "a.AppImage", "a.deb", "a.py", "a.html", "a.svg", "a.jar", "a.docm", "a.zip", "a.fileloc", "a.jsx"] {
            fs::write(root.join(n), "x").unwrap();
            assert!(ask(n).unwrap_err().contains("type of file"), "{n}");
        }
        for n in ["Fake.app", "folder.jpg"] { fs::create_dir(root.join(n)).unwrap(); assert!(ask(n).is_err(), "{n}") }
        fs::write(root.join("alias.jpg"), b"book\0\0\0\0mark\0\0\0\0").unwrap();
        assert!(ask("alias.jpg").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("a.command"), root.join("nice.jpg")).unwrap();
            assert!(ask("nice.jpg").is_err(), "a link to a script");
            std::os::unix::fs::symlink(root.join("a.jpg"), root.join("link")).unwrap();
            assert_eq!(ask("link").unwrap(), root.join("a.jpg"));
        }
        #[cfg(target_os = "macos")]
        {
            xattr::set(root.join("a.jpg"), "com.apple.LaunchServices.OpenWith", b"x").unwrap();
            assert!(ask("a.jpg").is_err(), "it names its own app");
            let mut info = [0; 32];
            info[8] = 0x80;
            xattr::set(root.join("c.pdf"), "com.apple.FinderInfo", &info).unwrap();
            assert!(ask("c.pdf").is_err(), "a Finder alias");
        }
    }
}
