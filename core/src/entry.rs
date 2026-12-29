//! Reading a folder directly from disk: no import, no catalog.
use crate::{attributes, clock, disk as fs, drives, files, fsutil};
use crate::meta::sidecar;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind { Folder, Image, Raw, Layered, Video, Audio, Document, Project, Font, Preset, Other }

pub fn is_raw(ext: &str) -> bool {
    shares_sidecar(ext) || matches!(ext, "3fr" | "crw" | "dcr" | "erf" | "fff" | "gpr" | "iiq" | "kdc" | "mef" | "mos" | "mrw" | "nrw" | "raw" | "sr2" | "srf" | "x3f")
}

/// The RAW photos with their tags in `a.xmp`. The others were ordinary files up to version 0.2.0,
/// with their tags in `a.crw.xmp`. Those stay there: elsewhere, nobody would find them again.
pub fn shares_sidecar(ext: &str) -> bool {
    matches!(ext, "dng" | "cr2" | "cr3" | "arw" | "nef" | "raf" | "rw2" | "rwl" | "pef" | "orf" | "srw")
}

pub fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

impl Kind {
    pub fn is_photo(self) -> bool { matches!(self, Kind::Image | Kind::Raw | Kind::Layered) }

    pub fn of(path: &Path) -> Kind {
        let ext = ext_of(path);
        match ext.as_str() {
            e if is_raw(e) => Kind::Raw,
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "avif" | "jxl"
            | "tga" | "exr" | "hdr" | "ico" | "svg" | "ppm" => Kind::Image,
            "psd" | "psb" | "pcraft" | "ora" | "xcf" | "kra" => Kind::Layered,
            "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" | "mxf" => Kind::Video,
            "wav" | "mp3" | "aif" | "aiff" | "flac" | "m4a" | "ogg" | "opus" => Kind::Audio,
            "pdf" | "ai" | "indd" | "txt" | "md" | "docx" => Kind::Document,
            "aep" | "prproj" | "ecproj" | "fcproj" => Kind::Project,
            "ttf" | "otf" | "ttc" | "otc" | "woff" | "woff2" => Kind::Font,
            "lcpreset" | "lrtemplate" | "cube" | "abr" | "pat" | "asl" | "grd" | "atn" | "ffx" | "prfpset" | "mogrt" => Kind::Preset,
            _ => Kind::Other,
        }
    }
}

/// A specific name for a file's type, such as "PNG image".
pub fn type_name(path: &Path, kind: Kind) -> String {
    let ext = ext_of(path);
    if kind == Kind::Folder { return if cfg!(target_os = "macos") && ext == "app" { "Application" } else { "Folder" }.into() }
    let name = match ext.as_str() {
        "" => "File",
        "jpg" | "jpeg" => "JPEG image",
        "tif" | "tiff" => "TIFF image",
        "ico" => "Icon",
        "psd" | "psb" => "Photoshop document",
        "ai" => "Illustrator document",
        "indd" => "InDesign document",
        "aep" => "After Effects project",
        "prproj" => "Premiere Pro project",
        "pcraft" => "PhotoCraft document",
        "ecproj" => "EffectCraft project",
        "fcproj" => "FilmCraft project",
        "doc" | "docx" => "Word document",
        "xls" | "xlsx" => "Excel spreadsheet",
        "ppt" | "pptx" => "PowerPoint presentation",
        "txt" => "Text file",
        "md" => "Markdown file",
        "htm" | "html" => "Web page",
        "aif" | "aiff" => "AIFF audio",
        "mov" => "QuickTime video",
        "lnk" => "Shortcut",
        "url" => "Web shortcut",
        "exe" | "msi" => "Windows program",
        "zip" => "ZIP archive",
        "ttf" | "otf" => "Font",
        "ttc" | "otc" => "Font collection",
        "woff" | "woff2" => "Web font",
        "lcpreset" => "LightCraft preset",
        "lrtemplate" => "Lightroom preset",
        "cube" => "Color lookup table",
        "abr" => "Photoshop brushes",
        "pat" => "Photoshop patterns",
        "asl" => "Photoshop styles",
        "grd" => "Photoshop gradients",
        "atn" => "Photoshop actions",
        "ffx" => "After Effects preset",
        "prfpset" => "Premiere Pro preset",
        "mogrt" => "Motion graphics template",
        _ => "",
    };
    if !name.is_empty() { return name.into() }
    let what = match kind {
        Kind::Image | Kind::Layered => "image", Kind::Raw => "RAW photo", Kind::Video => "video",
        Kind::Audio => "audio", Kind::Document => "document", _ => "file",
    };
    format!("{} {what}", ext.to_uppercase())
}

