//! How things read on screen.
use jiff::civil::{Date, Weekday};
use crate::lang::{t, tn};
use crate::tr;
use bridgecraft_core::discard;
use bridgecraft_core::drives::COMPUTER;
use bridgecraft_core::filter::{Facet, ALL_RAW};
use bridgecraft_core::library::Place;
use crate::filters::MOST_ROWS;
use eframe::egui::{self, KeyboardShortcut};

/// How a shortcut reads in a menu.
pub fn keys_text(ctx: &egui::Context, k: KeyboardShortcut) -> String {
    ctx.format_shortcut(&k).replace("OpenBracket", "[").replace("CloseBracket", "]")
}

/// A place in full, for messages.
pub fn place_name(place: &Place) -> String { match place { Place::Folder(p) => short(&p.to_string_lossy()), Place::Collection(n) => n.clone(), Place::Catalog => t("Catalog").into(), Place::Computer => computer_name().into() } }

// What the core calls things, in the language of the app. What isn't known here stays as it is.
pub fn computer_name() -> &'static str { match COMPUTER { "This PC" => t("This PC"), "This page" => t("This page"), _ => t("Computer") } }
pub fn trash_name() -> &'static str { match discard::NAME { "Recycle Bin" => t("Recycle Bin"), _ => t("Trash") } }
/// Only for showing: photos keep the English name.
pub fn label_name(name: &str) -> &str { match name { "Red" => t("Red"), "Yellow" => t("Yellow"), "Green" => t("Green"), "Blue" => t("Blue"), "Purple" => t("Purple"), _ => name } }
/// The kind of a file or drive.
pub fn type_words(name: &str) -> String {
    let fixed = match name {
        ALL_RAW => t("All RAW photos"),
        "Application" => t("Application"), "Folder" => t("Folder"), "File" => t("File"), "JPEG image" => t("JPEG image"), "TIFF image" => t("TIFF image"), "Icon" => t("Icon"),
        "Photoshop document" => t("Photoshop document"), "Illustrator document" => t("Illustrator document"), "InDesign document" => t("InDesign document"),
        "After Effects project" => t("After Effects project"), "Premiere Pro project" => t("Premiere Pro project"), "PhotoCraft document" => t("PhotoCraft document"),
        "EffectCraft project" => t("EffectCraft project"), "FilmCraft project" => t("FilmCraft project"), "Word document" => t("Word document"), "Excel spreadsheet" => t("Excel spreadsheet"),
        "PowerPoint presentation" => t("PowerPoint presentation"), "Text file" => t("Text file"), "Markdown file" => t("Markdown file"), "Web page" => t("Web page"),
        "AIFF audio" => t("AIFF audio"), "QuickTime video" => t("QuickTime video"), "Shortcut" => t("Shortcut"), "Web shortcut" => t("Web shortcut"),
        "Windows program" => t("Windows program"), "ZIP archive" => t("ZIP archive"),
        "Font" => t("Font"), "Font collection" => t("Font collection"), "Web font" => t("Web font"), "LightCraft preset" => t("LightCraft preset"), "Lightroom preset" => t("Lightroom preset"),
        "Color lookup table" => t("Color lookup table"), "Photoshop brushes" => t("Photoshop brushes"), "Photoshop patterns" => t("Photoshop patterns"), "Photoshop styles" => t("Photoshop styles"),
        "Photoshop gradients" => t("Photoshop gradients"), "Photoshop actions" => t("Photoshop actions"), "After Effects preset" => t("After Effects preset"),
        "Premiere Pro preset" => t("Premiere Pro preset"), "Motion graphics template" => t("Motion graphics template"),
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

/// The core's date and time, with its one word in the language. The date itself, such as 2026-03-09, reads the same everywhere.
pub fn moment_words(said: String) -> String { match said.strip_prefix("Today, ") { Some(time) => tr!("Today, {time}", time), None => said } }

/// A size with its unit in the language of the app, such as "4,21 MB" in German.
pub fn size_words(bytes: u64) -> String {
    let said = bridgecraft_core::entry::size_text(bytes);
    let Some((n, unit)) = said.split_once(' ') else { return said };
    match unit {
        "KB" => format!("{n} {}", t("KB")), "MB" => format!("{} {}", decimal(n), t("MB")), "GB" => format!("{} {}", decimal(n), t("GB")),
        _ => tn("{n} byte", "{n} bytes", bytes as usize),
    }
}
/// A number that was written with a point, as the language writes it.
pub fn decimal(n: &str) -> String { if crate::lang::has_comma() { n.replace('.', ",") } else { n.into() } }

/// "Today", "Yesterday" or "Saturday, 14 June 2025", with the parts in the order of the language.
pub fn day_words(d: Date, today: Date) -> String {
    if d == today { return t("Today").into() }
    if today.yesterday().is_ok_and(|y| y == d) { return t("Yesterday").into() }
    let weekday = match d.weekday() {
        Weekday::Monday => t("Monday"), Weekday::Tuesday => t("Tuesday"), Weekday::Wednesday => t("Wednesday"), Weekday::Thursday => t("Thursday"),
        Weekday::Friday => t("Friday"), Weekday::Saturday => t("Saturday"), Weekday::Sunday => t("Sunday"),
    };
    tr!("{weekday}, {day} {month} {year}", weekday, day = d.day(), month = month_name(d.month(), true), year = d.year())
}
/// "June 2025".
pub fn month_words(d: Date) -> String { tr!("{month} {year}", month = month_name(d.month(), false), year = d.year()) }
/// Polish has another form of a month beside a day. A list gives it second.
fn month_name(n: i8, beside_a_day: bool) -> &'static str {
    let all = match n {
        1 => t("January"), 2 => t("February"), 3 => t("March"), 4 => t("April"), 5 => t("May"), 6 => t("June"),
        7 => t("July"), 8 => t("August"), 9 => t("September"), 10 => t("October"), 11 => t("November"), _ => t("December"),
    };
    let mut forms = all.split(crate::lang::FORMS);
    let first = forms.next().unwrap_or(all);
    if beside_a_day { forms.next().unwrap_or(first) } else { first }
}
