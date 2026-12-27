//! The version in Windows' own list of apps. The setup writes it, and after that the app
//! does, because an update changes only the programs.
#[cfg(windows)]
use crate::registry::{text, write};
use std::path::Path;

/// Corrects the version, if this copy is the one that the setup installed. A copy
/// from the .zip isn't in the list, and changes nothing there.
#[cfg(not(windows))]
pub fn say_version(_: &Path, _: &str) {}

#[cfg(windows)]
pub fn say_version(exe: &Path, version: &str) { say(LISTED, exe, version) }

#[cfg(windows)]
const LISTED: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\BridgeCraft";

#[cfg(windows)]
fn say(list: &str, exe: &Path, version: &str) {
    let Some(folder) = text(list, "InstallLocation") else { return };
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let is_ours = exe.parent().and_then(real).is_some_and(|here| real(Path::new(&folder)) == Some(here));
    if is_ours && text(list, "DisplayVersion").as_deref() != Some(version) {
        // If it can't be written, only the list is out of date.
        write(list, "DisplayVersion", version);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::registry::Scratch;

    #[test]
    fn only_the_installed_copy_says_its_version() {
        let (ours, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let key = Scratch::new("list");
        let list = &key.0;
        let exe = |d: &tempfile::TempDir| d.path().join("BridgeCraft.exe");
        say(list, &exe(&ours), "1.2.3");
        assert_eq!(text(list, "DisplayVersion"), None, "it isn't installed");
        write(list, "InstallLocation", &ours.path().to_string_lossy());
        say(list, &exe(&other), "9.9.9");
        assert_eq!(text(list, "DisplayVersion"), None, "another copy is");
        for v in ["1.2.3", "1.3.0"] { say(list, &exe(&ours), v); assert_eq!(text(list, "DisplayVersion").as_deref(), Some(v)) }
    }
}
