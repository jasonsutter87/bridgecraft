//! Rules that hold for any picture, any tags and any names, tried on many made-up ones.
//! The seed is fixed, so a failure on CI is the same failure here.
mod common;

use bridgecraft_core::entry::natural;
use bridgecraft_core::rename;
use bridgecraft_core::xmp::{self, Change};
use bridgecraft_core::{facts, meta, pictures};
use common::*;
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

fn config() -> ProptestConfig { ProptestConfig { cases: 96, rng_seed: RngSeed::Fixed(20261224), failure_persistence: None, ..Default::default() } }

/// Words people type, with what XML and other alphabets make difficult.
fn word() -> impl Strategy<Value = String> { "[a-zA-Z0-9<>&\"' é海🐕]{0,12}".prop_map(|s| s.trim().to_owned()) }
fn change() -> impl Strategy<Value = Change> {
    let keywords = prop::collection::vec(word().prop_filter("empty", |w| !w.is_empty()), 0..5);
    (prop::option::of(-1..=5i8), prop::option::of(word()), prop::option::of(keywords)).prop_map(|(rating, label, keywords)| Change { rating, label, keywords })
}

/// Header segments of any kind but ours, then "pixels".
fn any_jpeg() -> impl Strategy<Value = Vec<u8>> {
    let part = (prop::sample::select(vec![0xE0u8, 0xE1, 0xE2, 0xED, 0xFE, 0xDB, 0xC4]), prop::collection::vec(any::<u8>(), 0..60));
    (prop::collection::vec(part, 0..6), prop::collection::vec(any::<u8>(), 0..40)).prop_map(|(parts, pixels)| {
        let head: Vec<u8> = parts.iter().flat_map(|(m, b)| segment(*m, b)).collect();
        [&[0xFF, 0xD8][..], &head, &[0xFF, 0xDA, 0, 2], &pixels, &[0xFF, 0xD9]].concat()
    })
}
fn any_png() -> impl Strategy<Value = Vec<u8>> {
    let part = (prop::sample::select(vec![*b"tEXt", *b"gAMA", *b"iTXt", *b"zzZz"]), prop::collection::vec(any::<u8>(), 0..60));
    let some = || prop::collection::vec(part.clone(), 0..4).prop_map(|v| v.iter().flat_map(|(k, b)| chunk(k, b)).collect::<Vec<u8>>());
    (some(), some()).prop_map(|(a, b)| png(&a, &b))
}

/// The file without our XMP block, so what is left can be compared.
fn without_ours(b: &[u8], name: &str) -> Vec<u8> {
    let (mark, before, after) = if name.ends_with("jpg") { (&b"http://ns.adobe.com/xap/1.0/\0"[..], 4, 0) } else { (&b"XML:com.adobe.xmp\0"[..], 8, 4) };
    let at = b.windows(mark.len()).position(|w| w == mark).unwrap() - before;
    let len = if after == 0 { 2 + u16::from_be_bytes([b[at + 2], b[at + 3]]) as usize } else { 12 + u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize };
    [&b[..at], &b[at + len..]].concat()
}

