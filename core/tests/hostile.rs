//! Files made to cause trouble. Each must be refused quickly, cost nothing but
//! itself, and never be written to.
mod common;

use bridgecraft_core::meta;
#[cfg(unix)]
use bridgecraft_core::{entry, facts, icons::Session, pictures};
use common::*;
use std::fs;
use std::time::Duration;

/// Ample for a slow computer, and far less than any of these took before.
const SOON: Duration = Duration::from_secs(10);
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

fn packet(attributes: &str, inside: &str) -> String {
    format!("<r:RDF xmlns:r=\"{RDF}\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:z=\"urn:z\"><r:Description xmp:Rating=\"3\"{attributes}>{inside}</r:Description></r:RDF>")
}
fn jpeg_with(text: &str) -> Vec<u8> {
    [&[0xFF, 0xD8][..], &segment(0xE1, &[b"http://ns.adobe.com/xap/1.0/\0", text.as_bytes()].concat()), &[0xFF, 0xDA, 0, 2, 7, 0xFF, 0xD9]].concat()
}
fn nested(levels: usize, start: impl Fn(usize) -> String) -> String { (0..levels).map(start).collect::<String>() + &"</a>".repeat(levels) }

/// Reading says why not, and saving leaves the file as it was.
fn refused(name: &str, bytes: &[u8]) {
    let d = scratch();
    let p = d.join(name);
    fs::write(&p, bytes).unwrap();
    let side = name.strip_suffix(".xmp").map(|of| d.join(of));
    if let Some(of) = &side { fs::write(of, "8BPS").unwrap() }
    let file = side.unwrap_or(p.clone());
    let why = meta::read(&file).unwrap_err();
    assert!(why.contains("too"), "{name}: {why}");
    assert!(meta::write(&file, &rate(5)).unwrap_err().contains("too"));
    assert!(meta::credits(&file).is_empty());
    assert_eq!(fs::read(&p).unwrap(), bytes, "{name}");
}

#[test]
#[ignore = "run by the test below"]
fn deep() {
    let xmp = packet("", &nested(4_000, |_| "<a>".into()));
    refused("a.jpg", &jpeg_with(&xmp));
    refused("a.png", &png(&xmp_chunk(&xmp), &[]));
    refused("a.psd.xmp", xmp.as_bytes());
}
#[test]
fn deeply_nested_tags_do_not_end_the_program() { alone("deep", SOON).unwrap() }

#[test]
#[ignore = "run by the test below"]
fn wide() {
    refused("a.png", &png(&xmp_chunk(&packet("", &nested(5_000, |i| format!("<a xmlns:n{i}=\"u{i}\">")))), &[]));
    refused("b.png", &png(&xmp_chunk(&packet(&(0..160_000).map(|i| format!(" a{i}=\"\"")).collect::<String>(), "")), &[]));
    refused("b.psd.xmp", packet(&format!(" xmlns:n=\"{}\"{}", "u".repeat(1_000_000), (0..900).map(|i| format!(" n:a{i}=\"\"")).collect::<String>()), "").as_bytes());
    refused("c.psd.xmp", packet("", &(0..100_000).map(|i| format!("<a xmlns:n{i}=\"u{i}\"/>")).collect::<String>()).as_bytes());
}
#[test]
fn tags_that_take_forever_to_read_are_refused() { alone("wide", SOON).unwrap() }

/// Far more than any real file we know of, in the shapes that Lightroom and Photoshop write.
#[test]
fn tags_of_heavily_edited_pictures_still_open() {
    let settings: String = (0..900).map(|i| format!(" z:Setting{i}=\"+{i}.25\"")).collect();
    let events: String = (0..20_000).map(|i| format!("<r:li z:action=\"saved\" z:instanceID=\"xmp.iid:{i:032x}\" z:when=\"2026-12-24T03:00:00+01:00\" z:softwareAgent=\"An editor 27.1 (Macintosh)\" z:changed=\"/\"/>")).collect();
    let before: String = (0..100_000).map(|i| format!("<r:li>xmp.did:{i:032x}</r:li>")).collect();
    let masks = "<z:M><r:Seq><r:li>".repeat(12) + "mask" + &"</r:li></r:Seq></z:M>".repeat(12);
    let xmp = packet(&settings, &format!("<z:History><r:Seq>{events}</r:Seq></z:History><z:Ancestors><r:Bag>{before}</r:Bag></z:Ancestors>{masks}"));
    assert!(xmp.len() > 8_000_000, "{}", xmp.len());
    let d = scratch();
    let p = d.join("a.png");
    fs::write(&p, png(&xmp_chunk(&xmp), &[])).unwrap();
    assert_eq!(meta::read(&p).unwrap().rating, 3);
    meta::write(&p, &rate(5)).unwrap();
    assert_eq!(meta::read(&p).unwrap().rating, 5);
}

