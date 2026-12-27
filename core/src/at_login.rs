//! Starting with Windows, for this person only. The setup's uninstaller takes it out again.
use std::path::Path;

/// Starts with only the icon in the tray.
pub const IN_TRAY: &str = "--in-tray";

/// What Windows is to run. packaging/windows.nsi knows it too.
#[cfg(any(windows, test))]
fn line(exe: &Path) -> String { format!("\"{}\" {IN_TRAY}", exe.display()) }

#[cfg(windows)]
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const NAME: &str = "BridgeCraft";

/// Whether this copy starts. Another copy may, from another folder.
#[cfg(windows)]
pub fn is_on(exe: &Path) -> bool { is_in(RUN, exe) }
#[cfg(windows)]
fn is_in(key: &str, exe: &Path) -> bool { crate::registry::text(key, NAME).is_some_and(|t| t == line(exe)) }

/// False if Windows didn't take it.
#[cfg(windows)]
pub fn turn(exe: &Path, on: bool) -> bool { turn_in(RUN, exe, on) }
#[cfg(windows)]
fn turn_in(key: &str, exe: &Path, on: bool) -> bool {
    if on { return crate::registry::write(key, NAME, &line(exe)) }
    !is_in(key, exe) || crate::registry::remove(key, NAME)
}

#[cfg(not(windows))]
pub fn is_on(_: &Path) -> bool { false }
#[cfg(not(windows))]
pub fn turn(_: &Path, _: bool) -> bool { false }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_with_spaces_is_one_word() { assert_eq!(line(Path::new("/My Apps/BridgeCraft.exe")), "\"/My Apps/BridgeCraft.exe\" --in-tray") }

    #[cfg(windows)]
    #[test]
    fn each_copy_turns_off_only_itself() {
        let k = crate::registry::Scratch::new("login");
        let (ours, other) = (Path::new(r"C:\a\BridgeCraft.exe"), Path::new(r"C:\b\BridgeCraft.exe"));
        assert!(!is_in(&k.0, ours) && turn_in(&k.0, ours, true) && is_in(&k.0, ours));
        assert!(!is_in(&k.0, other) && turn_in(&k.0, other, false) && is_in(&k.0, ours));
        assert!(turn_in(&k.0, ours, false) && !is_in(&k.0, ours));
    }
}
