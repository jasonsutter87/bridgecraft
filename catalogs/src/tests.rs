//! Reads small databases with the tables and columns that the apps have, where BridgeCraft looks at them.
use crate::places::{find, Found};
use crate::plan::{edits, Choice, Outlook};
use crate::*;
use bridgecraft_core::meta::Edit;
use bridgecraft_core::xmp::Tags;
use rusqlite::Connection;
use std::fs;
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

const DIGIKAM: &str = "
CREATE TABLE Settings (keyword TEXT NOT NULL UNIQUE, value TEXT);
CREATE TABLE AlbumRoots (id INTEGER PRIMARY KEY, label TEXT, status INTEGER, type INTEGER, identifier TEXT, specificPath TEXT);
CREATE TABLE Albums (id INTEGER PRIMARY KEY, albumRoot INTEGER, relativePath TEXT);
CREATE TABLE Images (id INTEGER PRIMARY KEY, album INTEGER, name TEXT, status INTEGER);
CREATE TABLE ImageInformation (imageid INTEGER PRIMARY KEY, rating INTEGER);
CREATE TABLE Tags (id INTEGER PRIMARY KEY, pid INTEGER, name TEXT);
CREATE TABLE TagProperties (tagid INTEGER, property TEXT, value TEXT);
CREATE TABLE ImageTags (imageid INTEGER, tagid INTEGER);
INSERT INTO Settings VALUES ('DBVersion', '17');
INSERT INTO Albums VALUES (1, 1, '/'), (2, 1, '/rome');
INSERT INTO Images VALUES (1, 1, 'a.jpg', 1), (2, 2, 'b.jpg', 1), (3, 2, 'c.jpg', 1), (4, NULL, 'gone.jpg', 3), (5, 2, 'bin.jpg', 3);
INSERT INTO ImageInformation VALUES (1, 4), (2, -1), (3, 5);
INSERT INTO Tags VALUES (1, 0, '_Digikam_Internal_Tags_'), (2, 1, 'Color Label Green'), (3, 1, 'Color Label Orange'), (4, 1, 'Pick Label Rejected'),
  (5, 0, 'Places'), (6, 5, 'Rome'), (7, 0, 'People'), (8, 7, 'Unknown'), (9, 7, 'Ana'), (10, 11, 'round'), (11, 10, 'and round'), (12, 1, 'Color Label None'), (13, 0, 'Color Label Red');
INSERT INTO TagProperties VALUES (8, 'unknownPerson', NULL), (9, 'person', 'Ana');
INSERT INTO ImageTags VALUES (1, 2), (1, 6), (1, 9), (2, 3), (2, 8), (2, 10), (2, 13), (3, 4), (3, 12), (99, 6);";

const DARKTABLE: &str = "
CREATE TABLE db_info (key VARCHAR PRIMARY KEY, value VARCHAR);
CREATE TABLE film_rolls (id INTEGER PRIMARY KEY, folder VARCHAR(1024) NOT NULL);
CREATE TABLE images (id INTEGER PRIMARY KEY, film_id INTEGER, filename VARCHAR, flags INTEGER, version INTEGER);
CREATE TABLE color_labels (imgid INTEGER, color INTEGER);
CREATE TABLE tagged_images (imgid INTEGER, tagid INTEGER);
INSERT INTO db_info VALUES ('version', '57');
INSERT INTO images VALUES (1, 1, 'a.nef', 1027, 1), (2, 1, 'a.nef', 5, 0), (3, 1, 'b.nef', 11, 0), (4, 1, 'c.nef', NULL, 0);
INSERT INTO color_labels VALUES (2, 4), (2, 1), (1, 0), (3, 9);
INSERT INTO tagged_images VALUES (2, 1), (2, 2), (2, 3), (3, 4), (1, 5);";
const DARKTABLE_WORDS: &str = "
CREATE TABLE db_info (key VARCHAR PRIMARY KEY, value VARCHAR);
CREATE TABLE tags (id INTEGER PRIMARY KEY, name VARCHAR, synonyms VARCHAR, flags INTEGER);
INSERT INTO db_info VALUES ('version', '13');
INSERT INTO tags VALUES (1, 'places|rome', NULL, 0), (2, 'darktable|format|nef', NULL, 0), (3, 'cities|rome', NULL, NULL), (4, 'secret', NULL, 2), (5, 'other', NULL, 0), (6, 'unused', NULL, 0);";

