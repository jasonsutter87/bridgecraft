//! Capture One's `.cocatalogdb`, which is in a folder that ends in `.cocatalog`. The layout is as @evanwitek
//! wrote it down from catalogs of Capture One 12 and 13 (#89), and tried on real ones of all three versions.
//! What the color tags mean and how photos get keywords isn't known, so only stars and albums are read.
use crate::sql::Db;
use crate::{is_word, Album, App, Catalog, Folder, Photo, Refused, MOST_ALBUMS, MOST_FOLDERS, MOST_LINKS, MOST_PHOTOS};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

const VERSIONS: [i64; 3] = [1200, 1310, 1431];
/// The layer that says what a variant has in the end.
const COMBINED: &str = "VariantCombinedLayer";
/// A collection that the person filled. The others are folders, searches, the trash and such.
const ALBUM: &str = "AlbumCollection";
/// For all photos together. Each has a few.
const MOST_VARIANTS: usize = 5_000_000;

struct Image { folder: u32, name: String }

pub fn read(db: &Db, file: &Path) -> Result<Catalog, Refused> {
    // A catalog that was upgraded keeps a row for each version it had. The newest one says how it looks now.
    let version = db.one("SELECT max(CAST(ZVERSION AS INTEGER)) FROM ZVERSIONINFO WHERE ?1 = ''", "")?.unwrap_or(0);
    if !VERSIONS.contains(&version) { return Err(Refused::Version(App::CaptureOne, version)) }
    let mut all = Catalog::new(App::CaptureOne);
    let folders = read_folders(db, &mut all, file.parent().unwrap_or(Path::new("")))?;
    let images = read_images(db, &folders)?;
    let stars = read_stars(db)?;
    let photos = read_variants(db, &mut all, images, &stars)?;
    match read_albums(db, &photos) {
        Ok(albums) => all.albums = albums,
        // The stars are right all the same.
        Err(Refused::Damaged(_)) => all.no_albums = true,
        Err(why) => return Err(why),
    }
    Ok(all)
}

/// Gives the place in the catalog's list by the number of a location. Two locations can be one folder.
fn read_folders(db: &Db, all: &mut Catalog, home: &Path) -> Result<HashMap<i64, u32>, Refused> {
    let (mut known, mut places) = (HashMap::new(), HashMap::new());
    db.each("SELECT Z_PK, ZISRELATIVE, ZMACROOT, ZRELATIVEPATH FROM ZPATHLOCATION ORDER BY Z_PK", MOST_FOLDERS, |r| {
        let (own, root, inside): (Option<i64>, Option<String>, Option<String>) = (r.get(1)?, r.get(2)?, r.get(3)?);
        let folder = folder(own == Some(1), &root.unwrap_or_default(), &inside.unwrap_or_default(), home);
        let at = *places.entry(folder.path.clone()).or_insert_with(|| { all.folders.push(folder); all.folders.len() as u32 - 1 });
        known.insert(r.get(0)?, at);
        Ok(())
    })?;
    Ok(known)
}

/// Photos that Capture One keeps itself are in the catalog's own folder, and never outside it. They are left alone, see `places`. A path that has
/// no beginning, as from Windows, leads nowhere: those photos count as missing.
fn folder(own: bool, root: &str, inside: &str, home: &Path) -> Folder {
    let rest = inside.trim_matches('/');
    let path: PathBuf = if own && stays_inside(rest) { home.join(rest) }
        else if !own && root.starts_with('/') { [root.trim_end_matches('/'), rest].join("/").into() }
        else { rest.into() };
    Folder { path, on_some_drive: false, in_catalog: own }
}
/// Only names of folders, none of which leads up or elsewhere.
fn stays_inside(p: &str) -> bool { Path::new(p).components().all(|c| matches!(c, Component::Normal(_))) }