/// Real headers of each kind, with tags inside where they can hold them.
fn seeds() -> Vec<(&'static str, Vec<u8>)> {
    let tags = xmp::edit(xmp::EMPTY, &Change { rating: Some(3), label: Some("Red".into()), keywords: Some(vec!["sea".into(), "sky".into()]) }).unwrap();
    let spot = gps("S", [(12, 1), (30, 1), (0, 1)], "E", [(45, 1), (15, 1), (0, 1)]);
    let camera = exif_with_gps(&[(0x010F, 2, b"Maker\0".to_vec()), (0x011A, 5, ratio(72, 1))], &[(0x829A, 5, ratio(1, 200))], &spot);
    let tags = tags.replace(" rdf:about", " xmlns:exif=\"http://ns.adobe.com/exif/1.0/\" exif:GPSLatitude=\"12,30S\" exif:GPSLongitude=\"45,15E\" rdf:about");
    assert!(xmp::spot(&tags).is_some());
    let packet = [b"http://ns.adobe.com/xap/1.0/\0", tags.as_bytes()].concat();
    let jpeg = [&[0xFF, 0xD8][..], &segment(0xE1, &[b"Exif\0\0", &camera[..]].concat()), &segment(0xE1, &packet), &segment(0xC0, &[8, 0, 9, 0, 9, 1, 1, 0x11, 0]), &[0xFF, 0xDA, 0, 2, 7, 0xFF, 0xD9]].concat();
    let webp = [b"RIFF", &(camera.len() as u32 + 12).to_le_bytes()[..], b"WEBPEXIF", &(camera.len() as u32).to_le_bytes(), &camera].concat();
    let psd = [&b"8BPS\0\x01\0\0\0\0\0\0\0\x03\0\0\0\x09\0\0\0\x09\0\x08\0\x03\0\0\0\0\0\0\0\x20"[..], b"8BIM\x03\xED\0\0\0\0\0\x10\0\x48\0\0\0\x01\0\x01\0\x48\0\0\0\x01\0\x01", &[0; 12]].concat();
    vec![("a.jpg", jpeg), ("a.png", png(&[xmp_chunk(&tags), chunk(b"eXIf", &camera), chunk(b"iCCP", b"p\0\0x")].concat(), &[])), ("a.tif", camera.clone()), ("a.cr2", camera), ("a.webp", webp), ("a.psd", psd), ("a.psd.xmp", tags.into_bytes())]
}
#[derive(Clone, Debug)]
enum Damage { Set(u8), Flip(u8), Number([u8; 4]), Cut, Repeat(usize), Text(&'static str) }
fn damage() -> impl Strategy<Value = Vec<(prop::sample::Index, Damage)>> {
    let one = prop_oneof![
        any::<u8>().prop_map(Damage::Set), (0..8u8).prop_map(|b| Damage::Flip(1 << b)), Just(Damage::Cut), (1..64usize).prop_map(Damage::Repeat),
        prop::sample::select(vec![[0; 4], [0xFF; 4], [0x7F, 0xFF, 0xFF, 0xFF], [0xFF, 0xFF, 0xFF, 0x7F], [0, 0, 0, 1], [0x80, 0, 0, 0]]).prop_map(Damage::Number),
        prop::sample::select(vec!["<a>", "</rdf:RDF>", "<rdf:RDF>", "<rdf:Description>", "\"", "<!--", "&#0;", "<!DOCTYPE a>", " xmp:Rating=\"9\"", "/>"]).prop_map(Damage::Text),
    ];
    prop::collection::vec((any::<prop::sample::Index>(), one), 1..6)
}

proptest! {
    // Short enough for every push. For a longer run, set BRIDGECRAFT_FUZZ to a number of cases.
    #![proptest_config(ProptestConfig { cases: std::env::var("BRIDGECRAFT_FUZZ").ok().and_then(|n| n.parse().ok()).unwrap_or(300), ..config() })]

    #[test]
    fn damaged_headers_and_tags_are_survived_quickly(all in damage()) {
        for (name, mut b) in seeds() {
            for (at, how) in &all {
                if b.is_empty() { break }
                let at = at.index(b.len());
                match how {
                    Damage::Set(v) => b[at] = *v,
                    Damage::Flip(v) => b[at] ^= v,
                    Damage::Number(v) => for (to, from) in b[at..].iter_mut().zip(v) { *to = *from },
                    Damage::Cut => b.truncate(at),
                    Damage::Repeat(n) => { let part = b[at..(at + n).min(b.len())].repeat(3); b.splice(at..at, part); }
                    Damage::Text(t) => { b.splice(at..at, t.bytes()); }
                }
            }
            let d = scratch();
            let p = d.join(name);
            fs::write(&p, &b).unwrap();
            let file = d.join(name.trim_end_matches(".xmp"));
            if file != p { fs::write(&file, "8BPS").unwrap() }
            let start = std::time::Instant::now();
            if let Some(s) = facts::read(&file).spot { prop_assert!(s.lat.abs() <= 90.0 && s.lon.abs() <= 180.0, "{:?} in {}", s, name) }
            let _ = pictures::pixels(&file);
            let could = meta::read(&file).is_ok();
            // Saved so that it can be read again, or not touched.
            match meta::write(&file, &rate(4)) {
                Ok(()) => prop_assert_eq!(meta::read(&file).unwrap().rating, 4, "{}", name),
                Err(_) => prop_assert_eq!(fs::read(&p).unwrap(), b, "{} (readable: {})", name, could),
            }
            prop_assert!(start.elapsed().as_secs() < 5, "{} was slow", name);
        }
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn what_is_written_is_what_is_read(jpeg in any_jpeg(), png in any_png(), first in change(), then in change()) {
        let d = scratch();
        for (name, original) in [("a.jpg", &jpeg), ("a.png", &png)] {
            let p = d.join(name);
            fs::write(&p, original).unwrap();
            for c in [&first, &then] {
                meta::write(&p, c).unwrap();
                prop_assert_eq!(&without_ours(&fs::read(&p).unwrap(), name), original, "only our block differs in {}", name);
            }
            let want: xmp::Tags = then.clone().or(first.clone()).into();
            prop_assert_eq!(meta::read(&p).unwrap(), want);
            let once = fs::read(&p).unwrap();
            meta::write(&p, &then).unwrap();
            prop_assert_eq!(fs::read(&p).unwrap().len(), once.len(), "saving the same tags again adds nothing");
        }
        prop_assert_eq!(fs::read_dir(&*d).unwrap().count(), 2);
    }

    #[test]
    fn a_damaged_file_is_refused_or_saved_whole(jpeg in any_jpeg(), png in any_png(), at in any::<prop::sample::Index>(), byte in any::<u8>(), cut in any::<bool>()) {
        let d = scratch();
        for (name, original) in [("a.jpg", jpeg), ("a.png", png)] {
            let mut bad = original;
            let at = at.index(bad.len());
            if cut { bad.truncate(at) } else { bad[at] ^= byte }
            let p = d.join(name);
            fs::write(&p, &bad).unwrap();
            facts::read(&p);
            let _ = meta::read(&p);
            let saved = meta::write(&p, &rate(3)).is_ok();
            let now = fs::read(&p).unwrap();
            if saved { prop_assert_eq!(meta::read(&p).unwrap().rating, 3) } else { prop_assert_eq!(now, bad) }
        }
        prop_assert_eq!(fs::read_dir(&*d).unwrap().count(), 2, "nothing left behind");
    }

    #[test]
    fn a_file_keeps_its_headers_when_a_header_is_nonsense(head in prop::sample::select(vec![&b"\xFF\xD8"[..], b"\x89PNG\r\n\x1a\n", b"8BPS\0\x01", b"II*\0", b"MM\0*", b""]), rest in prop::collection::vec(any::<u8>(), 0..400)) {
        let d = scratch();
        for name in ["a.jpg", "a.png", "a.psd", "a.tif", "a.cr2", "a.heic", "a.webp"] {
            let p = d.join(name);
            fs::write(&p, [head, &rest].concat()).unwrap();
            facts::read(&p); // must come back, whatever it says
            fs::remove_file(p).unwrap();
        }
    }

    #[test]
    fn xmp_from_other_apps_keeps_its_own_properties(c in change(), value in word(), attribute in any::<bool>()) {
        let value = value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
        let inside = if attribute { format!("z:Mine=\"{value}\"/>") } else { format!("><z:Mine>{value}</z:Mine></r:Description>") };
        let theirs = format!("<r:RDF xmlns:r=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><r:Description xmlns:z=\"urn:z\" {inside}</r:RDF>");
        let ours = xmp::edit(&theirs, &c).unwrap();
        let mine = if attribute { format!("z:Mine=\"{value}\"") } else { format!("<z:Mine>{value}</z:Mine>") };
        prop_assert!(ours.contains(&mine));
        prop_assert_eq!(xmp::present(&xmp::strip(&ours).unwrap()).unwrap(), Change::default());
    }

    #[test]
    fn rename_and_undo_leave_no_trace(names in prop::collection::btree_set("[a-c]{1,2}[0-9]{0,2}", 1..8), pattern in prop::sample::select(vec!["{n}", "{name}_{n:3}", "a{n}", "b{name}"]), start in 0usize..20, tagged in any::<u8>()) {
        let d = scratch();
        let files: Vec<_> = names.iter().map(|n| d.join(format!("{n}.psd"))).collect();
        for (i, f) in files.iter().enumerate() {
            fs::write(f, i.to_string()).unwrap();
            if tagged >> i & 1 == 1 { meta::write(f, &rate((i % 5) as i8 + 1)).unwrap() }
        }
        let all = || fs::read_dir(&*d).unwrap().map(|e| e.unwrap().path()).map(|p| { let b = fs::read(&p).unwrap(); (p, b) }).collect::<BTreeMap<_, _>>();
        let before = all();
        let Ok(steps) = rename::plan(&files, pattern, start) else { return Ok(()) };
        rename::apply(&steps).unwrap();
        for (i, s) in steps.iter().enumerate() {
            prop_assert_eq!(fs::read_to_string(&s.to).unwrap(), i.to_string());
            prop_assert_eq!(meta::read(&s.to).unwrap().rating, if tagged >> i & 1 == 1 { (i % 5) as i8 + 1 } else { 0 });
        }
        prop_assert_eq!(all().len(), before.len());
        rename::apply(&rename::undo(&steps)).unwrap();
        prop_assert_eq!(all(), before);
    }

    /// Any numbers at all: either a place on Earth that the numbers mean, or none.
    #[test]
    fn a_location_is_right_or_missing(lat in prop::array::uniform3((0..100i32, prop::sample::select(vec![1, 1, 1, 10, 0, -1]))), lon in prop::array::uniform3((0..200i32, prop::sample::select(vec![1, 1, 1, 10, 0, -1]))),
        ns in prop::sample::select(vec!["N", "S", "s", "", "E", "\u{1}"]), ew in prop::sample::select(vec!["E", "W", "w", "", "N"])) {
        let d = scratch();
        let p = d.join("a.jpg");
        fs::write(&p, jpeg_with_exif(&exif_with_gps(&[], &[], &gps(ns, lat, ew, lon)))).unwrap();
        // Exif fractions are never below zero, so -1 is read as four billion.
        let sum = |v: [(i32, i32); 3]| { let v = v.map(|(a, b)| a as f64 / b as u32 as f64); (v[0] + v[1] / 60.0 + v[2] / 3600.0, v[1].max(v[2]) <= 60.0 && v.iter().all(|n| n.is_finite())) };
        let ((north, a), (east, b)) = (sum(lat), sum(lon));
        let known = a && b && north <= 90.0 && east <= 180.0 && (north, east) != (0.0, 0.0) && ["N", "S", "s"].contains(&ns) && ["E", "W", "w"].contains(&ew);
        let found = facts::read(&p).spot;
        prop_assert_eq!(found.is_some(), known, "{:?}", found);
        if let Some(s) = found {
            let (north, east) = (if ns.eq_ignore_ascii_case("s") { -north } else { north }, if ew.eq_ignore_ascii_case("w") { -east } else { east });
            prop_assert!((s.lat - north).abs() < 1e-9 && (s.lon - east).abs() < 1e-9, "{:?}", s);
        }
    }

    /// Sorting panics on an order that contradicts itself.
    #[test]
    fn natural_order_is_consistent(names in prop::collection::btree_set("[aAbB0-3 _.é]{0,5}", 3..12)) {
        let v: Vec<&String> = names.iter().collect();
        for a in &v { for b in &v {
            prop_assert_eq!(natural(a, b), natural(b, a).reverse());
            prop_assert_eq!(natural(a, b) == Ordering::Equal, a == b);
            for c in &v { if natural(a, b).is_le() && natural(b, c).is_le() { prop_assert!(natural(a, c).is_le(), "{a:?} {b:?} {c:?}") } }
        } }
        prop_assert_eq!(v.iter().collect::<BTreeSet<_>>().len(), v.len());
    }
}
