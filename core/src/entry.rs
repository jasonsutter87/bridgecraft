//! Reading a folder directly from disk: no import, no catalog.
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind { Folder, Image, Raw, Layered, Video, Audio, Document, Project, Other }

pub fn is_raw(ext: &str) -> bool {
    matches!(ext, "dng" | "cr2" | "cr3" | "arw" | "nef" | "raf" | "rw2" | "rwl" | "pef" | "orf" | "srw")
}

pub fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

impl Kind {
    pub fn of(path: &Path) -> Kind {
        let ext = ext_of(path);
        match ext.as_str() {
            e if is_raw(e) => Kind::Raw,
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "avif" | "jxl"
            | "tga" | "exr" | "hdr" | "ico" | "svg" => Kind::Image,
            "psd" | "psb" | "pcraft" | "ora" | "xcf" | "kra" => Kind::Layered,
            "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" | "mxf" => Kind::Video,
            "wav" | "mp3" | "aif" | "aiff" | "flac" | "m4a" | "ogg" | "opus" => Kind::Audio,
            "pdf" | "ai" | "indd" | "txt" | "md" | "docx" => Kind::Document,
            "aep" | "prproj" | "ecproj" | "fcproj" => Kind::Project,
            _ => Kind::Other,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// One file or folder, or `None` if it is gone or unreadable.
pub fn load(path: &Path) -> Option<Entry> {
    let m = fs::metadata(path).ok()?;
    let kind = if m.is_dir() { Kind::Folder } else { Kind::of(path) };
    let name = path.file_name()?.to_string_lossy().into_owned();
    Some(Entry { path: path.to_path_buf(), name, kind, size: m.len(), modified: m.modified().ok() })
}

/// Lists a folder. Hidden files and `.xmp` sidecars are left out; a file that
/// disappears while we read is skipped rather than failing the whole folder.
pub fn scan(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for item in fs::read_dir(dir)?.flatten() {
        let path = item.path();
        if item.file_name().to_string_lossy().starts_with('.') || ext_of(&path) == "xmp" { continue }
        out.extend(load(&path));
    }
    sort(&mut out, SortBy::Name, false);
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy { Name, Size, Modified, Type }

/// Folders always come first; ties fall back to the name.
pub fn sort(items: &mut [Entry], by: SortBy, descending: bool) {
    items.sort_by(|a, b| {
        let folders = (b.kind == Kind::Folder).cmp(&(a.kind == Kind::Folder));
        let names = natural(&a.name, &b.name);
        let key = match by {
            SortBy::Name => names,
            SortBy::Size => a.size.cmp(&b.size),
            SortBy::Modified => a.modified.cmp(&b.modified),
            SortBy::Type => ext_of(&a.path).cmp(&ext_of(&b.path)),
        };
        folders.then(if descending { key.reverse() } else { key }).then(names)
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
    fn numbers_sort_by_value() {
        let mut v = vec!["shot10", "Shot2", "shot1", "shot010"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["shot1", "Shot2", "shot010", "shot10"]);
    }
}
