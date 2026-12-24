use bridgecraft_core::filter::{Facet, Filter};
use bridgecraft_core::{bin, entry, handoff, meta, rename, xmp::{Change, Tags}};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("bridgecraft-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// Header, one comment segment, then stand-in image data.
const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xFE, 0, 4, 9, 9, 0xFF, 0xDA, 0, 2, 7, 7, 7, 0xFF, 0xD9];

#[test]
fn jpeg_tags_go_inside_and_pixels_stay() {
    let d = dir("jpeg");
    let p = d.join("a.jpg");
    fs::write(&p, JPEG).unwrap();
    meta::write(&p, &Change { rating: Some(3), ..Default::default() }).unwrap();
    meta::write(&p, &Change { keywords: Some(vec!["sea".into()]), ..Default::default() }).unwrap();
    let t = meta::read(&p).unwrap();
    assert_eq!((t.rating, t.keywords), (3, vec!["sea".to_string()]));
    let b = fs::read(&p).unwrap();
    assert!(b.starts_with(&JPEG[..8]) && b.ends_with(&JPEG[8..]));
    assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "no sidecar or temp file left");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn damaged_jpeg_is_left_alone() {
    let d = dir("bad");
    let p = d.join("a.jpg");
    fs::write(&p, b"not a jpeg").unwrap();
    assert!(meta::write(&p, &Change { rating: Some(3), ..Default::default() }).is_err());
    assert_eq!(fs::read(&p).unwrap(), b"not a jpeg");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn rename_swaps_and_carries_sidecars() {
    let d = dir("swap");
    for n in ["1.cr3", "2.cr3"] { fs::write(d.join(n), n).unwrap() }
    meta::write(&d.join("1.cr3"), &Change { rating: Some(5), ..Default::default() }).unwrap();
    let steps = rename::plan(&[d.join("2.cr3"), d.join("1.cr3")], "{n}", 1).unwrap();
    rename::apply(&steps).unwrap();
    assert_eq!(fs::read(d.join("2.cr3")).unwrap(), b"1.cr3");
    assert_eq!(meta::read(&d.join("2.cr3")).unwrap().rating, 5);
    assert_eq!(meta::read(&d.join("1.cr3")).unwrap().rating, 0);
    assert_eq!(entry::scan(&d).unwrap().len(), 2);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn rename_never_overwrites() {
    let d = dir("clash");
    for n in ["a.png", "b.png", "x_1.png"] { fs::write(d.join(n), n).unwrap() }
    let files = [d.join("a.png"), d.join("b.png")];
    assert!(rename::plan(&files, "x_{n}", 1).is_err());
    assert!(rename::plan(&files, "same", 1).is_err());
    assert!(rename::plan(&files, "../{n}", 1).is_err());
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn finds_craft_and_yearly_adobe_apps() {
    let d = dir("apps");
    for p in ["PhotoCraft.app", "Adobe Photoshop 2026/Adobe Photoshop 2026.app", "Adobe Photoshop 2026/Uninstall Adobe Photoshop.app", "Other.app"] {
        fs::create_dir_all(d.join(p)).unwrap();
    }
    let names: Vec<_> = handoff::find_mac(&[d.clone()]).into_iter().map(|a| a.name).collect();
    assert_eq!(names, ["Adobe Photoshop 2026", "PhotoCraft"]);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn finds_windows_programs() {
    let d = dir("programs");
    for p in ["Adobe Photoshop 2026/Photoshop.exe", "Adobe After Effects 2026/Support Files/AfterFX.exe", "Adobe Lightroom Classic/Lightroom.exe",
        "Adobe Premiere Pro 2026/Adobe Premiere Pro.exe", "PhotoCraft/PhotoCraft.exe", "Adobe Photoshop Elements 2026/Photoshop.exe", "FilmCraft/readme.txt"] {
        fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
        fs::write(d.join(p), "").unwrap();
    }
    let names: Vec<_> = handoff::find_windows(&[d.clone()]).into_iter().map(|a| a.name).collect();
    assert_eq!(names, ["Adobe After Effects 2026", "Adobe Lightroom Classic", "Adobe Photoshop 2026", "Adobe Premiere Pro 2026", "PhotoCraft"]);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn hidden_files_and_sidecars_are_left_out() {
    let d = dir("hidden");
    for n in ["seen.png", "seen.png.xmp", ".secret", "desktop.ini"] { fs::write(d.join(n), n).unwrap() }
    let hidden = if cfg!(windows) { "desktop.ini" } else { ".secret" };
    #[cfg(windows)]
    assert!(std::process::Command::new("attrib").arg("+h").arg(d.join(hidden)).status().unwrap().success());
    let names: Vec<_> = entry::scan(&d).unwrap().into_iter().map(|e| e.name).collect();
    assert!(names.contains(&"seen.png".to_string()) && !names.contains(&hidden.to_string()));
    assert_eq!(names.len(), 2, "{names:?}");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn entries_carry_dates() {
    let d = dir("dates");
    fs::write(d.join("a.png"), "").unwrap();
    let e = &entry::scan(&d).unwrap()[0];
    let day = entry::day(e.modified.unwrap()).unwrap();
    assert!(day.len() == 10 && day.starts_with("20"), "{day}");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn filters_count_and_combine() {
    let d = dir("filter");
    for n in ["a.png", "b.png", "c.docx"] { fs::write(d.join(n), n).unwrap() }
    fs::create_dir(d.join("sub")).unwrap();
    let entries = entry::scan(&d).unwrap();
    let tag = |rating, label: &str, word: &str| Tags { rating, label: label.into(), keywords: vec![word.into()] };
    let tags = HashMap::from([(d.join("a.png"), tag(4, "Red", "sea")), (d.join("c.docx"), tag(-1, "Red", "land"))]);
    let shown = |f: &Filter| entries.iter().filter(|e| f.allows(e, tags.get(&e.path).unwrap_or(&Tags::default()))).map(|e| e.name.clone()).collect::<Vec<_>>();
    let text = |v: &[(&str, usize)]| v.iter().map(|(a, n)| (a.to_string(), *n)).collect::<Vec<_>>();

    let mut f = Filter::default();
    let counts = f.count(&entries, &tags);
    assert_eq!(counts[&Facet::Label], text(&[("", 1), ("Red", 2)]), "folders have no label");
    assert_eq!(counts[&Facet::Rating], text(&[("4", 1), ("0", 1), ("-1", 1)]));
    assert_eq!(counts[&Facet::Type], text(&[("Folder", 1), ("PNG image", 2), ("Word document", 1)]));
    assert_eq!(counts[&Facet::Modified].iter().map(|c| c.1).sum::<usize>(), 4);

    f.toggle(Facet::Label, "Red");
    assert_eq!(shown(&f), ["a.png", "c.docx"]);
    f.toggle(Facet::Type, "PNG image");
    assert_eq!(shown(&f), ["a.png"], "groups narrow each other");
    f.toggle(Facet::Label, "");
    assert_eq!(shown(&f), ["a.png", "b.png"], "values in one group add up");
    f.toggle(Facet::Keyword, "gone");
    assert!(shown(&f).is_empty() && f.count(&entries, &tags)[&Facet::Keyword].contains(&("gone".into(), 0)));
    for (g, v) in [(Facet::Label, "Red"), (Facet::Label, ""), (Facet::Type, "PNG image"), (Facet::Keyword, "gone")] { f.toggle(g, v) }
    assert!(f.is_empty() && shown(&f).len() == 4);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn new_folders_never_replace_or_escape() {
    let d = dir("mkdir");
    assert!(rename::new_folder(&d, "Shoot A").unwrap().is_dir());
    for bad in ["Shoot A", "", "../up", ".hidden"] { assert!(rename::new_folder(&d, bad).is_err(), "{bad}") }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_shared_sidecar_stays_until_its_last_photo_leaves() {
    let d = dir("shared");
    for n in ["1.cr3", "1.dng", "1.xmp", "2.png", "2.png.xmp"] { fs::write(d.join(n), n).unwrap() }
    fs::create_dir(d.join("1")).unwrap();
    let (a, b) = (d.join("1.cr3"), d.join("1.dng"));
    assert_eq!(bin::own_sidecar(&a, &[a.clone()]), None);
    assert_eq!(bin::own_sidecar(&a, &[a.clone(), b]), Some(d.join("1.xmp")));
    assert_eq!(bin::own_sidecar(&d.join("1"), &[d.join("1")]), None);
    assert_eq!(bin::own_sidecar(&d.join("2.png"), &[d.join("2.png")]), Some(d.join("2.png.xmp")));
    fs::remove_dir_all(d).unwrap();
}

/// Uses the real Trash, so it only runs when pointed at a scratch folder, best on a scratch disk.
#[test]
#[ignore = "set BRIDGECRAFT_BIN_TEST to a scratch folder"]
fn discards_a_file_with_its_sidecar() {
    let d = PathBuf::from(std::env::var_os("BRIDGECRAFT_BIN_TEST").expect("a scratch folder"));
    for n in ["bin-1.cr3", "bin-1.xmp", "bin-2.png"] { fs::write(d.join(n), n).unwrap() }
    bin::discard(&[d.join("bin-1.cr3")]).unwrap();
    assert!(!d.join("bin-1.cr3").exists() && !d.join("bin-1.xmp").exists() && d.join("bin-2.png").exists());
    assert!(bin::discard(&[d.join("missing.png")]).is_err());
}
