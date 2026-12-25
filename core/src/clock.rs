//! What time it is. A browser has to be asked in its own way; elsewhere this is
//! the standard library's clock.
use std::time::SystemTime;
pub use web_time::Instant;

#[cfg(not(target_arch = "wasm32"))]
pub fn now() -> SystemTime { SystemTime::now() }
#[cfg(target_arch = "wasm32")]
pub fn now() -> SystemTime { SystemTime::UNIX_EPOCH + web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).unwrap_or_default() }