/// A file's size and when it last changed. If neither differs, neither does the file.
pub type Stamp = (u64, Option<SystemTime>);

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    /// The name to show. On Windows, shortcuts lose their `.lnk`.
    pub name: String,
    pub kind: Kind,
    pub type_name: String,
    pub size: u64,
    pub created: Option<SystemTime>,
    pub modified: Option<SystemTime>,
    /// The `.xmp` file that holds its tags, if there is one.
    pub sidecar: Option<Stamp>,
    /// Its contents are in the cloud and not on this computer. Nothing in them is
    /// known, and nothing may read them until the person asks for a download.
    pub online_only: bool,
    /// The same for its `.xmp` file.
    pub sidecar_online_only: bool,
    /// Its drive or folder isn't there. What is known about it is from the catalog.
    pub offline: bool,
    /// Left out of folders unless the person asks for hidden files.
    pub hidden: bool,
    /// How it is, if this is a drive in the list of them.
    pub drive: Option<drives::State>,
}

impl Entry {
    pub fn stamp(&self) -> Stamp { (self.size, self.modified) }
    fn take_sidecar(&mut self, s: Option<(Stamp, bool)>) { (self.sidecar, self.sidecar_online_only) = (s.map(|s| s.0), s.is_some_and(|s| s.1)) }
}

pub fn stamp(path: &Path) -> Option<Stamp> { files::about(path).ok().map(|a| stamp_of(&a.0)) }
fn stamp_of(m: &fs::Metadata) -> Stamp { (m.len(), m.modified().ok()) }

/// The local date, like "2026-03-09". Sorts as text.
pub fn day(t: SystemTime) -> Option<String> {
    let t = jiff::Timestamp::try_from(t).ok()?;
    Some(t.to_zoned_datetime(jiff::tz::TimeZone::system()).date().to_string())
}

/// The local date and time: "Today, 14:32" or "2026-03-09, 14:32".
pub fn moment(t: SystemTime) -> Option<String> {
    let at = jiff::Timestamp::try_from(t).ok()?.to_zoned_datetime(jiff::tz::TimeZone::system());
    let date = day(t)?;
    let date = if day(clock::now()) == Some(date.clone()) { "Today".into() } else { date };
    Some(format!("{date}, {:02}:{:02}", at.hour(), at.minute()))
}

/// A file size the way this system counts: 1024s on Windows, 1000s elsewhere.
pub fn size_text(bytes: u64) -> String { size_in(bytes, if cfg!(windows) { 1024.0 } else { 1000.0 }) }

fn size_in(bytes: u64, k: f64) -> String {
    let b = bytes as f64;
    if b < k { format!("{bytes} {}", if bytes == 1 { "byte" } else { "bytes" }) } else if b < k * k { format!("{:.0} KB", b / k) }
    else if b < k * k * k { format!("{:.2} MB", b / k / k) } else { format!("{:.2} GB", b / k / k / k) }
}

pub(crate) fn shown_name(name: &str, windows: bool) -> &str {
    const LINK: &str = ".lnk";
    let cut = name.len().saturating_sub(LINK.len());
    if windows && cut > 0 && name.get(cut..).is_some_and(|e| e.eq_ignore_ascii_case(LINK)) { &name[..cut] } else { name }
}

