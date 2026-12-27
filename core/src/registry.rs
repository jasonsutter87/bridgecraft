//! Texts in the part of Windows' registry that is this person's own.
use windows::{core::HSTRING, Win32::System::Registry::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ}};

/// `None` if it isn't there, isn't a text or is longer than any of ours.
pub fn text(key: &str, name: &str) -> Option<String> {
    const MOST: usize = 2048;
    let (mut held, mut bytes) = ([0u16; MOST], (MOST * 2) as u32);
    // SAFETY: the buffer is as long as `bytes` says, and all of it lives until after the call.
    let done = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(held.as_mut_ptr().cast()), Some(&mut bytes)) };
    done.is_ok().then(|| String::from_utf16_lossy(&held[..(bytes as usize / 2).saturating_sub(1)]))
}

/// Makes the key if need be. False if it couldn't be written.
pub fn write(key: &str, name: &str, value: &str) -> bool {
    let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
    // SAFETY: the length is that of the text with its ending zero, which lives until after the call.
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_SZ.0, Some(wide.as_ptr().cast()), (wide.len() * 2) as u32) }.is_ok()
}

/// True if it is gone, also if it was never there.
pub fn remove(key: &str, name: &str) -> bool {
    // SAFETY: both names are live, zero-ended strings.
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) };
    text(key, name).is_none()
}

/// A key for one test, gone after it.
#[cfg(test)]
pub struct Scratch(pub String);
#[cfg(test)]
impl Scratch {
    pub fn new(what: &str) -> Scratch { Scratch(format!(r"Software\BridgeCraft-test-{what}-{}", std::process::id())) }
}
#[cfg(test)]
impl Drop for Scratch {
    fn drop(&mut self) {
        // SAFETY: a key that this test made.
        let _ = unsafe { windows::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.0)) };
    }
}
