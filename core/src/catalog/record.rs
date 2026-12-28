//! What the catalog keeps about one file, and how that becomes an entry in a list again.
use crate::entry::{self, Entry, Kind, Stamp};
use crate::facts::{self, Facts, Named};
use crate::geo::Spot;
use crate::xmp::Tags;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Nanoseconds since 1970, or before it. Enough for the years 1678 to 2261.
type When = i64;
fn when(t: SystemTime) -> Option<When> {
    match t.duration_since(UNIX_EPOCH) { Ok(d) => d.as_nanos().try_into().ok(), Err(e) => When::try_from(e.duration().as_nanos()).ok().map(|n| -n) }
}
fn time(n: When) -> SystemTime {
    let d = Duration::from_nanos(n.unsigned_abs());
    if n < 0 { UNIX_EPOCH - d } else { UNIX_EPOCH + d }
}
type Mark = (u64, Option<When>);
fn mark((size, t): Stamp) -> Mark { (size, t.and_then(when)) }
fn stamp((size, t): Mark) -> Stamp { (size, t.map(time)) }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub name: String,
    file: Mark,
    created: Option<When>,
    sidecar: Option<Mark>,
    /// Its contents were in the cloud, and the same for its sidecar.
    #[serde(skip_serializing_if = "is_no")]
    online_only: bool,
    #[serde(skip_serializing_if = "is_no")]
    sidecar_online_only: bool,
    /// What its small picture is called, if it has one.
    pub picture: Option<String>,
    rating: i8,
    label: String,
    keywords: Vec<String>,
    said: Said,
}
fn is_no(b: &bool) -> bool { !b }

/// The facts of a file, in a form that can be saved.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Said {
    size: Option<[u32; 2]>, preview: Option<[u32; 2]>, bits: Option<u32>, mode: Option<String>, profile: Option<String>, dpi: Option<[f64; 2]>,
    taken: Option<String>, turn: u8, camera: Vec<(String, String)>, credits: Vec<(String, String)>, spot: Option<[f64; 2]>,
}

impl Said {
    fn of(f: &Facts) -> Said {
        let list = |n: &Named| n.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
        Said {
            size: f.size, preview: f.preview, bits: f.bits, mode: f.mode.map(str::to_owned), profile: f.profile.clone(), dpi: f.dpi, taken: f.taken.clone(), turn: f.turn,
            camera: list(&f.camera), credits: list(&f.credits), spot: f.spot.map(|s| [s.lat, s.lon]),
        }
    }
    fn facts(&self) -> Facts {
        let list = |n: &[(String, String)]| n.iter().filter_map(|(k, v)| Some((facts::own_name(k)?, v.clone()))).collect();
        Facts {
            size: self.size, preview: self.preview, bits: self.bits, mode: self.mode.as_deref().and_then(facts::own_name), profile: self.profile.clone(), dpi: self.dpi, taken: self.taken.clone(), turn: self.turn,
            camera: list(&self.camera), credits: list(&self.credits), spot: self.spot.and_then(|[lat, lon]| Spot::new(lat, lon)),
        }
    }
}

impl Record {
    /// What the folder says about a file, without looking inside. Nothing if its name isn't text.
    pub(super) fn new(e: &Entry) -> Option<Record> {
        Some(Record {
            name: e.path.file_name()?.to_str()?.to_owned(), file: mark(e.stamp()), created: e.created.and_then(when), sidecar: e.sidecar.map(mark),
            online_only: e.online_only, sidecar_online_only: e.sidecar_online_only, ..Record::default()
        })
    }
    pub(super) fn know(&mut self, tags: Tags, facts: &Facts) {
        (self.rating, self.label, self.keywords, self.said) = (tags.rating, tags.label, tags.keywords, Said::of(facts));
    }
    /// Takes over what is known about the same picture.
    pub(super) fn like(self, was: &Record) -> Record {
        Record { picture: was.picture.clone(), rating: was.rating, label: was.label.clone(), keywords: was.keywords.clone(), said: was.said.clone(), ..self }
    }
    pub(super) fn named(&self, name: String) -> Record { Record { name, ..self.clone() } }
    /// Whether nothing about the file changed since.
    pub(super) fn is_current(&self, e: &Entry) -> bool {
        self.file == mark(e.stamp()) && self.sidecar == e.sidecar.map(mark) && (self.online_only, self.sidecar_online_only) == (e.online_only, e.sidecar_online_only)
    }
    /// Whether the file itself is the same, whatever happened to its sidecar.
    pub(super) fn is_same_file(&self, e: &Entry) -> bool { self.file == mark(e.stamp()) }
    pub(super) fn turn(&self) -> u8 { self.said.turn }

