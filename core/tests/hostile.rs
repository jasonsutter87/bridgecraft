//! Files made to cause trouble. Each must be refused quickly, cost nothing but
//! itself, and never be written to.
mod common;

use bridgecraft_core::meta;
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
