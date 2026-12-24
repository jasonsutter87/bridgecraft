//! How things read on screen.
use bridgecraft_core::drives::COMPUTER;
use bridgecraft_core::filter::Facet;
use bridgecraft_core::library::Place;
use eframe::egui::{self, KeyboardShortcut};
use std::path::Path;

/// How a shortcut reads in a menu.
pub fn keys_text(ctx: &egui::Context, k: KeyboardShortcut) -> String {
    ctx.format_shortcut(&k).replace("OpenBracket", "[").replace("CloseBracket", "]")
}

/// A place in full, for messages.
pub fn place_name(place: &Place) -> String { match place { Place::Folder(p) => p.display().to_string(), Place::Collection(n) => n.clone(), Place::Computer => COMPUTER.into() } }

/// "1 file", "2 files".
pub fn count(n: usize, what: &str) -> String { format!("{n} {what}{}", if n == 1 { "" } else { "s" }) }

/// How a filter value reads on screen.
pub fn facet_text(f: Facet, value: &str) -> String {
    match (f, value) {
        (Facet::Rating, "-1") => "Rejected".into(),
        (Facet::Rating, "0") => "No rating".into(),
        (Facet::Rating, n) => count(n.parse().unwrap_or(0), "star"),
        (Facet::Label, "") => "No label".into(),
        (_, v) => v.into(),
    }
}

pub fn file_name(p: &Path) -> String { p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()) }