/// The one rule for what is hidden, on every system: a name that starts with a dot,
/// or the system's own mark on the file, folder or link itself.
pub fn is_hidden(path: &Path) -> bool {
    path.file_name().is_some_and(|n| hidden(n, || fs::symlink_metadata(path)))
}
pub(crate) fn hidden(name: &OsStr, about: impl FnOnce() -> io::Result<fs::Metadata>) -> bool {
    name.as_encoded_bytes().starts_with(b".") || !cfg!(target_os = "linux") && about().is_ok_and(|m| attributes::is_marked_hidden(&m))
}
/// Files that BridgeCraft makes for a moment, and marks for its tests. Nobody needs to see those.
pub(crate) fn is_ours(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    fsutil::is_temporary(&name) || cfg!(debug_assertions) && name.starts_with('.') && name.ends_with(".online")
}

/// One file or folder, or `None` if it is gone or unreadable.
pub fn load(path: &Path) -> Option<Entry> {
    let (m, online_only) = files::about(path).ok()?;
    let hidden = hidden(path.file_name()?, || Ok(m.clone()));
    let mut e = Entry { hidden, ..describe(path, (m, online_only))? };
    if e.kind != Kind::Folder { e.take_sidecar(files::about(&sidecar(path)).ok().map(|(m, online)| (stamp_of(&m), online))) }
    Some(e)
}

/// All but the sidecar. Devices, pipes and the like are neither files nor folders.
fn describe(path: &Path, (m, online_only): (fs::Metadata, bool)) -> Option<Entry> {
    if !m.is_dir() && !m.is_file() { return None }
    let kind = if m.is_dir() { Kind::Folder } else { Kind::of(path) };
    let full = path.file_name()?.to_string_lossy();
    let name = shown_name(&full, cfg!(windows) && kind != Kind::Folder).to_owned();
    Some(Entry {
        path: path.to_path_buf(), name, kind, type_name: type_name(path, kind),
        size: m.len(), created: m.created().ok(), modified: m.modified().ok(), sidecar: None, online_only, sidecar_online_only: false, offline: false, hidden: false, drive: None,
    })
}

/// Lists a folder. Hidden files and `.xmp` sidecars are left out; a file that
/// disappears while we read is skipped rather than failing the whole folder.
pub fn scan(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut out = list(dir, false)?;
    sort(&mut out, SortBy::Name, false);
    Ok(out)
}

/// The folders in a folder, by name, for a tree. Programs on a Mac are folders in name only.
pub fn folders(dir: &Path, with_hidden: bool) -> io::Result<Vec<PathBuf>> {
    let mut all = list(dir, with_hidden)?;
    all.retain(|e| e.kind == Kind::Folder && e.path.extension().is_none_or(|x| x != "app"));
    sort(&mut all, SortBy::Name, false);
    Ok(all.into_iter().map(|e| e.path).collect())
}

/// Like `scan`, but in no particular order, and with hidden files if asked for.
pub fn list(dir: &Path, with_hidden: bool) -> io::Result<Vec<Entry>> { list_all(dir, with_hidden).map(|l| l.0) }

