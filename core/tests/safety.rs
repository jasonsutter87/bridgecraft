//! What must never happen to someone's files, whatever goes wrong halfway.
mod common;

use bridgecraft_core::rename::{self, Step};
use bridgecraft_core::{fsutil, library::Library, meta};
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
        assert!(rename::apply(&steps).is_err());
        fs::remove_dir(&s.to).unwrap();
        assert_eq!(snapshot(&d), before, "blocked at {}", s.to.display());

        // Or the file itself went away.
        fs::remove_file(&s.from).unwrap();
        let without = snapshot(&d);
        assert!(rename::apply(&steps).is_err());
        assert_eq!(snapshot(&d), without, "missing {}", s.from.display());
        fs::write(&s.from, &before[&s.from]).unwrap();
    }
    // A sidecar's new name can be taken too.
    fs::write(d.join("new 1.xmp"), "someone else's").unwrap();
    let before = snapshot(&d);
    assert!(rename::apply(&steps).is_err());
    assert_eq!(snapshot(&d), before);
    assert!(rename::plan(&[d.join("1.cr3")], "new {name}", 1).unwrap_err().contains("already exists"));
}

#[test]
fn undoing_a_rename_restores_every_name() {
    let d = scratch();
    for n in ["a.cr3", "a.xmp", "b.png", "b.png.xmp", "c.psd"] { fs::write(d.join(n), n).unwrap() }
    let before = snapshot(&d);
    let steps = rename::plan(&["a.cr3", "b.png", "c.psd"].map(|n| d.join(n)), "trip {n:3}", 7).unwrap();
    rename::apply(&steps).unwrap();
    assert!(["trip 007.cr3", "trip 007.xmp", "trip 008.png", "trip 008.png.xmp", "trip 009.psd"].iter().all(|n| d.join(n).exists()));
    let back: Vec<Step> = steps.into_iter().map(|s| Step { from: s.to, to: s.from }).collect();
    rename::apply(&back).unwrap();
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
