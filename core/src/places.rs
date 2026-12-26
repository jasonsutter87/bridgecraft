//! The folders BridgeCraft uses on this computer.
use std::env::var_os;
use std::path::{Path, PathBuf};

pub fn home() -> PathBuf { var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map_or_else(|| "/".into(), PathBuf::from) }

/// Where the library is kept. `BRIDGECRAFT_HOME` moves it.
pub fn config(home: &Path) -> PathBuf {
    if let Some(p) = var_os("BRIDGECRAFT_HOME") { return p.into() }
    if cfg!(target_os = "macos") { return home.join("Library/Application Support/BridgeCraft") }
    if cfg!(windows) { return var_os("APPDATA").map_or_else(|| home.join("AppData/Roaming"), PathBuf::from).join("BridgeCraft") }
    home.join(".config/bridgecraft")
}

/// Where thumbnails are kept: a place that backups leave out and that can be emptied at any time.
pub fn thumbnails(home: &Path) -> PathBuf {
    let ours = if let Some(p) = var_os("BRIDGECRAFT_HOME") { p.into() }
        else if cfg!(target_os = "macos") { home.join("Library/Caches/BridgeCraft") }
        else if cfg!(windows) { var_os("LOCALAPPDATA").map_or_else(|| home.join("AppData/Local"), PathBuf::from).join("BridgeCraft") }
        else { var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".cache")).join("bridgecraft") };
    ours.join("thumbnails")
}
