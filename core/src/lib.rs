//! BridgeCraft's engine. No UI here: everything can run headless.
pub mod access;
pub mod at_login;
pub mod tray;
pub mod arranged;
#[cfg(not(target_arch = "wasm32"))]
mod attributes;
#[cfg(target_arch = "wasm32")]
use web::attributes;
pub mod background;
pub mod catalog;
pub mod clock;
pub mod colours;
pub mod deep;
pub mod folders;
pub mod desktop;
pub mod discard;
pub mod disk;
pub mod drives;
pub mod duplicates;
pub mod embedded;
pub mod embeddings;
pub mod entry;
pub mod facts;
pub mod files;
pub mod filter;
pub mod fonts;
pub mod fsutil;
pub mod geo;
pub mod handoff;
pub mod icons;
pub mod kept;
pub mod library;
#[cfg(not(target_arch = "wasm32"))]
mod limits;
#[cfg(not(target_arch = "wasm32"))] // no other program can reach a page
pub mod link;
pub mod locations;
pub mod map;
pub mod meta;
pub mod moving;
pub mod photoshop;
#[cfg(not(target_arch = "wasm32"))]
pub mod pdf;
pub mod pictures;
#[cfg(not(target_arch = "wasm32"))]
pub mod play;
pub mod places;
#[cfg(windows)]
mod registry;
pub mod remote;
pub mod rename;
pub mod shared_colors;
pub mod sharing;
pub mod timeline;
#[cfg(not(target_arch = "wasm32"))]
pub mod two_cards;
#[cfg(not(target_arch = "wasm32"))] // a page is new each time it is loaded
pub mod update;
#[cfg(target_arch = "wasm32")]
pub mod web;
pub mod words;
pub mod world;
pub mod xmp;
