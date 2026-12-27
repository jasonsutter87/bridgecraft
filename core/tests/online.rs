//! Files whose contents are only in the cloud: listed, and never read by accident.
//! Tests can't make a real one, so these use the stand-in in `files`.
#![cfg(debug_assertions)]
mod common;
use bridgecraft_core::entry::{self, Kind};
use bridgecraft_core::filter::{Facet, Filter};
use bridgecraft_core::icons::Session;
use bridgecraft_core::meta::{self, Edit};
use bridgecraft_core::{facts, files, fsutil, handoff, pictures};
use common::*;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// Makes an empty hidden file. On Windows a dot in front of the name isn't enough.
fn hidden_file(p: &Path) {
    let mut o = fs::File::options();
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::attributes(&mut o, 0x2);
    o.write(true).create(true).truncate(true).open(p).unwrap();
}
fn online(p: &Path) { hidden_file(&p.with_file_name(format!(".{}.online", p.file_name().unwrap().to_str().unwrap()))) }

/// A picture with a rating inside, so that any reading would show.
fn rated(p: &Path) {
    image::RgbImage::from_pixel(60, 40, image::Rgb([9, 99, 9])).save(p).unwrap();
    meta::write(p, &rate(4)).unwrap();
}

#[test]
fn an_online_only_file_is_listed_and_not_read() {
    let d = scratch();
    for n in ["a.jpg", "b.png", "c.jpg"] { rated(&d.join(n)) }
    fs::write(d.join("raw.dng"), "II*\0").unwrap();
    meta::write(&d.join("raw.dng"), &rate(3)).unwrap();
    for n in ["a.jpg", "b.png", "raw.xmp"] { online(&d.join(n)) }
    let all = entry::scan(&d).unwrap();
    assert_eq!(all.iter().map(|e| (e.name.as_str(), e.online_only, e.sidecar_online_only)).collect::<Vec<_>>(),
        [("a.jpg", true, false), ("b.png", true, false), ("c.jpg", false, false), ("raw.dng", false, true)]);
    assert!(all.iter().all(|e| e.size > 0 && e.modified.is_some() && entry::load(&e.path).as_ref() == Some(e)));

    for n in ["a.jpg", "b.png"] {
        let p = d.join(n);
        let why = |e: std::io::Error| assert_eq!(e.to_string(), files::online_only(), "{n}");
        why(files::open(&p).unwrap_err());
        why(files::read(&p, files::LARGEST).unwrap_err());
        why(pictures::pixels(&p).unwrap_err());
        why(fsutil::copy_new(&p, &d.join("copy")).unwrap_err());
        why(fsutil::replace(&p, b"new").unwrap_err());
        assert!(!d.join("copy").exists());
        assert!(meta::read(&p).is_err() && facts::read(&p) == facts::Facts::default() && meta::credits(&p).is_empty(), "{n}");
        let s = Session::start();
        assert!(pictures::decode(&s, &p, 50).is_none() && pictures::decode_by_system(&s, &p, 50).is_none(), "{n}");
        assert!(s.icon(&p, 50).is_none() && s.thumbnail(&p, 50).is_none() && !handoff::is_alias(&p), "{n}");
    }
    assert!(meta::read(&d.join("raw.dng")).unwrap_err().contains("online only"));
}

#[test]
fn tags_are_refused_and_nothing_is_lost() {
    let d = scratch();
    rated(&d.join("a.jpg"));
    rated(&d.join("b.png"));
    for n in ["c.dng", "d.heic"] { fs::write(d.join(n), "x").unwrap() }
    meta::write(&d.join("c.dng"), &rate(3)).unwrap();
    // The last has no sidecar that we can see. Its tags may still be on their way.
    for n in ["a.jpg", "b.png", "c.xmp", "d.heic"] { online(&d.join(n)) }
    let before: Vec<_> = ["a.jpg", "b.png", "c.dng", "c.xmp", "d.heic"].map(|n| fs::read(d.join(n)).unwrap()).into();
    for n in ["a.jpg", "b.png", "c.dng", "d.heic"] {
        assert!(meta::edit(&d.join(n), &[Edit::Rating(1)]).unwrap_err().contains("online only"), "{n}");
        assert!(meta::write(&d.join(n), &rate(1)).unwrap_err().contains("online only"), "{n}");
    }
    assert_eq!(before, ["a.jpg", "b.png", "c.dng", "c.xmp", "d.heic"].map(|n| fs::read(d.join(n)).unwrap()));
    assert!(!d.join("d.heic.xmp").exists());
}

#[test]
fn unknown_tags_are_not_counted_as_none() {
    let d = scratch();
    for n in ["a.jpg", "b.jpg"] { rated(&d.join(n)) }
    online(&d.join("a.jpg"));
    let all = entry::scan(&d).unwrap();
    let counts = Filter::default().count(&all, &Default::default(), &Default::default());
    assert_eq!((&counts[&Facet::Rating], &counts[&Facet::Type]), (&vec![("0".into(), 1)], &vec![("JPEG image".into(), 2)]));
    let mut f = Filter::default();
    f.toggle(Facet::Rating, "0");
    assert_eq!(all.iter().map(|e| f.allows(e, &Default::default(), &Default::default())).collect::<Vec<_>>(), [false, true]);
}

#[test]
fn a_download_brings_it_here() {
    let d = scratch();
    let p = d.join("a.jpg");
    rated(&p);
    online(&p);
    assert!(!files::fetch(&p, &AtomicBool::new(true)).unwrap() && files::is_online_only(&p), "stopped");
    assert!(files::fetch(&p, &AtomicBool::new(false)).unwrap());
    let e = entry::load(&p).unwrap();
    assert_eq!((e.online_only, e.kind, meta::read(&p).unwrap().rating), (false, Kind::Image, 4));
    assert!(files::fetch(&d, &AtomicBool::new(false)).is_err(), "never a folder");
    assert!(files::room(&d).unwrap() > 1 << 20);
}

/// The check only helps if there is no way around it.
#[test]
fn nothing_else_in_the_project_opens_files() {
    const WAYS: [&str; 8] = ["File::open(", "fs::read(", "fs::read_to_string(", "image::open(", "ImageReader::open(", "fs::copy(", "imagesize::size(", ".read(true)"];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let (mut looked, mut found) = (0, vec![]);
    for part in ["core/src", "core/src/meta", "core/src/update", "app/src", "app/src/together", "mcp/src", "room/src"] {
        for f in fs::read_dir(root.join(part)).unwrap().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "rs")) {
            // Git may have given it the line endings of Windows.
            let text = fs::read_to_string(&f).unwrap().replace("\r\n", "\n");
            // Tests at the end of a file may read what they made.
            let code = text.split("#[cfg(test)]\nmod ").next().unwrap();
            looked += 1;
            for (n, l) in code.lines().enumerate() { if WAYS.iter().any(|w| l.contains(w)) { found.push(format!("{}:{}", f.file_name().unwrap().to_str().unwrap(), n + 1)) } }
        }
    }
    assert!(looked > 30);
    found.retain(|f| !f.starts_with("files.rs") && !f.starts_with("attributes.rs"));
    assert!(found.is_empty(), "these read files without the check in files.rs: {found:?}");
}