/// Not what is in its trash.
fn read_images(db: &Db, folders: &HashMap<i64, u32>) -> Result<HashMap<i64, Image>, Refused> {
    let mut images = HashMap::new();
    db.each("SELECT Z_PK, ZIMAGELOCATION, ZIMAGEFILENAME FROM ZIMAGE WHERE coalesce(ZISTRASHED, 0) = 0 AND ZIMAGELOCATION IS NOT NULL AND ZIMAGEFILENAME IS NOT NULL", MOST_PHOTOS, |r| {
        if let Some(&folder) = folders.get(&r.get(1)?) { images.insert(r.get(0)?, Image { folder, name: r.get(2)? }); }
        Ok(())
    })?;
    Ok(images)
}

/// The stars of each variant, by its number.
fn read_stars(db: &Db) -> Result<HashMap<i64, i8>, Refused> {
    let mut stars = HashMap::new();
    if db.one("SELECT count(*) FROM (SELECT 1 FROM ZVARIANTLAYER WHERE ?1 = '' LIMIT 1)", "")? != Some(1) { return Ok(stars) }
    let kind = number_of(db, COMBINED)?;
    let ask = format!("SELECT layer.ZVARIANT, ZBASIC_RATING FROM ZVARIANTLAYER AS layer JOIN ZVARIANTMETADATA AS meta ON meta.Z_PK = layer.ZMETADATA WHERE layer.Z_ENT = {kind} AND layer.ZVARIANT IS NOT NULL ORDER BY layer.Z_PK");
    db.each(&ask, MOST_VARIANTS, |r| {
        stars.entry(r.get(0)?).or_insert(r.get::<_, Option<i64>>(1)?.unwrap_or(0).clamp(0, 5) as i8);
        Ok(())
    })?;
    // Its layers are there, but not where we look. That is better said than taken for a catalog without stars.
    if stars.is_empty() { return Err(Refused::Damaged(COMBINED.into())) }
    Ok(stars)
}

/// The number that a catalog uses for a kind of thing, which another catalog may use for something else.
/// We know that the names are in ZENTITIES, but not in which column the number is, so it has to be that kind's alone.
fn number_of(db: &Db, kind: &str) -> Result<i64, Refused> {
    for column in ["Z_ENT", "Z_PK"] {
        if db.one("SELECT count(*) FROM pragma_table_info('ZENTITIES') WHERE name = ?1", column)? != Some(1) { continue }
        let Some(n) = db.one(&format!("SELECT CAST(coalesce({column}, 0) AS INTEGER) FROM ZENTITIES WHERE ZNAME = ?1"), kind)? else { break };
        if db.one(&format!("SELECT count(*) FROM ZENTITIES WHERE {column} = CAST(?1 AS INTEGER)"), &n.to_string())? == Some(1) { return Ok(n) }
    }
    Err(Refused::Damaged(kind.into()))
}

/// A photo can have several variants, each with its own stars. They are one file, so the one that was made first
/// speaks for it, whatever the others have. Gives the place in the catalog's list by the number of an image.
fn read_variants(db: &Db, all: &mut Catalog, mut images: HashMap<i64, Image>, stars: &HashMap<i64, i8>) -> Result<HashMap<i64, u32>, Refused> {
    let (mut seen, mut files) = (HashMap::new(), HashMap::new());
    db.each("SELECT Z_PK, ZIMAGE FROM ZVARIANT WHERE ZIMAGE IS NOT NULL ORDER BY Z_PK", MOST_VARIANTS, |r| {
        let of: i64 = r.get(1)?;
        if seen.contains_key(&of) { all.versions += 1; return Ok(()) }
        let Some(i) = images.remove(&of) else { return Ok(()) };
        let next = all.photos.len() as u32;
        let at = *files.entry((i.folder, i.name.clone())).or_insert(next);
        seen.insert(of, at);
        // The same file, imported there twice.
        if at != next { all.versions += 1; return Ok(()) }
        let rating = stars.get(&r.get(0)?).copied().unwrap_or(0);
        all.photos.push(Photo { folder: i.folder, name: i.name, rating, ..Default::default() });
        Ok(())
    })?;
    Ok(seen)
}

