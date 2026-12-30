//! Folders that macOS keeps from an app until the person allows it: Desktop, Documents, Downloads and other
//! drives. It asks once for each. After a no, the app only gets an error, and System Settings has the switch.
use std::io;
use std::path::{Path, PathBuf};

/// The pages of System Settings where access is given: for the folders it asks about, and for all others.
const SOME: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders";
const ALL: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

/// The folder that macOS asks about before an app may see this one, which can be the same.
pub fn asks_about(p: &Path, home: &Path) -> Option<PathBuf> { if cfg!(target_os = "macos") { guarded(p, home) } else { None } }
fn guarded(p: &Path, home: &Path) -> Option<PathBuf> {
    let own = ["Desktop", "Documents", "Downloads"].map(|n| home.join(n)).into_iter().find(|top| p.starts_with(top));
    own.or_else(|| { let drives = Path::new("/Volumes"); Some(drives.join(p.strip_prefix(drives).ok()?.components().next()?)) })
}

/// The page where the person can allow what macOS refused, or `None` if the folder can't be read for another reason.
pub fn page_for(e: &io::Error, p: &Path, home: &Path) -> Option<&'static str> { if cfg!(target_os = "macos") { page(e, p, home) } else { None } }
/// It says "not permitted" then. A folder that belongs to someone else is "denied", which no switch changes.
fn page(e: &io::Error, p: &Path, home: &Path) -> Option<&'static str> {
    const NOT_PERMITTED: i32 = 1;
    (e.raw_os_error() == Some(NOT_PERMITTED)).then(|| if guarded(p, home).is_some() { SOME } else { ALL })
}

/// Opens that page.
pub fn show(page: &str) -> io::Result<()> {
    if !cfg!(target_os = "macos") { return Err(io::ErrorKind::Unsupported.into()) }
    let done = std::process::Command::new("/usr/bin/open").arg(page).status()?;
    if done.success() { Ok(()) } else { Err(io::Error::other(done.to_string())) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_macos_refused_leads_to_its_settings() {
        let home = Path::new("/Users/me");
        let at = |code, p: &str| page(&io::Error::from_raw_os_error(code), Path::new(p), home);
        for p in ["/Users/me/Desktop", "/Users/me/Documents/taxes", "/Volumes/Card/DCIM"] { assert_eq!(at(1, p), Some(SOME), "{p}") }
        for p in ["/Users/me/Library/Mail", "/Users/me/Desktop pictures", "/Users/you/Desktop"] { assert_eq!(at(1, p), Some(ALL), "{p}") }
        // Isn't there, belongs to someone else, isn't a folder.
        for code in [2, 13, 20] { assert_eq!(at(code, "/Users/me/Desktop"), None, "{code}") }
        assert_eq!(page(&io::Error::other("x"), Path::new("/Users/me/Desktop"), home), None);
    }
    #[test]
    fn it_asks_about_a_folder_with_all_inside() {
        let top = |p: &str| guarded(Path::new(p), Path::new("/Users/me"));
        assert_eq!(top("/Users/me/Documents/a/b"), Some("/Users/me/Documents".into()));
        assert_eq!(top("/Volumes/Card/DCIM/1"), Some("/Volumes/Card".into()));
        for p in ["/Users/me", "/Users/me/Pictures", "/Volumes", "/"] { assert_eq!(top(p), None, "{p}") }
    }
}