    /// Two files that agree in this are taken for one that moved.
    pub(super) fn likeness(&self) -> (Mark, String) { (self.file, entry::ext_of(Path::new(&self.name))) }

    pub fn stamp(&self) -> Stamp { stamp(self.file) }
    pub fn size(&self) -> u64 { self.file.0 }
    pub fn tags(&self) -> Tags { Tags { rating: self.rating, label: self.label.clone(), keywords: self.keywords.clone() } }
    /// Our own change of its tags leaves the picture as it was.
    pub fn retag(&mut self, tags: &Tags, now: Option<Stamp>) {
        (self.rating, self.label, self.keywords) = (tags.rating, tags.label.clone(), tags.keywords.clone());
        if let Some(s) = now { self.file = mark(s) }
    }
    pub fn facts(&self) -> Facts { self.said.facts() }

    /// As a folder would list it. `offline` if its drive or folder isn't there.
    pub fn entry(&self, folder: &Path, offline: bool) -> Entry {
        let path = folder.join(&self.name);
        let kind = Kind::of(&path);
        Entry {
            name: entry::shown_name(&self.name, cfg!(windows)).to_owned(), kind, type_name: entry::type_name(&path, kind), path,
            size: self.file.0, created: self.created.map(time), modified: self.file.1.map(time), sidecar: self.sidecar.map(stamp),
            // Nothing may try to read it, which is what this says everywhere else.
            online_only: self.online_only || offline, sidecar_online_only: self.sidecar_online_only && !offline, offline, hidden: false, drive: None,
        }
    }
}

/// A folder whose drive isn't there, as it would be listed.
pub fn offline_folder(path: PathBuf) -> Entry {
    Entry { name: crate::fsutil::name_of(&path), kind: Kind::Folder, type_name: entry::type_name(&path, Kind::Folder), path, size: 0, created: None, modified: None, sidecar: None, online_only: false, sidecar_online_only: false, offline: true, hidden: false, drive: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_come_back_as_they_were() {
        for t in [UNIX_EPOCH, UNIX_EPOCH - Duration::new(5, 7), UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_789)] { assert_eq!(when(t).map(time), Some(t)) }
        // What Windows says when it doesn't know is too long ago. Then there is no date.
        assert_eq!(when(UNIX_EPOCH - Duration::from_secs(11_644_473_600)), None);
    }

    #[test]
    fn everything_known_about_a_file_can_be_saved() {
        let facts = Facts {
            size: Some([6, 4]), preview: Some([3, 2]), bits: Some(8), mode: Some("CMYK"), profile: Some("P3".into()), dpi: Some([72.0, 300.5]), taken: Some("2024-05-01 10:00:00".into()), turn: 3,
            camera: vec![("Camera", "X".into()), ("On 35 mm film", "50 mm".into())], credits: vec![("Copyright", "Someone".into())], spot: Spot::new(59.9133, -10.75),
        };
        let mut r = Record::default();
        let tags = Tags { rating: -1, label: "Red".into(), keywords: vec!["sea".into()] };
        r.know(tags.clone(), &facts);
        let back: Record = serde_json::from_slice(&serde_json::to_vec(&r).unwrap()).unwrap();
        assert_eq!((back.facts(), back.tags()), (facts, tags));
    }
}
