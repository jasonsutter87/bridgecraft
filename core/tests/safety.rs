//! What must never happen to someone's files, whatever goes wrong halfway.
mod common;

use bridgecraft_core::rename::{self, Step};
use bridgecraft_core::{fsutil, library::Library, meta::{self, Edit}, xmp};
use common::*;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Every file in a folder and what is in it, hidden ones too.
fn snapshot(d: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fs::read_dir(d).unwrap().map(|e| e.unwrap().path()).map(|p| { let b = fs::read(&p).unwrap_or_default(); (p, b) }).collect()
}

#[test]
fn a_rename_that_fails_anywhere_puts_everything_back() {
    let d = scratch();
    let names = ["1.cr3", "2.png", "3.psd", "4.jpg"];
    for n in names { fs::write(d.join(n), n).unwrap() }
    for n in ["1.xmp", "3.psd.xmp"] { fs::write(d.join(n), n).unwrap() }
    let steps: Vec<Step> = names.iter().map(|n| Step { from: d.join(n), to: d.join(format!("new {n}")) }).collect();
    let before = snapshot(&d);

    for s in &steps {
        // Something appeared at the new name after the preview.
        fs::create_dir(&s.to).unwrap();
        assert!(apply(&steps).is_err());
        fs::remove_dir(&s.to).unwrap();
        assert_eq!(snapshot(&d), before, "blocked at {}", s.to.display());

        // Or the file itself went away.
        fs::remove_file(&s.from).unwrap();
        let without = snapshot(&d);
        assert!(apply(&steps).is_err());
        assert_eq!(snapshot(&d), without, "missing {}", s.from.display());
        fs::write(&s.from, &before[&s.from]).unwrap();
    }
    // A sidecar's new name can be taken too.
    fs::write(d.join("new 1.xmp"), "someone else's").unwrap();
    let before = snapshot(&d);
    assert!(apply(&steps).is_err());
    assert_eq!(snapshot(&d), before);
    assert!(rename::plan(&[d.join("1.cr3")], "new {name}", 1).unwrap_err().contains("already exists"));
}

#[test]
fn undoing_a_rename_restores_every_name() {
    let d = scratch();
    for n in ["a.cr3", "a.xmp", "b.png", "b.png.xmp", "c.psd"] { fs::write(d.join(n), n).unwrap() }
    let before = snapshot(&d);
    let steps = rename::plan(&["a.cr3", "b.png", "c.psd"].map(|n| d.join(n)), "trip {n:3}", 7).unwrap();
    apply(&steps).unwrap();
    assert!(["trip 007.cr3", "trip 007.xmp", "trip 008.png", "trip 008.png.xmp", "trip 009.psd"].iter().all(|n| d.join(n).exists()));
    apply(&rename::undo(&steps)).unwrap();
    assert_eq!(snapshot(&d), before);
}

#[test]
fn locked_files_are_refused_and_unchanged() {
    let d = scratch();
    for (n, bytes) in [("a.jpg", JPEG.to_vec()), ("a.png", png(&[], &[]))] {
        let p = d.join(n);
        fs::write(&p, &bytes).unwrap();
        let was = fs::metadata(&p).unwrap().permissions();
        let mut locked = was.clone();
        locked.set_readonly(true);
        fs::set_permissions(&p, locked).unwrap();
        let before = snapshot(&d);
        assert!(meta::write(&p, &rate(3)).unwrap_err().contains("locked"));
        assert_eq!(snapshot(&d), before, "{n}");
        assert!(fs::metadata(&p).unwrap().permissions().readonly());
        fs::set_permissions(&p, was).unwrap(); // so the folder can be removed
    }
}

#[test]
#[cfg(unix)]
fn permissions_and_links_survive_a_save() {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch();
    let (real, link) = (d.join("real.jpg"), d.join("link.jpg"));
    fs::write(&real, JPEG).unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    meta::write(&link, &rate(4)).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(meta::read(&real).unwrap().rating, 4);
    assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o640);
}

#[test]
fn a_save_that_cannot_finish_leaves_the_old_file() {
    let d = scratch();
    // A folder in the way: the bytes are ready, but can't take the file's place.
    let taken = d.join("a.xmp");
    fs::create_dir_all(taken.join("inside")).unwrap();
    assert!(fsutil::replace(&taken, b"new").is_err());
    assert_eq!(fs::read_dir(&*d).unwrap().count(), 1, "no temporary file left");
    assert!(taken.join("inside").is_dir());
    assert!(fsutil::replace(&d.join("no such folder/a.xmp"), b"new").is_err());
}

