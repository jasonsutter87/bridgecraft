//! The files and folders everything here works on. On a computer that is its own
//! disk, straight from the standard library. In a browser there is none, so there
//! it is a small one in the page's memory with the same functions.
//!
//! `Path` has short cuts of its own to the computer's disk, such as `is_file`, and
//! in a browser those always say no. Use the ones here. `web/clippy.toml` checks that.
#[cfg(any(test, target_arch = "wasm32"))]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod memory;

#[cfg(target_arch = "wasm32")]
pub use memory::*;
#[cfg(not(target_arch = "wasm32"))]
pub use system::*;

#[cfg(not(target_arch = "wasm32"))]
mod system {
    use std::path::Path;
    pub use std::fs::*;
    pub fn is_file(p: &Path) -> bool { p.is_file() }
    pub fn is_dir(p: &Path) -> bool { p.is_dir() }
    pub fn is_symlink(p: &Path) -> bool { p.is_symlink() }
    pub fn there_is(p: &Path) -> bool { p.exists() }
}
