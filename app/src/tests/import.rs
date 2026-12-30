//! Tools > Import from another app.
use super::*;
use super::catalog::until_catalog;
use bridgecraft_catalogs::plan::Choice;
use bridgecraft_core::meta;

/// As darktable has it, where BridgeCraft looks: 00 has 5 stars, a label and a keyword, 01 is rejected, and 02 is elsewhere.
fn darktable(at: &Path, photos: &Path) {
    fs::create_dir_all(at).unwrap();
    // Windows puts "\\?\" before a path when a test asks for its real name, and darktable doesn't.
    let make = |name: &str, sql: &str| rusqlite::Connection::open(at.join(name)).unwrap().execute_batch(sql).unwrap();
    make("library.db", &format!("CREATE TABLE db_info (key, value); INSERT INTO db_info VALUES ('version', '57');
        CREATE TABLE film_rolls (id INTEGER, folder TEXT); INSERT INTO film_rolls VALUES (1, '{}'), (2, '/old disk/trip');
        CREATE TABLE images (id INTEGER, film_id INTEGER, filename TEXT, flags INTEGER, version INTEGER); INSERT INTO images VALUES (1, 1, '00.png', 5, 0), (2, 1, '01.png', 8, 0), (3, 2, '02.png', 3, 0);
        CREATE TABLE color_labels (imgid INTEGER, color INTEGER); INSERT INTO color_labels VALUES (1, 0), (1, 3);
        CREATE TABLE tagged_images (imgid INTEGER, tagid INTEGER); INSERT INTO tagged_images VALUES (1, 1);", photos.display().to_string().trim_start_matches(r"\\?\")));
    make("data.db", "CREATE TABLE db_info (key, value); INSERT INTO db_info VALUES ('version', '13'); CREATE TABLE tags (id INTEGER, name TEXT, flags INTEGER); INSERT INTO tags VALUES (1, 'places|rome', 0);");
}

fn desk() -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    for n in 0..2 { picture(&d.join(format!("{n:02}.png"))) }
    fs::create_dir(home.join("moved")).unwrap();
    picture(&home.join("moved").join("02.png"));
    darktable(&home.join("dark"), &d);
    // The smallest window.
    let s = Screen::new(vec2(820.0, 520.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    b.act(Act::Ask(Dialog::Import));
    (d, home, s, b)
}
fn look(b: &mut Bridge) { b.act(Act::LookAtCatalog); until(b, "it looked", |b| !b.import.is_busy()) }
fn import(b: &mut Bridge) { b.act(Act::ImportTags); until(b, "it imported", |b| b.import.done.is_some()) }
fn words(s: &Screen, b: &mut Bridge) -> String { s.rest(b).into_iter().map(|t| t.text + "\n").collect() }
fn tags(p: PathBuf) -> (i8, String, Vec<String>) { let t = meta::read(&p).unwrap(); (t.rating, t.label, t.keywords) }

#[test]
fn it_shows_the_numbers_first_and_then_imports_once() {
    let (d, home, s, mut b) = desk();
    b.import.from = "~/dark".into();
    look(&mut b);
    let t = words(&s, &mut b);
    for w in ["darktable has something for 3 photos.", "Found here: 2 with stars, 1 with a label, 1 with keywords.", "1 photo isn't where the catalog says:", "Blue (1)", "Import to 2 photos"] { assert!(t.contains(w), "{w}: {t}") }
    assert_eq!(tags(d.join("00.png")), (0, "".into(), vec![]), "nothing is written yet");
    b.import.now_in = home.join("moved").display().to_string();
    look(&mut b);
    let t = s.rest(&mut b);
    let button = t.iter().find(|t| t.text == "Import to 3 photos").unwrap().at;
    assert!(button.max.y < 520.0, "{button:?}");
    import(&mut b);
    assert!(words(&s, &mut b).contains("Imported to 3 photos."));
    assert_eq!(tags(d.join("00.png")), (5, "Red".into(), vec!["rome".into()]));
    assert_eq!((tags(d.join("01.png")).0, tags(home.join("moved/02.png")).0), (-1, 3));
    until(&mut b, "the window has them too", |b| b.files.tags.get(&d.join("00.png")).is_some_and(|t| t.rating == 5));

    b.act(Act::Ask(Dialog::Import));
    b.import.from = "~/dark/library.db".into();
    look(&mut b);
    assert_eq!(b.import.looked.as_ref().unwrap().outlook.change, [0; 3]);
    assert!(words(&s, &mut b).contains("Your photos have all of that already."));
}

#[test]
fn what_a_photo_has_stays_unless_the_person_says_otherwise() {
    let (d, _home, s, mut b) = desk();
    let one = d.join("00.png");
    meta::edit(&one, &[meta::Edit::Rating(2), meta::Edit::AddKeyword("mine".into())]).unwrap();
    for (choice, after) in [(Choice::Leave, (2, "", vec!["mine"])), (Choice::Fill, (2, "Red", vec!["mine", "rome"])), (Choice::Replace, (5, "Red", vec!["mine", "rome"]))] {
        b.act(Act::Ask(Dialog::Import));
        b.import.from = "~/dark".into();
        look(&mut b);
        assert!(words(&s, &mut b).contains("1 photo has other stars or another label"));
        b.import.choice = choice;
        import(&mut b);
        assert_eq!(tags(one.clone()), (after.0, after.1.into(), after.2.iter().map(|w| w.to_string()).collect()), "{choice:?}");
    }
}

#[test]
fn it_says_why_a_catalog_is_not_used() {
    let (_d, home, s, mut b) = desk();
    for (from, why) in [("", "There is no catalog here"), ("~/nothing", "There is no catalog here"), ("~/dark/data.db", "This isn't a catalog of digiKam, darktable or Capture One")] {
        b.import.from = from.into();
        look(&mut b);
        assert!(words(&s, &mut b).contains(why), "{from}: {}", b.import.problem);
    }
    b.import.from = "~/dark".into();
    fs::write(home.join("dark/library.db-wal"), "not saved yet").unwrap();
    look(&mut b);
    assert!(b.import.problem.starts_with("The app still has this catalog open"));
    fs::remove_file(home.join("dark/library.db-wal")).unwrap();
    rusqlite::Connection::open(home.join("dark/library.db")).unwrap().execute("UPDATE db_info SET value = 99", []).unwrap();
    look(&mut b);
    assert_eq!(b.import.problem, "BridgeCraft doesn't know this version of a darktable catalog yet: 99");
}

#[test]
fn closing_the_window_stops_it() {
    let (_d, _home, _s, mut b) = desk();
    b.patience.files = Duration::ZERO;
    b.import_without_end();
    assert!(b.import.is_saving());
    b.act(Act::Ask(Dialog::None));
    assert!(!b.import.is_busy() && b.message.starts_with("Stopped importing"), "{}", b.message);
}

#[test]
fn a_catalog_in_its_usual_place_is_offered() {
    let (_d, home, s, mut b) = desk();
    assert_eq!(b.import.from, "");
    fs::create_dir(home.join("Pictures")).unwrap();
    fs::write(home.join("Pictures/digikam4.db"), "").unwrap();
    b.act(Act::Ask(Dialog::Import));
    assert_eq!(b.import.from, home.join("Pictures").join("digikam4.db").display().to_string());
    assert!(words(&s, &mut b).lines().any(|l| l == "digiKam"));
}

/// Else someone who then unplugs the drive would look for those stars in vain.
#[test]
fn the_catalog_knows_what_was_imported() {
    use crate::catalog::{Do, Here};
    let (d, home, _s, mut b) = desk();
    b.act(Act::Catalog(Do::Add(d.to_path_buf())));
    until_catalog(&mut b, |b| b.catalog.files() == 2 && !b.catalog.is_busy());
    b.import.from = "~/dark".into();
    look(&mut b);
    import(&mut b);
    until_catalog(&mut b, |b| !b.catalog.is_busy());
    let unplugged = home.join("unplugged");
    fs::rename(&*d, &unplugged).unwrap();
    until_catalog(&mut b, |b| { b.catalog.look_now(); b.catalog.here(&d) == Some(Here::Away) && !b.catalog.is_busy() });
    b.act(Act::Go(Place::Catalog));
    until_catalog(&mut b, |b| b.files.entries.len() == 2);
    let t = b.files.tags_of(&d.join("00.png"));
    fs::rename(unplugged, &*d).unwrap();
    assert_eq!((t.rating, t.label.as_str()), (5, "Red"));
}

/// The layout is that of catalogs/src/capture_one.rs, with only what is read.
#[test]
fn capture_one_brings_stars_and_says_what_stays_behind() {
    let (d, home, s, mut b) = desk();
    let own = home.join("Work.cocatalog");
    fs::create_dir_all(own.join("Originals")).unwrap();
    picture(&own.join("Originals/in.png"));
    // Written as on a Mac. On Windows, no such path is found.
    let photos = d.display().to_string();
    rusqlite::Connection::open(own.join("Work.cocatalogdb")).unwrap().execute_batch(&format!("CREATE TABLE ZVERSIONINFO (ZVERSION); INSERT INTO ZVERSIONINFO VALUES (1310);
        CREATE TABLE ZENTITIES (Z_ENT, ZNAME); INSERT INTO ZENTITIES VALUES (9, 'VariantCombinedLayer');
        CREATE TABLE ZPATHLOCATION (Z_PK, ZISRELATIVE, ZMACROOT, ZRELATIVEPATH); INSERT INTO ZPATHLOCATION VALUES (1, 0, '/', '{}'), (2, 1, '', 'Originals');
        CREATE TABLE ZIMAGE (Z_PK, ZIMAGELOCATION, ZIMAGEFILENAME, ZISTRASHED); INSERT INTO ZIMAGE VALUES (1, 1, '00.png', 0), (2, 2, 'in.png', 0);
        CREATE TABLE ZVARIANT (Z_PK, ZIMAGE); INSERT INTO ZVARIANT VALUES (1, 1), (2, 2);
        CREATE TABLE ZVARIANTLAYER (Z_PK, Z_ENT, ZVARIANT, ZMETADATA); INSERT INTO ZVARIANTLAYER VALUES (1, 9, 1, 1), (2, 9, 2, 2);
        CREATE TABLE ZVARIANTMETADATA (Z_PK, ZBASIC_RATING, ZCOLOR_TAG_INDEX); INSERT INTO ZVARIANTMETADATA VALUES (1, 5, 3), (2, 3, 1);", photos.trim_start_matches('/'))).unwrap();
    let was = fs::read(own.join("Work.cocatalogdb")).unwrap();
    // As a person would type it, see `darktable`.
    b.import.from = own.display().to_string().trim_start_matches(r"\\?\").into();
    look(&mut b);
    let t = words(&s, &mut b);
    for w in ["Capture One has something for 2 photos.", "Color tags and keywords stay behind.", "Without albums", "1 photo is inside a catalog of Capture One, so it is left alone."] { assert!(t.contains(w), "{w}: {t}") }
    let own_photo = fs::read(own.join("Originals/in.png")).unwrap();
    if cfg!(windows) { b.import.now_in = photos; look(&mut b) }
    import(&mut b);
    assert_eq!(tags(d.join("00.png")), (5, "".into(), vec![]));
    assert!(fs::read(own.join("Originals/in.png")).unwrap() == own_photo && fs::read_dir(own.join("Originals")).unwrap().count() == 1, "nor anything beside it");
    assert!(fs::read(own.join("Work.cocatalogdb")).unwrap() == was);
    fs::write(home.join("a.cosessiondb"), "").unwrap();
    b.act(Act::Ask(Dialog::Import));
    b.import.from = "~/a.cosessiondb".into();
    look(&mut b);
    assert!(b.import.problem.starts_with("Sessions of Capture One"));
}

/// Albums become collections, also of photos without stars, and doing it again adds nothing.
#[test]
fn albums_of_capture_one_become_collections_beside_what_is_there() {
    let (d, home, s, mut b) = desk();
    let own = home.join("Work.cocatalog");
    fs::create_dir_all(&own).unwrap();
    let photos = d.display().to_string();
    rusqlite::Connection::open(own.join("Work.cocatalogdb")).unwrap().execute_batch(&format!("CREATE TABLE ZVERSIONINFO (ZVERSION); INSERT INTO ZVERSIONINFO VALUES (1431);
        CREATE TABLE ZENTITIES (Z_ENT, ZNAME); INSERT INTO ZENTITIES VALUES (9, 'VariantCombinedLayer'), (5, 'AlbumCollection');
        CREATE TABLE ZPATHLOCATION (Z_PK, ZISRELATIVE, ZMACROOT, ZRELATIVEPATH); INSERT INTO ZPATHLOCATION VALUES (1, 0, '/', '{}');
        CREATE TABLE ZIMAGE (Z_PK, ZIMAGELOCATION, ZIMAGEFILENAME, ZISTRASHED); INSERT INTO ZIMAGE VALUES (1, 1, '00.png', 0), (2, 1, '01.png', 0), (3, 1, 'gone.png', 0);
        CREATE TABLE ZVARIANT (Z_PK, ZIMAGE); INSERT INTO ZVARIANT VALUES (1, 1), (2, 2), (3, 3);
        CREATE TABLE ZVARIANTLAYER (Z_PK, Z_ENT, ZVARIANT, ZMETADATA); CREATE TABLE ZVARIANTMETADATA (Z_PK, ZBASIC_RATING);
        CREATE TABLE ZCOLLECTION (Z_PK, Z_ENT, ZNAME, ZPARENT); INSERT INTO ZCOLLECTION VALUES (1, 5, 'Best', NULL), (2, 5, 'Lost', NULL);
        CREATE TABLE ZIMAGEINCOLLECTION (Z_PK, ZCOLLECTION, ZIMAGE); INSERT INTO ZIMAGEINCOLLECTION VALUES (1, 1, 2), (2, 1, 1), (3, 2, 3);", photos.trim_start_matches('/'))).unwrap();
    let mine = home.join("mine.jpg");
    b.change_library({ let mine = mine.clone(); move |l| { l.add("Best", std::slice::from_ref(&mine)); } });
    let look_again = |b: &mut Bridge| { b.import.from = own.display().to_string().trim_start_matches(r"\\?\").into(); look(b); if cfg!(windows) { b.import.now_in = photos.clone(); look(b) } };
    look_again(&mut b);
    let t = words(&s, &mut b);
    for w in ["Bring 1 album along as a collection", "Best (2)", "Import albums"] { assert!(t.contains(w), "{w}: {t}") }
    // Not wanted: then there is nothing to import.
    b.import.without_albums = true;
    assert!(!words(&s, &mut b).contains("Import albums"));
    b.import.without_albums = false;
    import(&mut b);
    assert!(words(&s, &mut b).contains("1 collection has photos from an album."));
    let names = |b: &Bridge| b.library.collections.iter().map(|(n, f)| (n.clone(), f.iter().map(|p| p.file_name().unwrap().to_str().unwrap().to_owned()).collect::<Vec<_>>())).collect::<Vec<_>>();
    let want = vec![("Best".to_owned(), vec!["mine.jpg".to_owned(), "01.png".into(), "00.png".into()])];
    assert_eq!(names(&b), want, "in the album's own order, after what was there");
    b.act(Act::Ask(Dialog::Import));
    look_again(&mut b);
    assert!(words(&s, &mut b).contains("Your photos have all of that already."));
    assert_eq!(names(&b), want);
}