fn make(file: &Path, sql: &str) { Connection::open(file).unwrap().execute_batch(sql).unwrap() }
fn go() -> Arc<AtomicBool> { Default::default() }
fn words(all: &Catalog, i: usize) -> Vec<&str> { all.photos[i].keywords.iter().map(|&w| all.words[w as usize].as_str()).collect() }
fn digikam(d: &Path, photos: &Path) -> PathBuf {
    let file = d.join("digikam4.db");
    make(&file, DIGIKAM);
    let at = photos.to_str().unwrap().replace('\\', "/").replace(' ', "%20");
    Connection::open(&file).unwrap().execute("INSERT INTO AlbumRoots VALUES (1, 'x', 0, 1, ?1, '/')", [format!("volumeid:?path={at}")]).unwrap();
    file
}
fn darktable(d: &Path, photos: &str) -> PathBuf {
    let file = d.join("library.db");
    make(&file, DARKTABLE);
    make(&d.join("data.db"), DARKTABLE_WORDS);
    Connection::open(&file).unwrap().execute("INSERT INTO film_rolls VALUES (1, ?1)", [photos]).unwrap();
    file
}
/// Real folders on a Mac are behind links, which would look like another place.
fn folder() -> (tempfile::TempDir, PathBuf) { let d = tempfile::tempdir().unwrap(); let p = d.path().canonicalize().unwrap(); (d, if cfg!(windows) { p.to_str().unwrap().trim_start_matches(r"\\?\").into() } else { p }) }

/// SQLite's limit on memory is for the whole program. A test that uses all of it has to be alone, or others run out.
static MEMORY: RwLock<()> = RwLock::new(());
fn scratch() -> ((tempfile::TempDir, RwLockReadGuard<'static, ()>), PathBuf) {
    let turn = MEMORY.read().unwrap_or_else(|e| e.into_inner());
    let (keep, d) = folder();
    ((keep, turn), d)
}
fn scratch_alone() -> ((tempfile::TempDir, RwLockWriteGuard<'static, ()>), PathBuf) {
    // It doesn't queue up: a test that has one folder and wants another would wait for it, and it for that test.
    let turn = loop {
        match MEMORY.try_write() {
            Ok(turn) => break turn,
            Err(std::sync::TryLockError::Poisoned(e)) => break e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(1)),
        }
    };
    let (keep, d) = folder();
    ((keep, turn), d)
}

#[test]
fn digikam_gives_stars_labels_and_keywords() {
    let (_keep, d) = scratch();
    let file = digikam(&d, &d.join("my photos"));
    let was = fs::read(&file).unwrap();
    let all = read(&d, &go()).unwrap();
    assert_eq!((all.app, all.photos.len(), all.photos[0].name.as_str()), (App::Digikam, 3, "a.jpg"), "not what is in its trash");
    assert_eq!(all.photos.iter().map(|p| (p.rating, p.label)).collect::<Vec<_>>(), [(4, Some("Green")), (0, None), (-1, None)]);
    assert_eq!((words(&all, 0), words(&all, 1)), (vec!["Rome", "Ana"], vec!["round", "Color Label Red"]), "nothing of its own, and no unnamed face");
    assert_eq!(all.other_labels, [("Orange".to_owned(), 1)]);
    assert_eq!(all.folders.iter().map(|f| f.path.clone()).collect::<Vec<_>>(), [d.join("my photos"), d.join("my photos").join("rome")]);
    assert_eq!((fs::read(&file).unwrap() == was, fs::read_dir(&d).unwrap().count()), (true, 1), "nothing written, not even beside it");
}

#[test]
fn darktable_gives_one_photo_for_all_its_edits() {
    let (_keep, d) = scratch();
    let file = darktable(&d, "/photos/2020");
    let all = read(&file, &go()).unwrap();
    assert_eq!(all.photos.iter().map(|p| (p.name.as_str(), p.rating, p.label)).collect::<Vec<_>>(), [("a.nef", 5, Some("Yellow")), ("b.nef", -1, None)]);
    assert_eq!((words(&all, 0), words(&all, 1).len(), all.versions), (vec!["rome"], 0, 1), "once each, and nothing private");
    assert_eq!(all.other_labels, [("Purple".to_owned(), 1), ("9".to_owned(), 1)]);
    fs::remove_file(d.join("data.db")).unwrap();
    let all = read(&file, &go()).unwrap();
    assert!(all.no_words && all.words.is_empty() && all.photos[0].rating == 5);
}

#[test]
fn what_nobody_checked_is_refused() {
    let (_keep, d) = scratch();
    let no = |at: &Path| read(at, &go()).unwrap_err();
    assert_eq!(no(&d), Refused::Missing);
    let file = digikam(&d, &d);
    make(&file, "UPDATE Settings SET value = '18'");
    assert_eq!(no(&file), Refused::Version(App::Digikam, 18));
    make(&file, "UPDATE Settings SET value = 'x'");
    assert_eq!(no(&file), Refused::Version(App::Digikam, 0));
    let other = d.join("other.db");
    make(&other, "CREATE TABLE a (b)");
    assert_eq!(no(&other), Refused::Unknown);
    fs::write(&other, "this is a letter to someone, and long enough to look like a file with a header in it, as a database has. ".repeat(20)).unwrap();
    assert_eq!(no(&other), Refused::Unknown);
    fs::write(&other, "").unwrap();
    assert_eq!(no(&other), Refused::Unknown);
    darktable(&d, "/x");
    make(&d.join("data.db"), "UPDATE db_info SET value = 14");
    assert_eq!(no(&d.join("library.db")), Refused::Version(App::Darktable, 14));
}

#[test]
fn an_app_that_has_it_open_is_closed_first() {
    let (_keep, d) = scratch();
    let file = digikam(&d, &d);
    for end in ["-wal", "-journal"] {
        let side = d.join(format!("digikam4.db{end}"));
        fs::write(&side, "").unwrap();
        assert!(read(&file, &go()).is_ok());
        fs::write(&side, "not saved yet").unwrap();
        assert_eq!(read(&file, &go()), Err(Refused::InUse), "{end}");
        fs::remove_file(side).unwrap();
    }
}

#[test]
fn a_damaged_catalog_is_an_error_and_no_more() {
    let (_keep, d) = scratch();
    let whole = [digikam(&d, &d), capture_one(&d, 1310)].map(|f| fs::read(f).unwrap());
    let broken = d.join("broken.db");
    for n in 0..600 {
        let whole = &whole[n % 2];
        let mut b = whole.clone();
        // Spread over the file, by a fixed rule, so that each run tries the same.
        for k in 0..8 { let at = (n * 7919 + k * 104_729) % b.len(); b[at] ^= 0x5a ^ n as u8 }
        if n % 5 == 0 { b.truncate(whole.len() * (n % 97) / 97) }
        fs::write(&broken, &b).unwrap();
        if let Ok(all) = read(&broken, &go()) { assert!(all.photos.iter().all(|p| (p.folder as usize) < all.folders.len() && p.keywords.iter().all(|&w| (w as usize) < all.words.len()))) }
    }
}

#[test]
fn a_view_in_place_of_a_table_is_not_run_and_stopping_ends_it() {
    let (_keep, d) = scratch();
    let file = digikam(&d, &d);
    make(&file, "DROP TABLE Images; CREATE VIEW Images AS WITH RECURSIVE n(id) AS (SELECT 1 UNION ALL SELECT id + 1 FROM n) SELECT id, 1 AS album, 'a' AS name, 1 AS status FROM n;");
    assert_eq!(read(&file, &go()), Err(Refused::Unknown));
    let file = darktable(&d, "/x");
    assert_eq!(read(&file, &Arc::new(AtomicBool::new(true))), Err(Refused::Stopped));
}

fn catalog(folders: &[(&str, bool)], photos: &[(u32, &str)]) -> Catalog {
    let mut all = Catalog::new(App::Darktable);
    all.folders = folders.iter().map(|f| Folder { path: f.0.into(), on_some_drive: f.1, in_catalog: false }).collect();
    all.photos = photos.iter().map(|p| Photo { folder: p.0, name: p.1.into(), ..Default::default() }).collect();
    all
}
fn put(p: PathBuf) -> PathBuf { fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(&p, "photo").unwrap(); p }
fn at(all: &Found) -> Vec<(usize, PathBuf)> { all.files.clone() }

#[test]
fn photos_are_where_the_catalog_says_or_where_they_are_now() {
    let (_keep, d) = scratch();
    let (a, b, c) = (put(d.join("here/a.jpg")), put(d.join("new/2019/b.jpg")), put(d.join("new/2020/c.jpg")));
    // Another photo of that name, in a folder that the catalog doesn't mean.
    put(d.join("new/b.jpg"));
    let here = d.join("here");
    let all = catalog(&[(here.to_str().unwrap(), false), ("/old disk/2019", false), (r"/old disk/2020", false)], &[(0, "a.jpg"), (1, "b.jpg"), (2, "c.jpg"), (2, "gone.jpg"), (0, "../new/b.jpg"), (0, "")]);
    let found = find(&all, &[], None, &go());
    assert_eq!((at(&found), found.missing.len()), (vec![(0, a.clone())], 5));
    let found = find(&all, &[], Some(&d.join("new")), &go());
    assert_eq!((at(&found), found.missing.len()), (vec![(0, a), (1, b), (2, c)], 3), "never outside the folder");
    // Only some of the old path is left.
    let deep = put(d.join("copy/photos/x/d.jpg"));
    let all = catalog(&[(r"D:\stuff\photos\x", false)], &[(0, "d.jpg")]);
    assert_eq!(at(&find(&all, &[], Some(&d.join("copy")), &go())), [(0, deep)]);
    // Without their own folders, two photos of one name can't be told apart.
    let all = catalog(&[("/old disk/rome", false), ("/old disk/oslo", false)], &[(0, "a.jpg"), (1, "a.jpg")]);
    assert!(find(&all, &[], Some(&d.join("here")), &go()).files.is_empty());
}

#[test]
fn a_folder_that_could_be_on_two_drives_is_not_guessed() {
    let (_keep, d) = scratch();
    let (one, two) = (d.join("one"), d.join("two"));
    let a = put(one.join("photos/a.jpg"));
    fs::create_dir(&two).unwrap();
    let all = catalog(&[("photos", true), ("../one/photos", true)], &[(0, "a.jpg"), (1, "a.jpg")]);
    let drives = [one, two.clone()];
    assert_eq!(at(&find(&all, &drives, None, &go())), [(0, a)]);
    put(two.join("photos/a.jpg"));
    assert!(find(&all, &drives, None, &go()).files.is_empty());
}

#[test]
fn a_photo_keeps_gets_or_changes_as_chosen_and_a_second_time_does_nothing() {
    let mut all = catalog(&[], &[]);
    all.words = vec!["rome".into(), "sea".into()];
    let photo = Photo { rating: 4, label: Some("Red"), keywords: vec![0, 1], ..Default::default() };
    let has = |rating, label: &str, words: &[&str]| Tags { rating, label: label.into(), keywords: words.iter().map(|w| w.to_string()).collect() };
    let word = |w: &str| Edit::AddKeyword(w.into());
    let (none, some) = (Tags::default(), has(2, "", &["sea"]));
    let (stars, label) = (Edit::Rating(4), Edit::Label("Red".into()));
    for c in crate::plan::CHOICES { assert_eq!(edits(&all, &photo, &none, c), [stars.clone(), label.clone(), word("rome"), word("sea")], "{c:?}") }
    assert_eq!(edits(&all, &photo, &some, Choice::Fill), [label.clone(), word("rome")]);
    assert_eq!(edits(&all, &photo, &some, Choice::Leave), []);
    assert_eq!(edits(&all, &photo, &some, Choice::Replace), [stars, label, word("rome")]);
    for c in crate::plan::CHOICES { assert_eq!(edits(&all, &photo, &has(4, "Red", &["sea", "rome", "own"]), c), []) }
    // The catalog says nothing, so nothing is taken away.
    assert_eq!(edits(&all, &Photo::default(), &some, Choice::Replace), []);
    let mut o = Outlook::default();
    for h in [Some(&none), Some(&some), None] { o.add(&all, &photo, h) }
    assert_eq!(o, Outlook { stars: 3, labels: 3, keywords: 3, differ: 1, change: [2, 1, 2], unread: 1 });
    assert_eq!((o.changes(Choice::Fill), o.changes(Choice::Leave)), (2, 1));
}

/// For a catalog that an app made. It says no names, so that people can show what it says to others:
/// BRIDGECRAFT_CATALOG=file cargo test -p bridgecraft-catalogs real -- --ignored --nocapture
/// With BRIDGECRAFT_CATALOG_NAMES=1 it also shows the first photos.
#[test]
#[ignore = "needs a catalog"]
fn a_real_one_says_what_is_in_it() {
    let all = match read(Path::new(&std::env::var_os("BRIDGECRAFT_CATALOG").unwrap()), &go()) { Ok(all) => all, Err(why) => panic!("Not read: {why:?}") };
    let with = |n: i8| all.photos.iter().filter(|p| p.rating == n).count();
    let inside = all.photos.iter().filter(|p| all.folders[p.folder as usize].in_catalog).count();
    let found = find(&all, &if cfg!(windows) { vec![] } else { vec!["/".into()] }, None, &go());
    println!("{:?}: {} photos have something, {} of them inside the catalog, in {} folders. {} further edits, labels left out {:?}, keywords in a missing file: {}", all.app, all.photos.len(), inside, all.folders.len(), all.versions, all.other_labels, all.no_words);
    println!("Rejected and 1 to 5 stars: {:?}. Files found where the catalog says: {}, not found: {}, left alone inside a catalog: {}", [-1, 1, 2, 3, 4, 5].map(with), found.files.len(), found.missing.len(), found.inside);
    println!("Albums with photos: {}, with this many each: {:?}. Not where we look: {}", all.albums.len(), all.albums.iter().map(|a| a.photos.len()).collect::<Vec<_>>(), all.no_albums);
    if std::env::var_os("BRIDGECRAFT_CATALOG_NAMES").is_none() { return }
    for (i, p) in all.photos.iter().enumerate().take(40) { println!("{:?} {} {:?} {:?} {:?}", all.folders[p.folder as usize], p.name, p.rating, p.label, words(&all, i)) }
}

/// As #89 describes it. The numbers of the entities are made up, and differ between the two versions.
fn capture_one(d: &Path, version: i64) -> PathBuf {
    let (home, column, combined) = (d.join("My.cocatalog"), if version == 1200 { "Z_ENT" } else { "Z_PK" }, if version == 1200 { 31 } else { 7 });
    fs::create_dir_all(&home).unwrap();
    let file = home.join("My.cocatalogdb");
    // In a row of the second kind, Z_ENT says what the row itself is, which is the same for all.
    let own = if version == 1200 { "" } else { ", Z_ENT INTEGER DEFAULT 7" };
    make(&file, &format!("
CREATE TABLE ZVERSIONINFO (Z_PK INTEGER PRIMARY KEY, ZVERSION INTEGER, ZCOMPATIBLEVERSION INTEGER, ZFORMAT INTEGER, ZAUTHOR VARCHAR);
CREATE TABLE ZENTITIES ({column} INTEGER PRIMARY KEY, ZNAME VARCHAR{own});
CREATE TABLE ZPATHLOCATION (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, ZISRELATIVE INTEGER, ZMACROOT VARCHAR, ZWINROOT VARCHAR, ZRELATIVEPATH VARCHAR);
CREATE TABLE ZIMAGE (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, ZIMAGELOCATION INTEGER, ZIMAGEFILENAME VARCHAR, ZDISPLAYNAME VARCHAR, ZISTRASHED INTEGER, ZISINSIDECATALOG INTEGER);
CREATE TABLE ZVARIANT (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, ZIMAGE INTEGER);
CREATE TABLE ZVARIANTLAYER (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, ZVARIANT INTEGER, ZMETADATA INTEGER);
CREATE TABLE ZVARIANTMETADATA (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, ZLAYER INTEGER, ZBASIC_RATING INTEGER, ZBASIC_LABEL VARCHAR, ZCOLOR_TAG_INDEX INTEGER, ZCONTENT_KEYWORDS VARCHAR);
INSERT INTO ZVERSIONINFO (ZVERSION, ZAUTHOR) VALUES ({version}, 'Capture One');
CREATE TABLE ZCOLLECTION (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, ZNAME VARCHAR, ZPARENT INTEGER, ZPROJECT INTEGER, ZCOLLECTIONINDEX INTEGER);
INSERT INTO ZENTITIES ({column}, ZNAME) VALUES ({combined}, 'VariantCombinedLayer'), (40, 'VariantDefaultLayer'), (41, 'VariantAdjustmentLayer'), (50, 'AlbumCollection'), (51, 'ProjectCollection'), (52, 'TrashCollection');
INSERT INTO ZPATHLOCATION VALUES (1, 1, 0, '/', '', 'photos/rome'), (2, 1, 0, '/', '', 'photos/rome/'), (3, 1, 1, '', '', 'Originals/2020/1'), (4, 1, 1, '/', '', 'Originals/../../out'), (5, 1, 0, NULL, 'C:', 'photos');
INSERT INTO ZIMAGE VALUES (1, 1, 1, 'a.nef', 'a', 0, 0), (2, 1, 2, 'b.jpg', 'b', NULL, 0), (3, 1, 3, 'c.jpg', 'c', 0, 1), (4, 1, 1, 'bin.jpg', 'bin', 1, 0), (5, 1, 1, 'plain.jpg', 'plain', 0, 0),
  (6, 1, 4, 'out.jpg', 'out', 0, 1), (7, 1, 5, 'win.jpg', 'win', 0, 0), (8, 1, 2, 'a.nef', 'a', 0, 0), (9, 1, 99, 'nowhere.jpg', '', 0, 0), (10, 1, NULL, NULL, NULL, 0, 0);
INSERT INTO ZVARIANT VALUES (1, 1, 1), (2, 1, 1), (3, 1, 2), (4, 1, 3), (5, 1, 4), (6, 1, 5), (7, 1, 6), (8, 1, 7), (9, 1, 8), (10, 1, 9), (11, 1, NULL), (12, 1, 77);
INSERT INTO ZVARIANTMETADATA (Z_PK, ZBASIC_RATING, ZCOLOR_TAG_INDEX) VALUES (1, 4, 1), (2, 1, 3), (3, 9, 4), (4, 3, 1), (5, 5, 1), (6, NULL, 1), (7, 2, 1), (8, 2, 1), (9, 1, 1), (10, 5, 0), (20, 1, 1);
INSERT INTO ZVARIANTLAYER SELECT Z_PK + 100, {combined}, Z_PK, Z_PK FROM ZVARIANT WHERE Z_PK < 11;
INSERT INTO ZVARIANTLAYER VALUES (1, 40, 1, 20), (2, 41, 1, 20), (300, {combined}, NULL, NULL);"));
    file
}

#[test]
fn capture_one_gives_the_stars_of_the_first_variant() {
    for version in [1200, 1310, 1431] {
        let (_keep, d) = scratch();
        let file = capture_one(&d, version);
        let (home, was) = (file.parent().unwrap(), fs::read(&file).unwrap());
        let all = read(home, &go()).unwrap();
        assert_eq!(Ok(all.clone()), read(&file, &go()));
        let seen: Vec<_> = all.photos.iter().map(|p| (p.name.as_str(), p.rating, all.folders[p.folder as usize].in_catalog)).collect();
        assert_eq!(seen, [("a.nef", 4, false), ("b.jpg", 5, false), ("c.jpg", 3, true), ("out.jpg", 2, true), ("win.jpg", 2, false)], "{version}: not what is in its trash");
        assert_eq!((all.app, all.versions, all.words.len(), all.other_labels.len()), (App::CaptureOne, 2, 0, 0), "another variant, and the same file once more");
        assert!(all.photos.iter().all(|p| p.label.is_none()), "nobody knows yet which color is which");
        put(home.join("Originals/2020/1/c.jpg"));
        put(d.join("out/out.jpg"));
        for now_in in [None, Some(home), Some(&*d)] {
            let found = find(&all, &["/".into()], now_in, &go());
            assert_eq!((at(&found), found.missing.len(), found.inside), (vec![], 3, 2), "{now_in:?}: nothing in the catalog, nor outside it");
        }
        assert!(fs::read(&file).unwrap() == was && !home.join("My.cocatalogdb-journal").exists());
    }
}

/// Rome with photos, one of them twice and one that is in the trash, two called Best in different projects, one without photos, and the trash.
fn albums(file: &Path, stacks: bool) {
    make(file, "INSERT INTO ZCOLLECTION (Z_PK, Z_ENT, ZNAME, ZPARENT) VALUES (1, 51, 'Italy', NULL), (2, 51, 'Spain', NULL), (3, 50, ' Rome ', 1), (4, 50, 'Best', 1), (5, 50, 'Best', 2), (6, 50, 'Empty', 1), (7, 52, 'Trash', NULL), (8, 50, NULL, 1);");
    let links = [(3, 5), (3, 1), (3, 8), (3, 4), (3, 77), (4, 2), (5, 5), (7, 1), (8, 1)];
    for (i, (collection, image)) in links.iter().enumerate() {
        make(file, &if stacks { format!("CREATE TABLE IF NOT EXISTS ZSTACK (Z_PK INTEGER PRIMARY KEY, ZCOLLECTION INTEGER, ZOUTLINE INTEGER); CREATE TABLE IF NOT EXISTS ZSTACKIMAGELINK (Z_PK INTEGER PRIMARY KEY, ZSTACK INTEGER, ZIMAGE INTEGER);
            INSERT INTO ZSTACK VALUES ({}, {collection}, NULL); INSERT INTO ZSTACKIMAGELINK VALUES ({i}, {}, {image});", 100 + i, 100 + i) }
            else { format!("CREATE TABLE IF NOT EXISTS ZIMAGEINCOLLECTION (Z_PK INTEGER PRIMARY KEY, ZCOLLECTION INTEGER, ZIMAGE INTEGER); INSERT INTO ZIMAGEINCOLLECTION VALUES ({i}, {collection}, {image});") });
    }
}
fn album_words(all: &Catalog) -> Vec<(&str, Vec<&str>)> { all.albums.iter().map(|a| (a.name.as_str(), a.photos.iter().map(|&p| all.photos[p as usize].name.as_str()).collect())).collect() }

#[test]
fn albums_of_capture_one_bring_their_photos_along_wherever_the_catalog_keeps_that() {
    for (version, stacks) in [(1200, true), (1310, true), (1310, false), (1431, false)] {
        let (_keep, d) = scratch();
        let file = capture_one(&d, version);
        let before = read(&file, &go()).unwrap();
        assert!(before.albums.is_empty() && !before.no_albums);
        albums(&file, stacks);
        // The one that isn't used is there too, without anything in it.
        make(&file, if stacks { "CREATE TABLE ZIMAGEINCOLLECTION (Z_PK INTEGER PRIMARY KEY, ZCOLLECTION INTEGER, ZIMAGE INTEGER)" } else { "CREATE TABLE ZSTACK (Z_PK INTEGER PRIMARY KEY, ZCOLLECTION INTEGER); CREATE TABLE ZSTACKIMAGELINK (Z_PK INTEGER PRIMARY KEY, ZSTACK INTEGER, ZIMAGE INTEGER)" });
        let all = read(&file, &go()).unwrap();
        assert_eq!(album_words(&all), [("Rome", vec!["plain.jpg", "a.nef"]), ("Best (Italy)", vec!["b.jpg"]), ("Best (Spain)", vec!["plain.jpg"])], "{version} {stacks}");
        assert_eq!(all.photos.len(), before.photos.len() + 1, "plain.jpg has no stars, but an album");
        assert_eq!(all.photos.iter().filter(|p| p.rating != 0).cloned().collect::<Vec<_>>(), before.photos);
    }
}

#[test]
fn albums_that_are_not_where_we_look_leave_the_stars() {
    for sql in ["DROP TABLE ZCOLLECTION", "ALTER TABLE ZCOLLECTION RENAME COLUMN ZNAME TO ZTITLE", "DELETE FROM ZENTITIES WHERE ZNAME = 'AlbumCollection'"] {
        let (_keep, d) = scratch();
        let file = capture_one(&d, 1431);
        let stars = read(&file, &go()).unwrap().photos;
        albums(&file, false);
        make(&file, sql);
        let all = read(&file, &go()).unwrap();
        assert!(all.no_albums && all.albums.is_empty() && all.photos == stars, "{sql}");
    }
}

/// Nothing may be written there, whichever way leads to it.
#[test]
fn photos_inside_a_catalog_are_left_alone() {
    let (_keep, d) = scratch();
    let kept = put(d.join("My.CoCatalog/Originals/rome/a.jpg"));
    let (inside, outside) = (kept.parent().unwrap().to_owned(), put(d.join("now/rome/a.jpg")));
    // The path of the catalog itself, one that is gone, and the same folder under another name.
    let direct = catalog(&[(inside.to_str().unwrap(), false)], &[(0, "a.jpg")]);
    let gone = catalog(&[("/old disk/rome", false)], &[(0, "a.jpg")]);
    let left = |all: &Catalog, now_in: Option<&Path>| { let f = find(all, &[], now_in, &go()); (f.files.len(), f.missing.len(), f.inside) };
    assert_eq!(left(&direct, None), (0, 0, 1));
    assert_eq!(left(&gone, Some(&d.join("My.CoCatalog"))), (0, 1, 0), "it isn't found so high up");
    for top in [d.join("My.CoCatalog/Originals"), inside.clone()] { assert_eq!(left(&gone, Some(&top)), (0, 0, 1), "{top:?}") }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(d.join("My.CoCatalog/Originals"), d.join("link")).unwrap();
        assert_eq!(left(&gone, Some(&d.join("link"))), (0, 0, 1), "through a link");
        std::os::unix::fs::symlink(&kept, d.join("a.jpg")).unwrap();
        assert_eq!(left(&gone, Some(&d)), (0, 0, 1), "the photo itself is a link");
    }
    assert_eq!(at(&find(&gone, &[], Some(&d.join("now")), &go())), [(0, outside)]);
    // Someone gave the catalog's folder another name, so only the catalog knows that it is its own.
    let plain = put(d.join("Backup/Originals/rome/a.jpg"));
    let mut own = catalog(&[(plain.parent().unwrap().to_str().unwrap(), false), ("/old disk/rome", false)], &[(0, "a.jpg"), (1, "a.jpg")]);
    own.folders[0].in_catalog = true;
    assert_eq!(left(&own, Some(&d.join("Backup/Originals"))), (0, 0, 2));
}

/// Each upgrade leaves the version from before in the list, as in the real catalogs of #89.
#[test]
fn a_catalog_that_capture_one_upgraded_goes_by_its_newest_version() {
    for (older, newest) in [("(1200), (1310)", 1310), ("(1100)", 1310), ("(1310)", 1431)] {
        let (_keep, d) = scratch();
        let file = capture_one(&d, newest);
        let was = read(&file, &go()).unwrap();
        make(&file, &format!("INSERT INTO ZVERSIONINFO (ZVERSION) VALUES {older}"));
        assert_eq!(read(&file, &go()), Ok(was), "{older}");
    }
}

#[test]
fn a_strange_catalog_of_capture_one_is_refused() {
    let (_keep, d) = scratch();
    let file = capture_one(&d, 1200);
    let whole = fs::read(&file).unwrap();
    let after = |sql: &str| { fs::write(&file, &whole).unwrap(); make(&file, sql); read(&file, &go()).map(|a| a.photos.len()) };
    for (sql, n) in [("UPDATE ZVERSIONINFO SET ZVERSION = 1311", 1311), ("INSERT INTO ZVERSIONINFO (ZVERSION) VALUES (1310), (1432)", 1432), ("INSERT INTO ZVERSIONINFO (ZVERSION) VALUES (1432), (1310)", 1432), ("DELETE FROM ZVERSIONINFO", 0)] { assert_eq!(after(sql), Err(Refused::Version(App::CaptureOne, n)), "{sql}") }
    // No kind of that name, layers of other kinds only, and no layers at all, as in a new catalog.
    for sql in ["UPDATE ZENTITIES SET ZNAME = 'x'", "UPDATE ZVARIANTLAYER SET Z_ENT = 40", "DROP TABLE ZVARIANT", "DROP TABLE ZVARIANTLAYER; CREATE VIEW ZVARIANTLAYER AS SELECT 31 AS Z_ENT, 1 AS Z_PK, 1 AS ZVARIANT, 1 AS ZMETADATA"] { assert!(matches!(after(sql), Err(Refused::Damaged(_))), "{sql}") }
    assert_eq!(after("DELETE FROM ZVARIANTLAYER"), Ok(0));
    fs::write(&file, &whole).unwrap();
    fs::write(file.with_extension("cocatalogdb-journal"), "not saved yet").unwrap();
    assert_eq!(read(&file, &go()), Err(Refused::InUse));
    // Two in one folder, and a session.
    fs::write(file.with_file_name("Other.cocatalogdb"), &whole).unwrap();
    assert_eq!(read(file.parent().unwrap(), &go()), Err(Refused::Missing));
    let session = d.join("shoot").join("shoot.cosessiondb");
    fs::create_dir(session.parent().unwrap()).unwrap();
    fs::write(&session, &whole).unwrap();
    for p in [&session, session.parent().unwrap()] { assert_eq!(read(p, &go()), Err(Refused::Session)) }
}

/// A column can be worked out while it is read, so that a small file has endless text in it.
#[test]
fn text_out_of_nothing_is_refused() {
    for (letters, rows, fits) in [(50, 2000, true), (100_000, 1, false), (20_000, 300, false)] {
        let (_keep, d) = scratch();
        let sql = DIGIKAM.replace("album INTEGER, name TEXT,", &format!("album INTEGER, name TEXT AS (hex(zeroblob({}))) VIRTUAL,", letters / 2));
        let sql: String = sql.split_inclusive('\n').filter(|l| !l.starts_with("INSERT INTO Images ")).collect();
        make(&d.join("digikam4.db"), &format!("{sql} INSERT INTO AlbumRoots VALUES (1, 'x', 0, 1, 'volumeid:?path=/x', '/');
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {rows}) INSERT INTO Images(id, album, status) SELECT i, 1, 1 FROM n;"));
        assert_eq!(read(&d, &go()).err(), (!fits).then_some(Refused::TooLarge), "{letters} letters in {rows} photos");
    }
}

/// Photos are put in order before the first one is handed over, so that has a limit of its own.
#[test]
fn text_out_of_nothing_is_refused_while_it_is_sorted_too() {
    let (_keep, d) = scratch_alone();
    let sql = DARKTABLE.replace("filename VARCHAR,", "filename VARCHAR AS (hex(zeroblob(30000))) VIRTUAL,");
    let sql: String = sql.split_inclusive('\n').filter(|l| !l.starts_with("INSERT INTO images ")).collect();
    make(&d.join("library.db"), &format!("{sql} INSERT INTO film_rolls VALUES (1, '/x');
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000) INSERT INTO images(id, film_id, flags, version) SELECT i, 1, 0, 0 FROM n;"));
    assert_eq!(read(&d, &go()), Err(Refused::TooLarge));
}

#[test]
fn a_keyword_of_a_whole_page_stays_behind() {
    let (_keep, d) = scratch();
    let file = digikam(&d, &d);
    for (id, long) in [(20, 200), (21, 201)] {
        Connection::open(&file).unwrap().execute("INSERT INTO Tags VALUES (?1, 0, ?2)", (id, "ü".repeat(long))).unwrap();
        Connection::open(&file).unwrap().execute("INSERT INTO ImageTags VALUES (3, ?1)", [id]).unwrap();
    }
    let all = read(&file, &go()).unwrap();
    let at = all.photos.iter().position(|p| p.name == "c.jpg").unwrap();
    assert_eq!(words(&all, at), ["ü".repeat(200)]);
}

/// The same for Capture One: names and folders that a small file makes up while it is read.
#[test]
fn text_out_of_nothing_is_refused_in_capture_one_too() {
    for (table, column, row) in [("ZIMAGE", "ZIMAGEFILENAME", "INSERT INTO ZIMAGE(Z_PK, ZIMAGELOCATION)  SELECT i + 100, 1 FROM n"), ("ZPATHLOCATION", "ZRELATIVEPATH", "INSERT INTO ZPATHLOCATION(Z_PK) SELECT i + 100 FROM n")] {
        for (rows, fits) in [(1, true), (300, false)] {
            let (_keep, d) = scratch();
            let file = capture_one(&d, 1310);
            make(&file, &format!("ALTER TABLE {table} RENAME COLUMN {column} TO was; ALTER TABLE {table} ADD COLUMN {column} VARCHAR AS (hex(zeroblob(10000))) VIRTUAL;
                WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {rows}) {row};"));
            assert_eq!(read(&file, &go()).err(), (!fits).then_some(Refused::TooLarge), "{rows} in {table}");
        }
    }
}
