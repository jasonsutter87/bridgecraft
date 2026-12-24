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
