//! The version in Windows' own list of apps. The setup writes it, and after that the app
//! does, because an update changes only the programs.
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
    if is_ours && text(list, "DisplayVersion").as_deref() != Some(version) { write(list, "DisplayVersion", version) }
}

#[cfg(windows)]
fn text(list: &str, name: &str) -> Option<String> {
    use windows::{core::HSTRING, Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ}};
    const MOST: usize = 2048;
    let (mut held, mut bytes) = ([0u16; MOST], (MOST * 2) as u32);
    // SAFETY: the buffer is as long as `bytes` says, and all of it lives until after the call.
    let done = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(list), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(held.as_mut_ptr().cast()), Some(&mut bytes)) };
    done.is_ok().then(|| String::from_utf16_lossy(&held[..(bytes as usize / 2).saturating_sub(1)]))
}

#[cfg(windows)]
fn write(list: &str, name: &str, value: &str) {
    use windows::{core::HSTRING, Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ}};
    let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
    // SAFETY: the length is that of the text with its ending zero, which lives until after the call.
    // If it can't be written, only the list is out of date.
    let _ = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(list), &HSTRING::from(name), REG_SZ.0, Some(wide.as_ptr().cast()), (wide.len() * 2) as u32) };
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows::{core::HSTRING, Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER}};

    #[test]
    fn only_the_installed_copy_says_its_version() {
        let (ours, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let list = format!(r"Software\BridgeCraft-test-{}", std::process::id());
        let exe = |d: &tempfile::TempDir| d.path().join("BridgeCraft.exe");
        say(&list, &exe(&ours), "1.2.3");
        assert_eq!(text(&list, "DisplayVersion"), None, "it isn't installed");
        write(&list, "InstallLocation", &ours.path().to_string_lossy());
        say(&list, &exe(&other), "9.9.9");
        assert_eq!(text(&list, "DisplayVersion"), None, "another copy is");
        for v in ["1.2.3", "1.3.0"] { say(&list, &exe(&ours), v); assert_eq!(text(&list, "DisplayVersion").as_deref(), Some(v)) }
        // SAFETY: a key that this test made.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&list)) };
    }
}
