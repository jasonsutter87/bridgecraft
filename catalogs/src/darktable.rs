//! darktable's `library.db`, and `data.db` beside it, which has the names of its tags. The layout was
//! compared with databases that darktable's own source makes (55 and 10), and with its changes from 29 to 57.
//! Before 29, rejected photos were noted another way.
use crate::sql::Db;
use crate::{App, Catalog, Folder, Photo, Refused, MOST_FOLDERS, MOST_LINKS, MOST_PHOTOS, MOST_WORDS};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

const LIBRARY: std::ops::RangeInclusive<i64> = 29..=57;
const DATA: std::ops::RangeInclusive<i64> = 3..=13;
/// In its flags for a photo, the stars are the lowest three bits.
const STARS: i64 = 7;
const REJECTED: i64 = 8;
/// In its flags for a tag: only a heading for others, or not meant for anyone else.
const HEADING: i64 = 1;
const PRIVATE: i64 = 2;
const LABELS: [&str; 5] = ["Red", "Yellow", "Green", "Blue", "Purple"];

pub fn read(db: &Db, file: &Path, stop: &Arc<AtomicBool>) -> Result<Catalog, Refused> {
    check(db, LIBRARY)?;
    let mut all = Catalog::new(App::Darktable);
    let folders = read_folders(db, &mut all)?;
    let photos = read_photos(db, &mut all, &folders)?;
    read_labels(db, &mut all, &photos)?;
    let data = file.with_file_name("data.db");
    if data.is_file() { read_words(db, &Db::open(&data, stop)?, &mut all, &photos)? } else { all.no_words = true }
    Ok(all)
}

fn check(db: &Db, versions: std::ops::RangeInclusive<i64>) -> Result<(), Refused> {
    let version = db.one("SELECT CAST(value AS INTEGER) FROM db_info WHERE key = ?1", "version")?.unwrap_or(0);
    if versions.contains(&version) { Ok(()) } else { Err(Refused::Version(App::Darktable, version)) }
}

fn read_folders(db: &Db, all: &mut Catalog) -> Result<HashMap<i64, u32>, Refused> {
    let mut known = HashMap::new();
    db.each("SELECT id, folder FROM film_rolls ORDER BY id", MOST_FOLDERS, |r| {
        known.insert(r.get(0)?, all.folders.len() as u32);
        all.folders.push(Folder { path: r.get::<_, String>(1)?.into(), on_some_drive: false, in_catalog: false });
        Ok(())
    })?;
    Ok(known)
}

/// A photo can be there several times, with other edits. They are one file, so the first one speaks for it.
fn read_photos(db: &Db, all: &mut Catalog, folders: &HashMap<i64, u32>) -> Result<HashMap<i64, usize>, Refused> {
    let mut known = HashMap::new();
    db.each("SELECT id, film_id, filename, flags FROM images WHERE film_id IS NOT NULL AND filename IS NOT NULL ORDER BY film_id, filename, version, id", MOST_PHOTOS, |r| {
        let Some(&folder) = folders.get(&r.get(1)?) else { return Ok(()) };
        let (name, flags): (String, i64) = (r.get(2)?, r.get::<_, Option<i64>>(3)?.unwrap_or(0));
        if all.photos.last().is_some_and(|p| p.folder == folder && p.name == name) { all.versions += 1; return Ok(()) }
        known.insert(r.get(0)?, all.photos.len());
        let rating = if flags & REJECTED != 0 { -1 } else { (flags & STARS).min(5) as i8 };
        all.photos.push(Photo { folder, name, rating, ..Default::default() });
        Ok(())
    })?;
    Ok(known)
}

/// A photo can have several of them there, and one here.
fn read_labels(db: &Db, all: &mut Catalog, photos: &HashMap<i64, usize>) -> Result<(), Refused> {
    db.each("SELECT imgid, color FROM color_labels ORDER BY imgid, color", MOST_LINKS, |r| {
        let Some(&at) = photos.get(&r.get(0)?) else { return Ok(()) };
        let color: i64 = r.get(1)?;
        let name = usize::try_from(color).ok().and_then(|c| LABELS.get(c)).copied();
        match name {
            Some(l) if all.photos[at].label.is_none() => all.photos[at].label = Some(l),
            Some(l) => all.count_other(l),
            None => all.count_other(&color.to_string()),
        }
        Ok(())
    })
}

fn read_words(db: &Db, data: &Db, all: &mut Catalog, photos: &HashMap<i64, usize>) -> Result<(), Refused> {
    if !data.has(&["db_info", "tags"])? { return Err(Refused::Unknown) }
    check(data, DATA)?;
    let mut used = HashSet::new();
    db.each("SELECT DISTINCT tagid FROM tagged_images", MOST_WORDS, |r| { used.insert(r.get::<_, i64>(0)?); Ok(()) })?;
    let (mut tags, mut words) = (HashMap::new(), HashMap::new());
    data.each("SELECT id, name, flags FROM tags WHERE name IS NOT NULL ORDER BY id", MOST_WORDS, |r| {
        let (id, name, flags): (i64, String, i64) = (r.get(0)?, r.get(1)?, r.get::<_, Option<i64>>(2)?.unwrap_or(0));
        let Some(word) = word_of(&name, flags).filter(|_| used.contains(&id)) else { return Ok(()) };
        tags.insert(id, *words.entry(word.to_owned()).or_insert_with(|| { all.words.push(word.into()); all.words.len() as u32 - 1 }));
        Ok(())
    })?;
    db.each("SELECT imgid, tagid FROM tagged_images ORDER BY imgid, tagid", MOST_LINKS, |r| {
        let (Some(&at), Some(&w)) = (photos.get(&r.get(0)?), tags.get(&r.get(1)?)) else { return Ok(()) };
        all.photos[at].give(w);
        Ok(())
    })
}

/// "places|italy|rome" is the keyword "rome". What begins with "darktable|" is its own.
fn word_of(tag: &str, flags: i64) -> Option<&str> {
    if flags & (HEADING | PRIVATE) != 0 || tag == "darktable" || tag.starts_with("darktable|") { return None }
    tag.rsplit('|').next().map(str::trim).filter(|w| crate::is_word(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_tag_is_its_last_part_unless_it_is_darktables_own() {
        let w = |t| word_of(t, 0);
        assert_eq!((w("places|italy|rome"), w("rome"), w("darktable|format|jpg"), w("darktable"), w("a|"), w("darktables")), (Some("rome"), Some("rome"), None, None, None, Some("darktables")));
        assert_eq!((word_of("a", HEADING), word_of("a", PRIVATE), word_of("a", 4)), (None, None, Some("a")));
    }
}