#[test]
fn a_damaged_library_is_an_error_and_a_missing_one_is_empty() {
    let d = scratch();
    let file = d.join("deep/library.json");
    assert_eq!(Library::load(&file).unwrap(), Library::default());
    let library = Library { favorites: vec!["/a".into()], ..Default::default() };
    library.save(&file).unwrap();
    assert_eq!(Library::load(&file).unwrap(), library);
    fs::write(&file, "{\"favorites\": [").unwrap();
    assert!(Library::load(&file).unwrap_err().contains("damaged"));
    // Files from other versions: unknown fields are ignored, missing ones are empty.
    fs::write(&file, "{\"later\": 1, \"favorites\": [\"/b\"]}").unwrap();
    assert_eq!(Library::load(&file).unwrap().favorites, [PathBuf::from("/b")]);
}

/// What the system and other apps keep beside a file's contents: Finder tags,
/// comments, where a download came from. Saving a rating must not lose any of it.
#[cfg(target_os = "macos")]
#[test]
fn finder_tags_and_other_attributes_survive_a_save() {
    use std::process::Command;
    let run = |program: &str, args: &[&str], p: &Path| {
        let o = Command::new(program).args(args).arg(p).output().unwrap();
        assert!(o.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap()
    };
    let d = scratch();
    fs::write(d.join("a.psd"), "8BPS").unwrap();
    for (n, bytes) in [("a.jpg", JPEG.to_vec()), ("a.png", png(&[], &[])), ("a.psd.xmp", xmp::EMPTY.into())] {
        let p = d.join(n);
        fs::write(&p, bytes).unwrap();
        let tags = "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\"><plist version=\"1.0\"><array><string>Holiday\n6</string></array></plist>";
        run("/usr/bin/xattr", &["-w", "com.apple.metadata:_kMDItemUserTags", tags], &p);
        run("/usr/bin/xattr", &["-w", "com.apple.quarantine", "0083;6589a1b2;Safari;8A1E0F5C-1111-4222-8333-ABCDEFABCDEF"], &p);
        run("/bin/chmod", &["+a", "everyone allow readattr"], &p);
        fs::write(p.join("..namedfork/rsrc"), "an old resource fork").unwrap();
        let about = |p: &Path| {
            let names = run("/usr/bin/xattr", &[], p);
            let values: Vec<String> = names.lines().filter(|n| *n != "com.apple.provenance").map(|n| format!("{n}={}", run("/usr/bin/xattr", &["-px", n], p))).collect();
            (values, run("/bin/ls", &["-le"], p).lines().skip(1).map(str::to_owned).collect::<Vec<_>>())
        };
        let before = about(&p);
        assert!(before.0.len() == 3 && before.1.len() == 1, "{before:?}");
        meta::write(&if n.ends_with("xmp") { d.join("a.psd") } else { p.clone() }, &rate(3)).unwrap();
        assert_eq!(about(&p), before, "{n}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn extended_attributes_survive_a_save() {
    let d = scratch();
    let p = d.join("a.jpg");
    fs::write(&p, JPEG).unwrap();
    xattr::set(&p, "user.note", b"mine").unwrap();
    meta::write(&p, &rate(3)).unwrap();
    assert_eq!(xattr::get(&p, "user.note").unwrap().as_deref(), Some(&b"mine"[..]));
}

#[cfg(windows)]
#[test]
fn streams_and_the_hidden_mark_survive_a_save() {
    use std::os::windows::fs::MetadataExt;
    let d = scratch();
    let p = d.join("a.jpg");
    fs::write(&p, JPEG).unwrap();
    let stream = PathBuf::from(format!("{}:note", p.display()));
    fs::write(&stream, "mine").unwrap();
    assert!(std::process::Command::new("attrib").arg("+h").arg(&p).status().unwrap().success());
    meta::write(&p, &rate(3)).unwrap();
    assert_eq!(fs::read_to_string(&stream).unwrap(), "mine");
    assert!(fs::metadata(&p).unwrap().file_attributes() & 2 != 0, "still hidden");
    assert_eq!(meta::read(&p).unwrap().rating, 3);
}

/// RAW photos of one shot share a sidecar: `1.cr3` and `1.dng` both use `1.xmp`.
fn raw_pair() -> (Scratch, PathBuf, PathBuf) {
    let d = scratch();
    let (a, b) = (d.join("1.cr3"), d.join("1.dng"));
    for p in [&a, &b] { fs::write(p, p.extension().unwrap().as_encoded_bytes()).unwrap() }
    meta::write(&a, &rate(4)).unwrap();
    (d, a, b)
}
fn rating(p: &Path) -> i8 { meta::read(p).unwrap().rating }

#[test]
fn renaming_one_of_a_raw_pair_leaves_both_their_tags() {
    let (d, a, b) = raw_pair();
    let before = snapshot(&d);
    let steps = rename::plan(std::slice::from_ref(&a), "best", 1).unwrap();
    apply(&steps).unwrap();
    assert_eq!((rating(&d.join("best.cr3")), rating(&b)), (4, 4));
    apply(&rename::undo(&steps)).unwrap();
    assert_eq!(snapshot(&d), before, "undo takes the copy away again");

    // Rated differently since: one sidecar can't hold both, so nothing is thrown away.
    apply(&steps).unwrap();
    meta::write(&d.join("best.cr3"), &rate(5)).unwrap();
    let before = snapshot(&d);
    assert!(apply(&rename::undo(&steps)).unwrap_err().contains("other tags"));
    assert_eq!(snapshot(&d), before);
}

#[test]
fn a_raw_pair_can_part_ways_and_meet_again() {
    let (d, a, b) = raw_pair();
    let before = snapshot(&d);
    let steps = rename::plan(&[a, b], "x_{n}", 1).unwrap();
    apply(&steps).unwrap();
    assert_eq!((rating(&d.join("x_1.cr3")), rating(&d.join("x_2.dng"))), (4, 4));
    assert!(!d.join("1.xmp").exists() && fs::read_dir(&*d).unwrap().count() == 4, "each has its own and none is left over");
    apply(&rename::undo(&steps)).unwrap();
    assert_eq!(snapshot(&d), before);
}

#[test]
fn a_raw_pair_that_stays_together_keeps_one_sidecar() {
    let (d, a, b) = raw_pair();
    let steps = rename::plan(&[a, b], "trip_{name}", 1).unwrap();
    apply(&steps).unwrap();
    assert!(d.join("trip_1.xmp").exists() && fs::read_dir(&*d).unwrap().count() == 3);
}

#[test]
fn a_failed_rename_of_a_raw_pair_leaves_no_copy() {
    let (d, a, b) = raw_pair();
    let steps = rename::plan(&[a, b], "x_{n}", 1).unwrap();
    for blocked in ["x_1.cr3", "x_1.xmp", "x_2.dng", "x_2.xmp"] {
        fs::create_dir(d.join(blocked)).unwrap();
        let before = snapshot(&d);
        assert!(apply(&steps).is_err());
        assert_eq!(snapshot(&d), before, "{blocked}");
        fs::remove_dir(d.join(blocked)).unwrap();
    }
}

#[test]
fn a_renamed_file_never_picks_up_someone_elses_tags() {
    let d = scratch();
    fs::write(d.join("a.png"), png(&[], &[])).unwrap();
    fs::write(d.join("b.png.xmp"), xmp::edit(xmp::EMPTY, &rate(5)).unwrap()).unwrap();
    assert!(rename::plan(&[d.join("a.png")], "b", 1).unwrap_err().starts_with("b.png.xmp already exists"), "no path before the reason");
    // Unless that sidecar is on its way too.
    fs::write(d.join("b.png"), png(&[], &[])).unwrap();
    let steps = rename::plan(&[d.join("a.png"), d.join("b.png")], "{n}", 1).unwrap();
    apply(&steps).unwrap();
    assert_eq!((rating(&d.join("1.png")), rating(&d.join("2.png"))), (0, 5));
}

#[test]
fn an_edit_never_undoes_what_another_app_saved_meanwhile() {
    let d = scratch();
    for (n, bytes) in [("a.jpg", JPEG.to_vec()), ("a.png", png(&[], &[])), ("a.psd", b"8BPS".to_vec())] {
        let p = d.join(n);
        fs::write(&p, bytes).unwrap();
        // Two programs adding keywords as fast as they can.
        let add = |who: &'static str| { let p = p.clone(); std::thread::spawn(move || for i in 0..15 { while meta::edit(&p, &[Edit::AddKeyword(format!("{who}{i}"))]).is_err() {} }) };
        for t in [add("x"), add("y")] { t.join().unwrap() }
        assert_eq!(meta::read(&p).unwrap().keywords.len(), 30, "{n}");
    }
}

#[test]
fn several_edits_are_one_save() {
    let d = scratch();
    let p = d.join("a.jpg");
    fs::write(&p, JPEG).unwrap();
    let t = meta::edit(&p, &[Edit::Rating(3), Edit::Label("Red".into()), Edit::AddKeyword("sea".into()), Edit::AddKeyword("sky".into()), Edit::AddKeyword("sea".into()), Edit::RemoveKeyword("sky".into())]).unwrap();
    assert_eq!((t.rating, t.label.as_str(), t.keywords.as_slice()), (3, "Red", &["sea".to_string()][..]));
    assert_eq!(meta::read(&p).unwrap(), t);
    let before = fs::read(&p).unwrap();
    assert!(meta::edit(&p, &[Edit::Rating(9)]).is_err());
    assert_eq!(fs::read(&p).unwrap(), before);
}

#[test]
fn two_copies_of_the_app_share_one_library() {
    let d = scratch();
    let file = d.join("library.json");
    let each = |who: &'static str| { let file = file.clone(); std::thread::spawn(move || for i in 0..25 {
        // They save without a pause, and on a slow computer one can wait long for its turn. What counts is that nothing is lost.
        Library::update_within(std::time::Duration::from_secs(60), &file, |l| { l.collections.insert(format!("{who}{i}"), vec![]); }).unwrap();
    }) };
    for t in [each("a"), each("b")] { t.join().unwrap() }
    assert_eq!(Library::load(&file).unwrap().collections.len(), 50);
    fs::write(&file, "{ damaged").unwrap();
    assert!(Library::update(&file, |l| l.favorites.clear()).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{ damaged");
}

#[test]
fn a_rename_never_makes_two_raw_photos_share_tags() {
    let d = scratch();
    for n in ["a.cr3", "b.dng", "c.nef"] { fs::write(d.join(n), n).unwrap() }
    meta::write(&d.join("a.cr3"), &rate(4)).unwrap();
    let before = snapshot(&d);
    let refused = |files: &[&str], pattern: &str| {
        let files: Vec<_> = files.iter().map(|n| d.join(n)).collect();
        rename::plan(&files, pattern, 1).unwrap_err()
    };
    assert!(refused(&["a.cr3"], "b").contains("share"), "b.dng would get its stars");
    assert!(refused(&["b.dng"], "a").contains("tags"), "or it would take them");
    assert!(refused(&["a.cr3", "c.nef"], "x").contains("share"), "both on the way");
    assert_eq!(snapshot(&d), before);
    // Without tags there is nothing to share.
    assert!(rename::plan(&[d.join("c.nef")], "b", 1).is_ok());
}

/// A link to a disk that isn't plugged in looks like nothing at all to a careless check.
#[cfg(unix)]
#[test]
fn a_link_that_leads_nowhere_is_not_a_free_name() {
    let d = scratch();
    let link = |name: &str| std::os::unix::fs::symlink("/none/precious", d.join(name)).unwrap();
    for n in ["a.jpg", "r.cr3", "p.png", "t.psd"] { fs::write(d.join(n), n).unwrap() }
    fs::write(d.join("r.xmp"), xmp::EMPTY).unwrap();
    for n in ["b.jpg", "s.xmp", "q.png.xmp", "t.psd.xmp"] { link(n) }
    for (from, to) in [("a.jpg", "b"), ("r.cr3", "s"), ("p.png", "q")] {
        assert!(rename::plan(&[d.join(from)], to, 1).unwrap_err().contains("already exists"), "{from}");
    }
    // Or it appears between the preview and the rename, or between the rename and undoing it.
    let steps = rename::plan(&[d.join("a.jpg")], "c", 1).unwrap();
    link("c.jpg");
    assert!(apply(&steps).unwrap_err().contains("already exists"));
    fs::remove_file(d.join("c.jpg")).unwrap();
    apply(&steps).unwrap();
    link("a.jpg");
    assert!(apply(&rename::undo(&steps)).is_err());
    assert_eq!(fs::read(d.join("c.jpg")).unwrap(), b"a.jpg");
    // Nor is it a place to save tags.
    assert!(meta::write(&d.join("t.psd"), &rate(3)).unwrap_err().contains("link"));
    for n in ["a.jpg", "b.jpg", "s.xmp", "q.png.xmp", "t.psd.xmp"] { assert_eq!(fs::read_link(d.join(n)).unwrap(), Path::new("/none/precious"), "{n}") }
}

#[cfg(unix)]
#[test]
fn other_users_cannot_read_the_library() {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch();
    let file = d.join("home/library.json");
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let change = || Library::update(&file, |l| l.favorites.push("/a".into())).unwrap();
    change();
    assert_eq!([mode(&d.join("home")), mode(&file), mode(&d.join("home/library.lock"))], [0o700, 0o600, 0o600]);
    // One from an earlier version is closed at the next change.
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    change();
    assert_eq!(mode(&file), 0o600);
}
