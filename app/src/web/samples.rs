//! The photos the browser version starts with. All are free to use: `web/samples/SOURCES.md`
//! says where they are from. Their camera, date and place are made up and in the files;
//! stars, labels and keywords are added here, as a person would.
use bridgecraft_core::library::Library;
use bridgecraft_core::meta::{self, Edit};
use bridgecraft_core::disk;
use std::path::{Path, PathBuf};

pub const HOME: &str = "/Samples";
pub const START: &str = "/Samples/World trip";
pub const LIBRARY: &str = "/.bridgecraft/library.json";

/// Folder and name, stars, label, keywords, and what is in the file.
type Sample = (&'static str, i8, &'static str, &'static [&'static str], &'static [u8]);
macro_rules! samples {
    ($($name:literal, $stars:literal, $label:literal, $keywords:expr;)*) => { &[$(($name, $stars, $label, &$keywords, include_bytes!(concat!("../../../web/samples/", $name, ".webp")))),*] };
}
const SAMPLES: &[Sample] = samples! {
    "World trip/Boats at sunset", 5, "Green", ["sea", "sunset", "boats"];
    "World trip/Cable car", 4, "", ["city", "sea", "from above"];
    "World trip/Chain bridge", 5, "Green", ["city", "bridge", "night"];
    "World trip/Evening tree", 4, "Yellow", ["sunset", "trees"];
    "World trip/Harbour at night", 3, "", ["city", "night", "sea"];
    "World trip/Peaks in the clouds", 4, "", ["mountains", "clouds"];
    "World trip/River valley", 2, "", ["trees", "river", "from above"];
    "World trip/Sea cave", 3, "", ["sea", "rocks"];
    "World trip/Watch tower", 0, "Red", ["lake", "building"];
    "Wildlife/Green iguana", 5, "Green", ["reptile", "portrait"];
    "Wildlife/Gulf fritillary", 4, "", ["butterfly", "macro"];
    "Wildlife/Hummingbird", 4, "Yellow", ["bird"];
    "Wildlife/Ladybird", 5, "", ["beetle", "macro"];
    "Wildlife/Mountain bull", 3, "", ["cattle", "mountains"];
    "Wildlife/Patch butterfly", 2, "", ["butterfly", "macro"];
    "Wildlife/Peacock", 4, "Blue", ["bird", "portrait"];
    "To sort/DSC_4107", 0, "", [];
    "To sort/DSC_4114", 0, "", [];
    "To sort/DSC_4120", 0, "", [];
};

/// Puts the samples on the empty disk, with a favorite and a collection.
pub fn lay_out() -> Result<(), String> {
    for sample in SAMPLES { put(sample)? }
    let best = |s: &&Sample| s.1 == 5;
    let library = Library {
        favorites: vec![START.into(), path("Wildlife").into(), path("To sort").into()],
        collections: [("Best of".to_owned(), SAMPLES.iter().filter(best).map(|s| photo(s.0)).collect())].into(),
        ..Library::default()
    };
    library.save(Path::new(LIBRARY))
}

fn path(name: &str) -> String { format!("{HOME}/{name}") }
fn photo(name: &str) -> PathBuf { path(&format!("{name}.webp")).into() }

fn put(&(name, stars, label, keywords, bytes): &Sample) -> Result<(), String> {
    let p = photo(name);
    if let Some(folder) = p.parent() { disk::create_dir_all(folder).map_err(|e| e.to_string())? }
    disk::write(&p, bytes).map_err(|e| e.to_string())?;
    if stars == 0 && label.is_empty() && keywords.is_empty() { return Ok(()) }
    let mut edits: Vec<Edit> = keywords.iter().map(|k| Edit::AddKeyword((*k).into())).collect();
    if stars > 0 { edits.push(Edit::Rating(stars)) }
    if !label.is_empty() { edits.push(Edit::Label(label.into())) }
    meta::edit(&p, &edits).map(drop)
}