/// `/dev/null` stands in for devices that never end: it is just as little a file.
#[cfg(unix)]
fn not_files(d: &std::path::Path, names: [&str; 2]) {
    std::os::unix::fs::symlink("/dev/null", d.join(names[0])).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(d.join(names[1])).status().unwrap().success());
}

#[cfg(unix)]
#[test]
fn only_files_and_folders_are_listed() {
    let d = scratch();
    not_files(&d, ["device.jpg", "pipe.jpg"]);
    fs::write(d.join("a.jpg"), JPEG).unwrap();
    fs::create_dir(d.join("sub")).unwrap();
    for (to, name) in [("a.jpg", "link.jpg"), ("sub", "way"), ("pipe.jpg", "to pipe.jpg")] { std::os::unix::fs::symlink(d.join(to), d.join(name)).unwrap() }
    let names: Vec<_> = entry::scan(&d).unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["sub", "way", "a.jpg", "link.jpg"]);
}

#[cfg(unix)]
#[test]
#[ignore = "run by the test below"]
fn pipes_and_devices() {
    let d = scratch();
    not_files(&d, ["a.jpg", "b.jpg"]);
    not_files(&d, ["c.png", "d.png"]);
    not_files(&d, ["e.psd.xmp", "f.psd.xmp"]);
    not_files(&d, ["g.cr2", "h.heic"]);
    for n in ["e.psd", "f.psd"] { fs::write(d.join(n), "8BPS").unwrap() }
    for n in ["a.jpg", "b.jpg", "c.png", "d.png", "e.psd", "f.psd"] {
        assert!(meta::read(&d.join(n)).unwrap_err().contains("ordinary file"), "{n}");
        assert!(meta::write(&d.join(n), &rate(1)).is_err(), "{n}");
    }
    for n in ["a.jpg", "b.jpg", "c.png", "d.png", "e.psd", "f.psd", "g.cr2", "h.heic"] {
        facts::read(&d.join(n));
        assert!(pictures::decode(&Session::start(), &d.join(n), 100).is_none(), "{n}");
    }
}
#[cfg(unix)]
#[test]
fn a_pipe_or_a_device_is_not_waited_for() { alone("pipes_and_devices", SOON).unwrap() }

#[test]
fn a_file_that_is_too_large_is_not_read_whole() {
    let d = scratch();
    fs::write(d.join("a.psd"), "8BPS").unwrap();
    fs::File::create(d.join("a.psd.xmp")).unwrap().set_len(17 * 1024 * 1024).unwrap();
    assert!(meta::read(&d.join("a.psd")).unwrap_err().contains("too large"));
    // An unusually long text in a PNG only matters if it is the tags.
    let long = vec![b' '; 17 * 1024 * 1024];
    fs::write(d.join("a.png"), png(&[chunk(b"iTXt", &long), xmp_chunk(&packet("", ""))].concat(), &[])).unwrap();
    assert_eq!(meta::read(&d.join("a.png")).unwrap().rating, 3);
    fs::write(d.join("b.png"), png(&xmp_chunk(std::str::from_utf8(&long).unwrap()), &[])).unwrap();
    assert!(meta::read(&d.join("b.png")).unwrap_err().contains("too many bytes"));
}

/// The Mac's converter writes a file for us. Something left at a name it might use must stay as it is.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "run by the test below"]
fn temporary_names() {
    let d = scratch();
    let (temp, mine) = (d.join("temp"), d.join("mine.txt"));
    fs::create_dir(&temp).unwrap();
    fs::write(&mine, "mine").unwrap();
    for n in 0..50 { std::os::unix::fs::symlink(&mine, temp.join(format!("bridgecraft-{}-{n}.png", std::process::id()))).unwrap() }
    // This process runs only this test.
    std::env::set_var("TMPDIR", &temp);
    let p = d.join("a.cr2");
    image::RgbImage::from_pixel(64, 48, image::Rgb([200, 40, 40])).save_with_format(&p, image::ImageFormat::Png).unwrap();
    let shown = pictures::decode(&Session::start(), &p, 32).expect("the converter reads it");
    assert_eq!(shown.dimensions(), (32, 24));
    assert_eq!(fs::read_to_string(&mine).unwrap(), "mine");
    assert_eq!(fs::read_dir(&temp).unwrap().count(), 50, "nothing left behind");
}
#[cfg(target_os = "macos")]
#[test]
fn converting_a_picture_never_writes_to_a_planted_name() { alone("temporary_names", SOON * 3).unwrap() }
