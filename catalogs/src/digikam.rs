//! digiKam's `digikam4.db`. Its layout was compared with a database that digiKam made (version 6), and
//! with what digiKam's own source makes now (version 17). What is read here is the same in both.
use crate::sql::Db;
use crate::{App, Catalog, Folder, Photo, Refused, MOST_FOLDERS, MOST_LINKS, MOST_PHOTOS, MOST_WORDS};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const VERSIONS: std::ops::RangeInclusive<i64> = 6..=17;
/// Holds the tags that digiKam uses for itself. Labels are among them.
const OWN: &str = "_Digikam_Internal_Tags_";
/// How deep tags can be in each other, in case they go around in a circle.
const DEEPEST: usize = 100;

struct Tag { above: i64, name: String }
/// What a tag means for a photo that has it.
#[derive(Clone, Debug, PartialEq)]
enum Means { Word(u32), Label(&'static str), OtherLabel(String), Rejected, Nothing }

pub fn read(db: &Db) -> Result<Catalog, Refused> {
    let version = db.one("SELECT CAST(value AS INTEGER) FROM Settings WHERE keyword = ?1", "DBVersion")?.unwrap_or(0);
    if !VERSIONS.contains(&version) { return Err(Refused::Version(App::Digikam, version)) }
    let mut all = Catalog::new(App::Digikam);
    let folders = read_folders(db, &mut all)?;
    let photos = read_photos(db, &mut all, &folders)?;
    let means = read_tags(db, &mut all)?;
    give_tags(db, &mut all, &photos, &means)?;
    Ok(all)
}

/// Each album is a folder in one of the collections. Gives the place in the catalog's list by its number.
fn read_folders(db: &Db, all: &mut Catalog) -> Result<HashMap<i64, u32>, Refused> {
    let mut known = HashMap::new();
    db.each("SELECT Albums.id, identifier, specificPath, relativePath FROM Albums JOIN AlbumRoots ON AlbumRoots.id = albumRoot ORDER BY Albums.id", MOST_FOLDERS, |r| {
        let (which, top, inside): (Option<String>, Option<String>, String) = (r.get(1)?, r.get(2)?, r.get(3)?);
        known.insert(r.get(0)?, all.folders.len() as u32);
        all.folders.push(folder(&which.unwrap_or_default(), &top.unwrap_or_default(), &inside));
        Ok(())
    })?;
    Ok(known)
}

/// A collection is known by its folder, or by its drive and a path from the top of that.
fn folder(which: &str, top: &str, inside: &str) -> Folder {
    let start = ["path", "mountpath"].iter().find_map(|k| asked(which, k));
    let parts: Vec<&str> = [start.as_deref().unwrap_or(""), top, inside].iter().map(|p| p.trim_matches('/')).filter(|p| !p.is_empty()).collect();
    let path = parts.join("/");
    match start {
        Some(s) => Folder { path: Path::new(&if s.starts_with('/') { format!("{}{path}", if s.starts_with("//") { "//" } else { "/" }) } else { path }).into(), on_some_drive: false, in_catalog: false },
        None => Folder { path: path.into(), on_some_drive: true, in_catalog: false },
    }
}

/// The value of a key in "volumeid:?uuid=…&path=…".
fn asked(address: &str, key: &str) -> Option<String> {
    address.split_once('?')?.1.split('&').filter_map(|p| p.split_once('=')).find(|p| p.0 == key).map(|p| plain(p.1))
}
/// "%20" is a space.
fn plain(text: &str) -> String {
    let (b, mut out, mut i) = (text.as_bytes(), vec![], 0);
    while i < b.len() {
        let code = (b[i] == b'%').then(|| text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Those that digiKam still shows. Not what it moved to the trash.
fn read_photos(db: &Db, all: &mut Catalog, folders: &HashMap<i64, u32>) -> Result<HashMap<i64, usize>, Refused> {
    let mut known = HashMap::new();
    db.each("SELECT Images.id, album, name, rating FROM Images LEFT JOIN ImageInformation ON imageid = Images.id WHERE status = 1 AND album IS NOT NULL ORDER BY Images.id", MOST_PHOTOS, |r| {
        let Some(&folder) = folders.get(&r.get(1)?) else { return Ok(()) };
        let stars = r.get::<_, Option<i64>>(3)?.unwrap_or(0);
        known.insert(r.get(0)?, all.photos.len());
        all.photos.push(Photo { folder, name: r.get(2)?, rating: stars.clamp(0, 5) as i8, ..Default::default() });
        Ok(())
    })?;
    Ok(known)
}

fn read_tags(db: &Db, all: &mut Catalog) -> Result<HashMap<i64, Means>, Refused> {
    let mut tags = HashMap::new();
    db.each("SELECT id, pid, name FROM Tags", MOST_WORDS, |r| {
        tags.insert(r.get(0)?, Tag { above: r.get::<_, Option<i64>>(1)?.unwrap_or(0), name: r.get(2)? });
        Ok(())
    })?;
    // Faces that nobody has named yet, and more of what digiKam uses for itself.
    let mut aside = HashSet::new();
    db.each("SELECT tagid FROM TagProperties WHERE property IN ('internalTag', 'unknownPerson', 'unconfirmedPerson', 'ignoredPerson')", MOST_WORDS, |r| { aside.insert(r.get::<_, i64>(0)?); Ok(()) })?;
    let mut words = HashMap::new();
    Ok(tags.iter().map(|(id, tag)| (*id, meaning(*id, tag, &tags, &aside, |w| *words.entry(w.to_owned()).or_insert_with(|| { all.words.push(w.into()); all.words.len() as u32 - 1 })))).collect())
}

fn meaning(id: i64, tag: &Tag, tags: &HashMap<i64, Tag>, aside: &HashSet<i64>, mut word: impl FnMut(&str) -> u32) -> Means {
    if is_own(id, tags) { return own_meaning(&tag.name) }
    let name = tag.name.trim();
    if aside.contains(&id) || !crate::is_word(name) || name == "_Digikam_root_tag_" { Means::Nothing } else { Means::Word(word(name)) }
}

fn is_own(mut id: i64, tags: &HashMap<i64, Tag>) -> bool {
    for _ in 0..DEEPEST {
        let Some(t) = tags.get(&id) else { return false };
        if t.name == OWN { return true }
        id = t.above;
    }
    false
}

fn own_meaning(name: &str) -> Means {
    if name == "Pick Label Rejected" { return Means::Rejected }
    match name.strip_prefix("Color Label ") {
        None | Some("None") => Means::Nothing,
        Some("Red") => Means::Label("Red"), Some("Yellow") => Means::Label("Yellow"), Some("Green") => Means::Label("Green"), Some("Blue") => Means::Label("Blue"),
        Some(other) => Means::OtherLabel(other.into()),
    }
}

fn give_tags(db: &Db, all: &mut Catalog, photos: &HashMap<i64, usize>, means: &HashMap<i64, Means>) -> Result<(), Refused> {
    db.each("SELECT imageid, tagid FROM ImageTags ORDER BY imageid, tagid", MOST_LINKS, |r| {
        let (Some(&at), Some(m)) = (photos.get(&r.get(0)?), means.get(&r.get(1)?)) else { return Ok(()) };
        let p = &mut all.photos[at];
        match m {
            Means::Word(w) => p.give(*w),
            Means::Label(l) => p.label = Some(l),
            Means::OtherLabel(l) => all.count_other(l),
            Means::Rejected => p.rating = -1,
            Means::Nothing => {}
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_folder_is_known_by_its_path_or_from_the_top_of_a_drive() {
        let f = |a, b, c| { let f = folder(a, b, c); (f.path.to_str().unwrap().to_owned(), f.on_some_drive) };
        assert_eq!(f("volumeid:?path=/home/a%20b/Pictures", "/", "/2020/rome"), ("/home/a b/Pictures/2020/rome".into(), false));
        assert_eq!(f("volumeid:?uuid=800b21c2", "/vivo/photos", "/"), ("vivo/photos".into(), true));
        assert_eq!(f("networkshareid:?mountpath=/mnt/nas&mountpath=/media/nas", "/", "/x"), ("/mnt/nas/x".into(), false));
        assert_eq!(f("volumeid:?path=C:/Users/me", "/", "/x"), ("C:/Users/me/x".into(), false));
        assert_eq!(f("networkshareid:?mountpath=//nas/photos", "/", "/x"), ("//nas/photos/x".into(), false));
        assert_eq!(f("", "", "/"), ("".into(), true));
        assert_eq!((plain("a%2"), plain("%zz%41"), plain("ü%")), ("a%2".into(), "%zzA".into(), "ü%".into()));
    }
}
