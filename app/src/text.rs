//! How things read on screen.
use bridgecraft_core::drives::COMPUTER;
use bridgecraft_core::filter::Facet;
use bridgecraft_core::library::Place;
use crate::filters::MOST_ROWS;
use eframe::egui::{self, KeyboardShortcut};

/// How a shortcut reads in a menu.
pub fn keys_text(ctx: &egui::Context, k: KeyboardShortcut) -> String {
    ctx.format_shortcut(&k).replace("OpenBracket", "[").replace("CloseBracket", "]")
}

/// A place in full, for messages.
pub fn place_name(place: &Place) -> String { match place { Place::Folder(p) => short(&p.to_string_lossy()), Place::Collection(n) => n.clone(), Place::Computer => COMPUTER.into() } }

/// "1 file", "2 files".
pub fn count(n: usize, what: &str) -> String { format!("{n} {what}{}", if n == 1 { "" } else { "s" }) }

/// Keywords on one line. It is cut to the width there is anyway, but all of it would be measured first.
pub fn keyword_line(all: &[String]) -> String { all.iter().take(MOST_ROWS).map(|k| short(k)).collect::<Vec<_>>().join(", ") }

/// How a filter value reads on screen.
pub fn facet_text(f: Facet, value: &str) -> String {
    match (f, value) {
        (Facet::Rating, "-1") => "Rejected".into(),
        (Facet::Rating, "0") => "No rating".into(),
        (Facet::Rating, n) => count(n.parse().unwrap_or(0), "star"),
        (Facet::Label, "") => "No label".into(),
        (Facet::Mode, "") => "Not known".into(),
        (_, v) => v.into(),
    }
}

pub use bridgecraft_core::fsutil::{name_of as file_name, shown as short};