/// The same, and the names of BridgeCraft's own hidden files.
pub fn list_all(dir: &Path, with_hidden: bool) -> io::Result<(Vec<Entry>, Vec<String>)> {
    // Some disks ignore case, so `A.XMP` can belong to `a.dng`.
    let plain = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    let (mut out, mut ours, mut sidecars) = (Vec::new(), Vec::new(), HashMap::new());
    for item in fs::read_dir(dir)?.flatten() {
        let path = item.path();
        if ext_of(&path) == "xmp" { if let Ok((m, online)) = files::about_item(&item) { sidecars.insert(plain(&path), (stamp_of(&m), online)); } continue }
        let name = item.file_name();
        let hidden = hidden(&name, || item.metadata());
        if is_ours(&name) { ours.push(name.to_string_lossy().into_owned()); continue }
        if hidden && !with_hidden { continue }
        out.extend(files::about_item(&item).ok().and_then(|a| describe(&path, a)).map(|e| Entry { hidden, ..e }));
    }
    for e in &mut out { if e.kind != Kind::Folder { e.take_sidecar(sidecars.get(&plain(&sidecar(&e.path))).copied()) } }
    Ok((out, ours))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortBy { #[default] Name, Size, Modified, Type, /** The person's own order, which only `arranged` knows. Here it is that of the names. */ Manual }

/// Folders always come first; ties fall back to the name.
pub fn sort(items: &mut [Entry], by: SortBy, descending: bool) {
    items.sort_by(|a, b| {
        let folders = (b.kind == Kind::Folder).cmp(&(a.kind == Kind::Folder));
        // Drives stay in the order of their letters, also while their names arrive.
        let names = if a.drive.is_some() && b.drive.is_some() { natural(&a.path.to_string_lossy(), &b.path.to_string_lossy()) } else { natural(&a.name, &b.name) };
        let key = match by {
            SortBy::Name | SortBy::Manual => names,
            SortBy::Size => a.size.cmp(&b.size),
            SortBy::Modified => a.modified.cmp(&b.modified),
            SortBy::Type => ext_of(&a.path).cmp(&ext_of(&b.path)),
        };
        folders.then(if descending { key.reverse() } else { key }).then(names)
            // Files of several folders can have one name, and mustn't change places by themselves.
            .then_with(|| a.path.cmp(&b.path))
    });
}

/// Natural order: "shot2" sorts before "shot10".
pub fn natural(a: &str, b: &str) -> Ordering {
    let (x, y): (Vec<char>, Vec<char>) = (a.to_lowercase().chars().collect(), b.to_lowercase().chars().collect());
    let (mut i, mut j) = (0, 0);
    while i < x.len() && j < y.len() {
        if x[i].is_ascii_digit() && y[j].is_ascii_digit() {
            let run = |s: &[char], mut p: usize| {
                while p < s.len() && s[p] == '0' { p += 1 }
                let start = p;
                while p < s.len() && s[p].is_ascii_digit() { p += 1 }
                (start, p)
            };
            let ((s1, e1), (s2, e2)) = (run(&x, i), run(&y, j));
            let o = (e1 - s1).cmp(&(e2 - s2)).then_with(|| x[s1..e1].cmp(&y[s2..e2]));
            if o != Ordering::Equal { return o }
            (i, j) = (e1, e2);
        } else {
            let o = x[i].cmp(&y[j]);
            if o != Ordering::Equal { return o }
            i += 1;
            j += 1;
        }
    }
    (x.len() - i).cmp(&(y.len() - j)).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcuts_lose_their_ending_on_windows_only() {
        assert_eq!(shown_name("Paint.LNK", true), "Paint");
        assert_eq!(shown_name("Paint.lnk", false), "Paint.lnk");
        assert_eq!(shown_name("é.png", true), "é.png");
        assert_eq!(shown_name(".lnk", true), ".lnk");
    }
    #[test]
    fn sizes_follow_the_system() {
        assert_eq!((size_in(21_380_000, 1024.0), size_in(21_380_000, 1000.0)), ("20.39 MB".into(), "21.38 MB".into()));
        assert_eq!((size_in(1, 1000.0), size_in(2048, 1024.0)), ("1 byte".into(), "2 KB".into()));
    }
    #[test]
    fn types_are_specific() {
        let name = |p: &str| type_name(Path::new(p), Kind::of(Path::new(p)));
        assert_eq!(["a.PNG", "a.jpeg", "a.docx", "a.cr3", "a.xyz", "a"].map(name),
            ["PNG image", "JPEG image", "Word document", "CR3 RAW photo", "XYZ file", "File"]);
        assert_eq!(["a.TTF", "a.otc", "a.woff2", "a.lcpreset", "a.cube", "a.ffx"].map(name),
            ["Font", "Font collection", "Web font", "LightCraft preset", "Color lookup table", "After Effects preset"]);
        assert_eq!((Kind::of(Path::new("a.otf")), Kind::of(Path::new("a.abr"))), (Kind::Font, Kind::Preset));
    }
    #[test]
    fn numbers_sort_by_value() {
        let mut v = vec!["shot10", "Shot2", "shot1", "shot010"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["shot1", "Shot2", "shot010", "shot10"]);
    }
}
