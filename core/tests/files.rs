use bridgecraft_core::{entry, handoff, meta, rename, xmp::Change};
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
