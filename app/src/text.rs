//! How things read on screen.
use crate::lang::{t, tn};
use crate::tr;
use bridgecraft_core::discard;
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
pub fn place_name(place: &Place) -> String { match place { Place::Folder(p) => short(&p.to_string_lossy()), Place::Collection(n) => n.clone(), Place::Computer => computer_name().into() } }

// What the core calls things, in the language of the app. What isn't known here stays as it is.
pub fn computer_name() -> &'static str { match COMPUTER { "This PC" => t("This PC"), "This page" => t("This page"), _ => t("Computer") } }
pub fn trash_name() -> &'static str { match discard::NAME { "Recycle Bin" => t("Recycle Bin"), _ => t("Trash") } }
/// Only for showing: photos keep the English name.
pub fn label_name(name: &str) -> &str { match name { "Red" => t("Red"), "Yellow" => t("Yellow"), "Green" => t("Green"), "Blue" => t("Blue"), "Purple" => t("Purple"), _ => name } }
/// The kind of a file or drive.
pub fn type_words(name: &str) -> String {
    let fixed = match name {
        "Application" => t("Application"), "Folder" => t("Folder"), "File" => t("File"), "JPEG image" => t("JPEG image"), "TIFF image" => t("TIFF image"), "Icon" => t("Icon"),
        "Photoshop document" => t("Photoshop document"), "Illustrator document" => t("Illustrator document"), "InDesign document" => t("InDesign document"),
        "After Effects project" => t("After Effects project"), "Premiere Pro project" => t("Premiere Pro project"), "PhotoCraft document" => t("PhotoCraft document"),
        "EffectCraft project" => t("EffectCraft project"), "FilmCraft project" => t("FilmCraft project"), "Word document" => t("Word document"), "Excel spreadsheet" => t("Excel spreadsheet"),
        "PowerPoint presentation" => t("PowerPoint presentation"), "Text file" => t("Text file"), "Markdown file" => t("Markdown file"), "Web page" => t("Web page"),
        "AIFF audio" => t("AIFF audio"), "QuickTime video" => t("QuickTime video"), "Shortcut" => t("Shortcut"), "Web shortcut" => t("Web shortcut"),
        "Windows program" => t("Windows program"), "ZIP archive" => t("ZIP archive"),
        "Drive" => t("Drive"), "Removable drive" => t("Removable drive"), "Network drive" => t("Network drive"), "Disc drive" => t("Disc drive"),
        "Not ready" => t("Not ready"), "Not answering" => t("Not answering"),
        _ => "",
    };
    if !fixed.is_empty() { return fixed.into() }
    // The others are the ending and what it is, such as "PNG image".
    let ending = |what| name.strip_suffix(what);
    if let Some(ext) = ending(" image") { tr!("{ext} image", ext) }
    else if let Some(ext) = ending(" RAW photo") { tr!("{ext} RAW photo", ext) }
    else if let Some(ext) = ending(" video") { tr!("{ext} video", ext) }
    else if let Some(ext) = ending(" audio") { tr!("{ext} audio", ext) }
    else if let Some(ext) = ending(" document") { tr!("{ext} document", ext) }
    else if let Some(ext) = ending(" file") { tr!("{ext} file", ext) }
    else { name.into() }
}
/// A drive without a name is called by what it is. One with a name keeps it.
pub fn drive_label(label: String) -> String {
    match label.as_str() {
        "System disk" => t("System disk").into(),
        "Memory" => t("Memory").into(),
        _ => match label.rsplit_once(" (") {
            Some((kind @ ("Drive" | "Removable drive" | "Network drive" | "Disc drive"), letter)) if letter.len() == 3 && letter.ends_with(":)") => format!("{} ({letter}", type_words(kind)),
            _ => label,
        },
    }
}
pub fn mode_name(mode: &str) -> &str { match mode { "Bitmap" => t("Bitmap"), "Grayscale" => t("Grayscale"), "Indexed" => t("Indexed"), "Multichannel" => t("Multichannel"), "Duotone" => t("Duotone"), _ => mode } }
/// What the core calls a line of metadata.
pub fn fact_name(name: &str) -> &str {
    match name {
        "Creator" => t("Creator"), "Copyright" => t("Copyright"), "Camera" => t("Camera"), "Lens" => t("Lens"), "Aperture" => t("Aperture"), "Shutter" => t("Shutter"),
        "Exposure bias" => t("Exposure bias"), "Focal length" => t("Focal length"), "On 35 mm film" => t("On 35 mm film"), "Program" => t("Program"),
        "Metering" => t("Metering"), "White balance" => t("White balance"), "Flash" => t("Flash"),
        _ => name,
    }
}

/// Keywords on one line. It is cut to the width there is anyway, but all of it would be measured first.
pub fn keyword_line(all: &[String]) -> String { all.iter().take(MOST_ROWS).map(|k| short(k)).collect::<Vec<_>>().join(", ") }

/// How a filter value reads on screen.
pub fn facet_text(f: Facet, value: &str) -> String {
    match (f, value) {
        (Facet::Rating, "-1") => t("Rejected").into(),
        (Facet::Rating, "0") => t("No rating").into(),
        (Facet::Rating, n) => tn("{n} star", "{n} stars", n.parse().unwrap_or(0)),
        (Facet::Label, "") => t("No label").into(),
        (Facet::Label, v) => label_name(v).into(),
        (Facet::Mode, "") => t("Not known").into(),
        (Facet::Mode, v) => mode_name(v).into(),
        (Facet::Type, v) => type_words(v),
        (Facet::Orientation, "Portrait") => t("Portrait").into(),
        (Facet::Orientation, "Square") => t("Square").into(),
        (Facet::Orientation, "Landscape") => t("Landscape").into(),
        (Facet::Aspect, "Other") => t("Other").into(),
        (_, v) => v.into(),
    }
}

pub use bridgecraft_core::fsutil::{name_of as file_name, shown as short};

/// The core's date and time, with its one word in the language. The rest stays as it is for now.
pub fn moment_words(said: String) -> String { match said.strip_prefix("Today, ") { Some(time) => tr!("Today, {time}", time), None => said } }