/// The albums that have photos. Which photos are in one is in either of two places, and catalogs of the same version
/// differ in that, so it goes by what is there.
fn read_albums(db: &Db, photos: &HashMap<i64, u32>) -> Result<Vec<Album>, Refused> {
    let has = |table: &str, column: &str| Ok::<_, Refused>(db.has(&[table])? && db.one(&format!("SELECT count(*) FROM pragma_table_info('{table}') WHERE name = ?1"), column)? == Some(1));
    // @evanwitek listed what else a collection has, but not where its name is. It is there for keywords.
    if !has("ZCOLLECTION", "ZNAME")? { return Err(Refused::Damaged("ZCOLLECTION".into())) }
    let some = |table: &str| Ok::<_, Refused>(has(table, "ZIMAGE")? && db.one(&format!("SELECT count(*) FROM (SELECT 1 FROM {table} WHERE ?1 = '' LIMIT 1)"), "")? == Some(1));
    let links = if some("ZIMAGEINCOLLECTION")? { "SELECT ZCOLLECTION, ZIMAGE FROM ZIMAGEINCOLLECTION WHERE ZCOLLECTION IS NOT NULL AND ZIMAGE IS NOT NULL ORDER BY Z_PK" }
        else if some("ZSTACKIMAGELINK")? { "SELECT ZSTACK.ZCOLLECTION, link.ZIMAGE FROM ZSTACKIMAGELINK AS link JOIN ZSTACK ON ZSTACK.Z_PK = link.ZSTACK WHERE ZSTACK.ZCOLLECTION IS NOT NULL AND link.ZIMAGE IS NOT NULL ORDER BY link.Z_PK" }
        else { return Ok(vec![]) };
    let kind = number_of(db, ALBUM)?;
    let (mut names, mut parents) = (vec![], HashMap::new());
    db.each("SELECT Z_PK, Z_ENT, ZNAME, ZPARENT FROM ZCOLLECTION ORDER BY Z_PK", MOST_FOLDERS, |r| {
        let (id, name): (i64, String) = (r.get(0)?, r.get::<_, Option<String>>(2)?.unwrap_or_default().trim().to_owned());
        if r.get::<_, Option<i64>>(1)? == Some(kind) && names.len() < MOST_ALBUMS && is_word(&name) { names.push((id, name.clone(), r.get::<_, Option<i64>>(3)?)) }
        parents.insert(id, name);
        Ok(())
    })?;
    let place: HashMap<i64, usize> = names.iter().enumerate().map(|(i, n)| (n.0, i)).collect();
    let mut inside = vec![vec![]; names.len()];
    let mut known = HashSet::new();
    db.each(links, MOST_LINKS, |r| {
        let (Some(&album), Some(&photo)) = (place.get(&r.get(0)?), photos.get(&r.get(1)?)) else { return Ok(()) };
        if known.insert((album, photo)) { inside[album].push(photo) }
        Ok(())
    })?;
    let mut times: HashMap<&str, usize> = HashMap::new();
    for (_, name, _) in &names { *times.entry(name).or_default() += 1 }
    // Two of one name are told apart by the project or group they are in.
    let full = |name: &str, up: Option<i64>| match up.and_then(|u| parents.get(&u)).filter(|p| times[name] > 1 && is_word(p)) { Some(p) => format!("{name} ({p})"), None => name.to_owned() };
    Ok(names.iter().zip(inside).filter(|(_, photos)| !photos.is_empty()).map(|((_, name, up), photos)| Album { name: full(name, *up), photos }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_folder_is_on_the_mac_or_inside_the_catalog_and_nowhere_else() {
        let f = |own, root, inside| folder(own, root, inside, Path::new("/me/My.cocatalog")).path;
        assert_eq!(f(false, "/", "Users/me/rome"), Path::new("/Users/me/rome"));
        assert_eq!(f(false, "/Volumes/Big", "/rome/"), Path::new("/Volumes/Big/rome"));
        assert_eq!(f(true, "", "Originals/2020/1"), Path::new("/me/My.cocatalog/Originals/2020/1"));
        for (own, root, inside) in [(true, "/", "Originals/../../secret"), (true, "", "../x"), (false, "", "photos/rome"), (false, "C:\\", "photos"), (false, "photos", "rome")] { assert!(!f(own, root, inside).is_absolute(), "{own} {root} {inside}") }
        assert_eq!(f(true, "/", "/etc"), Path::new("/me/My.cocatalog/etc"));
    }
}
