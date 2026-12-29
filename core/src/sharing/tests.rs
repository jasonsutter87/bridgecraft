use super::*;
use image::RgbImage;

fn jpeg() -> Vec<u8> {
    let mut b = std::io::Cursor::new(vec![]);
    RgbImage::from_fn(48, 32, |x, y| image::Rgb([x as u8 * 5, y as u8 * 7, 90])).write_to(&mut b, image::ImageFormat::Jpeg).unwrap();
    b.into_inner()
}
fn png() -> Vec<u8> {
    let mut b = std::io::Cursor::new(vec![]);
    RgbImage::from_fn(48, 32, |x, y| image::Rgb([x as u8 * 5, y as u8 * 7, 90])).write_to(&mut b, image::ImageFormat::Png).unwrap();
    b.into_inner()
}
fn segment(marker: u8, body: &[u8]) -> Vec<u8> { [&[0xFF, marker], (body.len() as u16 + 2).to_be_bytes().as_slice(), body].concat() }
fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut crc = crc32fast::Hasher::new();
    crc.update(kind); crc.update(body);
    [&(body.len() as u32).to_be_bytes()[..], kind, body, &crc.finalize().to_be_bytes()].concat()
}
fn text(tag: Tag, s: &str) -> exif::Field { exif::Field { tag, ifd_num: In::PRIMARY, value: exif::Value::Ascii(vec![s.into()]) } }
/// Everything a camera and a careless app could write.
fn exif_of_a_camera(o: u16) -> Vec<u8> {
    let degrees = |d| exif::Value::Rational([d, 30, 0].map(|n| exif::Rational { num: n, denom: 1 }).into());
    let all = [
        text(Tag::Make, "Acme"), text(Tag::Model, "Acme 1"), text(Tag::BodySerialNumber, "SN-12345"), text(Tag::Artist, "Ann Example"), text(Tag::DateTimeOriginal, "2026:01:02 03:04:05"),
        exif::Field { tag: Tag::Orientation, ifd_num: In::PRIMARY, value: exif::Value::Short(vec![o]) },
        text(Tag::GPSLatitudeRef, "N"), exif::Field { tag: Tag::GPSLatitude, ifd_num: In::PRIMARY, value: degrees(41) }, text(Tag::GPSLongitudeRef, "E"), exif::Field { tag: Tag::GPSLongitude, ifd_num: In::PRIMARY, value: degrees(12) },
    ];
    let mut w = exif::experimental::Writer::new();
    for f in &all { w.push_field(f) }
    let mut b = std::io::Cursor::new(vec![]);
    w.write(&mut b, false).unwrap();
    b.into_inner()
}
const PACKET: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:aux="http://ns.adobe.com/exif/1.0/aux/" xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:xmp="http://ns.adobe.com/xap/1.0/" aux:SerialNumber="SN-777" photoshop:City="Rome" xmp:Rating="4"><dc:creator><rdf:Seq><rdf:li>Ben Example</rdf:li></rdf:Seq></dc:creator><dc:subject><rdf:Bag><rdf:li>family</rdf:li></rdf:Bag></dc:subject></rdf:Description></rdf:RDF></x:xmpmeta>"#;

fn told_jpeg(o: u16) -> Vec<u8> {
    let plain = jpeg();
    let news = [&[0x1C, 2, 90, 0, 4][..], b"Oslo", &[0x1C, 2, 80, 0, 3], b"Cat"].concat();
    let shop = [PHOTOSHOP, b"8BIM", &[4, 4, 0, 0], &(news.len() as u32).to_be_bytes(), &news].concat();
    let extra = [segment(0xE1, &[b"Exif\0\0".as_slice(), &exif_of_a_camera(o)].concat()), segment(0xE1, &[XMP, PACKET.as_bytes()].concat()), segment(0xED, &shop), segment(0xE2, b"MPF\0more pictures"), segment(0xFE, b"made at home")].concat();
    // Some phones put a film behind the picture.
    [&plain[..2], &extra, &plain[2..], b"ftypmp42 a film"].concat()
}
fn told_png(o: u16) -> Vec<u8> {
    let plain = png();
    let extra = [chunk(b"eXIf", &exif_of_a_camera(o)), chunk(b"iTXt", &[b"XML:com.adobe.xmp\0\0\0\0\0", PACKET.as_bytes()].concat()), chunk(b"tEXt", b"Author\0Cat"), chunk(b"tEXt", b"parameters\0a prompt"), chunk(b"tIME", &[7, 234, 1, 2, 3, 4, 5])].concat();
    [&plain[..33], &extra, &plain[33..], b"more"].concat()
}
fn seen(b: &[u8]) -> image::DynamicImage {
    use image::ImageDecoder;
    let mut d = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().unwrap().into_decoder().unwrap();
    let o = d.orientation().unwrap();
    let mut i = image::DynamicImage::from_decoder(d).unwrap();
    i.apply_orientation(o);
    i
}

#[test]
fn a_clean_copy_shows_the_same_and_tells_nothing() {
    let d = tempfile::tempdir().unwrap();
    for (name, told) in [("a.jpg", told_jpeg as fn(u16) -> Vec<u8>), ("b.png", told_png)] {
        for o in [1, 3, 6] {
            let (p, b) = (d.path().join(name), told(o));
            std::fs::write(&p, &b).unwrap();
            let r = check(&p).unwrap();
            assert!(r.can_clean && r.complete);
            let has = |c, s: &str| r.found.get(&c).is_some_and(|v| v.iter().any(|t| t.contains(s)));
            assert!(has(Carries::Place, "41") && has(Carries::Place, "Rome") && has(Carries::Serial, "SN-12345") && has(Carries::Serial, "SN-777"), "{:?}", r.found);
            assert!(has(Carries::Names, "Ann Example") && has(Carries::Names, "Ben Example") && has(Carries::Names, "Cat") && has(Carries::Words, "family"), "{:?}", r.found);
            assert!(has(Carries::Camera, "Acme") && has(Carries::Date, "2026") && r.found.contains_key(&Carries::Behind));
            assert_eq!(r.found.keys().next(), Some(&Carries::Place), "the most private first");
            let out = d.path().join(format!("{name} {o}"));
            std::fs::create_dir(&out).unwrap();
            let (to, left) = save_clean(&p, &out).unwrap();
            let new = std::fs::read(&to).unwrap();
            assert!(left.is_empty(), "{left:?}");
            assert_eq!(seen(&new), seen(&b), "the same to the last pixel, and the same way up");
            for secret in ["SN-", "Example", "Rome", "Oslo", "Cat", "Acme", "family", "film", "home", "2026", "prompt", "more"] { assert!(!new.windows(secret.len()).any(|w| w == secret.as_bytes()), "{name} still says {secret}") }
            assert_eq!(std::fs::read(&p).unwrap(), b, "the original stays as it is");
            // A second copy gets a name of its own.
            assert_ne!(save_clean(&p, &out).unwrap().0, to);
        }
    }
}

#[test]
fn the_colours_stay_right() {
    let plain = jpeg();
    let profile = segment(0xE2, &[ICC, &[1, 1], &profile::plain(&profile_of("Ann's screen", 2)).unwrap()].concat());
    let adobe = segment(0xEE, b"Adobe\0\x64\0\0\0\0\x01");
    let b = [&plain[..2], &profile, &adobe, &plain[2..]].concat();
    let new = clean_jpeg(&b).unwrap();
    assert_eq!(new.len(), b.len(), "nothing but needed parts");
    let plain = png();
    let b = [&plain[..33], &chunk(b"gAMA", &45455u32.to_be_bytes()), &plain[33..]].concat();
    assert_eq!(clean_png(&b).unwrap(), b);
}

/// A colour profile as a program for calibrating screens writes it, with a part of its own.
fn profile_of(who: &str, version: u8) -> Vec<u8> {
    let xyz = |n: u8| [&b"XYZ \0\0\0\0"[..], &[0, 0, n, 1, 0, 0, n, 2, 0, 0, n, 3]].concat();
    let curve = [&b"curv\0\0\0\0"[..], &1u32.to_be_bytes(), &[2, 51]].concat();
    let desc = if version >= 4 {
        let wide: Vec<u8> = who.encode_utf16().flat_map(u16::to_be_bytes).collect();
        [&b"mluc\0\0\0\0"[..], &1u32.to_be_bytes(), &12u32.to_be_bytes(), b"enUS", &(wide.len() as u32).to_be_bytes(), &28u32.to_be_bytes(), &wide].concat()
    } else { [&b"desc\0\0\0\0"[..], &(who.len() as u32 + 1).to_be_bytes(), who.as_bytes(), &[0; 79]].concat() };
    let all = [(b"desc", desc), (b"wtpt", xyz(1)), (b"rXYZ", [xyz(2), b"SECRET".to_vec()].concat()), (b"gXYZ", xyz(3)), (b"bXYZ", xyz(4)), (b"rTRC", curve.clone()), (b"gTRC", curve.clone()), (b"bTRC", curve), (b"mine", b"text\0\0\0\0SECRET".to_vec())];
    let (mut rows, mut body) = ((all.len() as u32).to_be_bytes().to_vec(), vec![]);
    for (name, held) in &all {
        rows.extend([&name[..], &((132 + all.len() * 12 + body.len()) as u32).to_be_bytes(), &(held.len() as u32).to_be_bytes()].concat());
        body.extend(held);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    let mut head = vec![0; 128];
    head[8] = version;
    head[12..24].copy_from_slice(b"mntrRGB XYZ ");
    head[36..40].copy_from_slice(b"acsp");
    head[80..99].copy_from_slice(b"SECRETcreatorSECRET");
    [head, rows, body].concat()
}
fn has(b: &[u8], what: &str) -> bool { b.windows(what.len()).any(|w| w == what.as_bytes()) }
fn found(b: &[u8]) -> Found { let mut f = Found::new(); if b[0] == 0xFF { in_jpeg(b, &mut f) } else { in_png(b, &mut f) }.unwrap(); f }

#[test]
fn a_colour_profile_keeps_its_colours_and_loses_its_words() {
    for version in [2, 4] {
        let old = profile_of("Ann's screen", version);
        assert_eq!(profile::name(&old).unwrap(), "Ann's screen");
        let new = profile::plain(&old).unwrap();
        assert!(!has(&new, "SECRET") && !has(&new, "Ann") && !has(&new, "A\0n\0n"));
        assert_eq!((profile::name(&new).unwrap(), profile::plain(&new).unwrap()), ("Color profile".into(), new.clone()), "again, it is the same");
        for number in [&b"\0\0\x02\x01\0\0\x02\x02\0\0\x02\x03"[..], b"curv\0\0\0\0\0\0\0\x01\x02\x33"] { assert!(new.windows(number.len()).any(|w| w == number)) }
        // In two pieces, the second one first.
        let plain = jpeg();
        let (a, b) = old.split_at(100);
        let j = [&plain[..2], &segment(0xE2, &[ICC, &[2, 2], b].concat()), &segment(0xE2, &[ICC, &[1, 2], a].concat()), &plain[2..]].concat();
        let plain = png();
        let p = [&plain[..33], &chunk(b"iCCP", &[b"Ann's\0\0", packed(&old).as_slice()].concat()), &plain[33..]].concat();
        for (b, clean) in [(j, clean_jpeg as fn(&[u8]) -> Result<Vec<u8>, String>), (p, clean_png)] {
            assert_eq!(found(&b)[&Carries::Other], ["color profile “Ann's screen”"]);
            let c = clean(&b).unwrap();
            assert!(found(&c).is_empty() && !has(&c, "SECRET") && !has(&c, "Ann") && seen(&c) == seen(&b));
            assert!(has(&c, if b[0] == 0xFF { "ICC_PROFILE" } else { "iCCP" }));
        }
    }
    // One that no program can use is no loss.
    let plain = jpeg();
    let b = [&plain[..2], &segment(0xE2, &[ICC, &[1, 1], b"Ann's own notes"].concat()), &plain[2..]].concat();
    assert_eq!(found(&b)[&Carries::Other], ["a color profile"]);
    assert_eq!(clean_jpeg(&b).unwrap(), clean_jpeg(&plain).unwrap());
    let old = profile_of("Ann", 2);
    for cut in 0..old.len() { let _ = (profile::plain(&old[..cut]), profile::name(&old[..cut])); let mut bad = old.clone(); bad[cut] ^= 0xA5; let _ = (profile::plain(&bad), profile::name(&bad)); }
}

/// Decoders pass over all of these, so the picture looks the same with them.
#[test]
fn parts_that_only_look_needed_are_found_and_go() {
    let plain = jpeg();
    let app0 = [JFIF, b"SECRET\0\0\0"].concat();
    let at = if plain[3] == 0xE0 { 4 + u16::from_be_bytes([plain[4], plain[5]]) as usize } else { 2 };
    for (marker, body) in [(0xDC, b"SECRET".as_slice()), (0xDE, b"SECRET"), (0xC8, b"SECRET"), (0xE0, &app0), (0xEE, b"AdobeSECRET\0")] {
        let part = segment(marker, body);
        let b = [&plain[..at], &part, &part, &plain[at..]].concat();
        assert!(found(&b).contains_key(&Carries::Other), "{marker:x}");
        let new = clean_jpeg(&b).unwrap();
        assert!(found(&new).is_empty() && seen(&new) == seen(&plain));
        // The first Adobe header has a use: it says how the colours were stored.
        assert_eq!(new.windows(6).filter(|w| *w == b"SECRET").count(), usize::from(marker == 0xEE), "{marker:x}");
    }
    let bad = [&plain[..at], &segment(0xDB, &[&[0; 65][..], b"SECRET"].concat()), &plain[at..]].concat();
    assert!(clean_jpeg(&bad).unwrap_err().contains("unusual"));
    let plain = png();
    let end = plain.len() - 12;
    for (kind, body) in [(b"pHYs", b"SECRET12345".as_slice()), (b"bKGD", b"SECRET1"), (b"sBIT", b"SECRET")] {
        let b = [&plain[..33], &chunk(kind, body), &plain[33..]].concat();
        assert!(found(&b).contains_key(&Carries::Other) && clean_png(&b).unwrap() == plain, "{kind:?}");
    }
    let b = [&plain[..33], &chunk(b"bKGD", b"FIRST1"), &chunk(b"bKGD", b"SECRET"), &plain[33..]].concat();
    assert!(found(&b).contains_key(&Carries::Other) && !has(&clean_png(&b).unwrap(), "SECRET"));
    let b = [&plain[..end], &chunk(b"IEND", b"SECRET")].concat();
    assert!(found(&b).contains_key(&Carries::Other));
    assert_eq!(clean_png(&b).unwrap(), plain);
}

#[test]
fn a_profile_can_not_hide_things_behind_its_tables() {
    let old = profile_of("Ann", 2);
    // A table of one point for each colour, and then more.
    let table = [&b"mft1\0\0\0\0\x01\x01\x01\0"[..], &[7; 36], &[7; 256 + 1 + 256], b"SECRET"].concat();
    let mut b = old.clone();
    let at = b.len() as u32;
    let row = b.windows(4).position(|w| w == b"mine").unwrap();
    b[row..row + 12].copy_from_slice(&[&b"A2B0"[..], &at.to_be_bytes(), &(table.len() as u32).to_be_bytes()].concat());
    b.extend(&table);
    b[64..80].copy_from_slice(b"\0\0\0\x01SECRETSECRET");
    let new = profile::plain(&b).unwrap();
    assert!(!has(&new, "SECRET") && new.windows(256).any(|w| w == [7; 256]));
    let mut odd = old.clone();
    odd[12..16].copy_from_slice(b"SECR");
    assert!(profile::plain(&odd).is_none());
    // Many that all point at one large place, which is copied once.
    let mut b = [&old[..128], &20u32.to_be_bytes()].concat();
    let names = [b"rXYZ", b"gXYZ", b"bXYZ", b"rTRC", b"gTRC", b"bTRC", b"kTRC", b"wtpt", b"bkpt", b"chad", b"lumi", b"gamt", b"A2B0", b"A2B1", b"A2B2", b"B2A0", b"B2A1", b"B2A2", b"D2B0", b"D2B1"];
    let len = 1 << 20;
    for n in names { b.extend([&n[..], &372u32.to_be_bytes(), &(len as u32).to_be_bytes()].concat()) }
    b.extend([&b"mpet"[..], &vec![0; len]].concat());
    assert!(profile::plain(&b).is_some_and(|new| new.len() < b.len() + 1000));
    // And at places that overlap, which adds up.
    for n in 0..names.len() { let at = 132 + n * 12 + 4; b[at + 4..at + 8].copy_from_slice(&((len - n) as u32).to_be_bytes()) }
    assert!(profile::plain(&b).is_none());
}

/// The usual sRGB profile has one curve for all three colours, which is most of it.
#[test]
fn a_profile_whose_colours_share_a_curve_is_kept() {
    let curve = [&b"curv\0\0\0\0"[..], &1024u32.to_be_bytes(), &[9; 2048]].concat();
    let mut b = profile_of("Ann", 2);
    let at = b.len() as u32;
    for n in [b"rTRC", b"gTRC", b"bTRC"] {
        let row = b.windows(4).position(|w| w == n).unwrap();
        b[row + 4..row + 12].copy_from_slice(&[at.to_be_bytes(), (curve.len() as u32).to_be_bytes()].concat());
    }
    b.extend(&curve);
    let new = profile::plain(&b).unwrap();
    assert!(new.len() < b.len() + 100 && has(&new, "curv") && !has(&new, "Ann"));
    assert_eq!(profile::plain(&new).unwrap(), new);
}

#[cfg(target_os = "macos")]
#[test]
fn the_profiles_of_a_mac_are_all_kept() {
    let mut seen = 0;
    for e in std::fs::read_dir("/System/Library/ColorSync/Profiles").unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "icc")) {
        let b = std::fs::read(e.path()).unwrap();
        // Those of screens and printers. The other two only stand for Lab and XYZ themselves.
        if !matches!(b.get(12..16), Some(b"mntr" | b"prtr")) { continue }
        let new = profile::plain(&b).unwrap_or_else(|| panic!("{:?}", e.file_name()));
        assert!(new.len() < b.len() + 1000 && profile::plain(&new).unwrap() == new, "{:?}", e.file_name());
        seen += 1;
    }
    assert!(seen >= 5, "{seen}");
}

#[test]
fn what_a_file_is_does_not_depend_on_its_name() {
    let d = tempfile::tempdir().unwrap();
    for (name, b) in [("a.jfif", told_jpeg(1)), ("a.apng", told_png(1))] {
        let p = d.path().join(name);
        std::fs::write(&p, b).unwrap();
        let r = check(&p).unwrap();
        assert!(!r.can_clean && !r.complete && r.found.contains_key(&Carries::Serial), "{name}: {r:?}");
    }
    // Which colour is clear takes six bytes in a picture like this one.
    let plain = png();
    let b = [&plain[..33], &chunk(b"tRNS", &[b"SECRET".as_slice(); 40].concat()), &plain[33..]].concat();
    assert!(found(&b).contains_key(&Carries::Other) && clean_png(&b).unwrap_err().contains("unusual"));
    // A height that comes later, in a part that wouldn't be kept.
    let mut b = jpeg();
    let at = b.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    b[at + 5..at + 7].fill(0);
    assert!(clean_jpeg(&b).is_err());
}

/// Not every app shows them, so whoever shares one should know that they are there.
#[test]
fn frames_that_move_are_told() {
    let plain = png();
    let end = plain.len() - 12;
    let frame = |n: u8| chunk(b"fcTL", &[&[0, 0, 0, n, 0, 0, 0, 48, 0, 0, 0, 32][..], &[0; 14]].concat());
    let b = [&plain[..33], &chunk(b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0]), &frame(0), &plain[33..end], &frame(1), &chunk(b"fdAT", &[0, 0, 0, 2, 9, 9]), &plain[end..]].concat();
    assert_eq!(found(&b)[&Carries::Behind], ["2 frames that move. Some apps show only the first"]);
    assert_eq!(found(&clean_png(&b).unwrap()), found(&b), "the copy still moves, and that is said again");
}

/// 5,000 fields that each claim to be the whole block. Read out, they would take 300 MB.
#[test]
fn a_block_that_would_fill_the_memory_is_not_read() {
    let len = 60_000u32;
    let mut b = vec![0; len as usize];
    b[..10].copy_from_slice(&[b'I', b'I', 42, 0, 8, 0, 0, 0, 0x86, 0x13]);
    for i in 0..4998 {
        let row = [&(0x9000 + i as u16).to_le_bytes()[..], &7u16.to_le_bytes(), &len.to_le_bytes(), &0u32.to_le_bytes()].concat();
        b[10 + i * 12..22 + i * 12].copy_from_slice(&row);
    }
    assert!(!turn::is_modest(&b) && turn::is_modest(&exif_of_a_camera(6)) && read_exif(&b).is_none());
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("a.jpg");
    std::fs::write(&p, [&jpeg()[..2], &segment(0xE1, &[b"Exif\0\0", &b[..]].concat()), &jpeg()[2..]].concat()).unwrap();
    assert!(check(&p).unwrap().found.contains_key(&Carries::Other));
    assert!(crate::meta::turn::turn(&p, true).is_err());
    // Nor does looking at the file's details read it, whatever kind it is.
    use crate::facts::{held, raw_exif, read};
    assert!(raw_exif(b.clone()).is_none() && read(&p).camera.is_empty());
    let camera = exif_of_a_camera(6);
    for (name, whole) in [("a.webp", held::tests::webp_with as fn(&[u8]) -> Vec<u8>), ("a.heic", |b| held::tests::heif_with(b, false)), ("a.avif", |b| held::tests::heif_with(b, true)), ("a.tif", <[u8]>::to_vec)] {
        let p = d.path().join(name);
        std::fs::write(&p, whole(&b)).unwrap();
        assert!(read(&p).camera.is_empty(), "{name}");
        std::fs::write(&p, whole(&camera)).unwrap();
        assert!(read(&p).spot.is_some() && check(&p).unwrap().found.contains_key(&Carries::Place), "{name}");
    }
    let small = [&[0xFF, 0xD8][..], &[0xFF, 0xE5, 0, 2].repeat(MOST_PARTS + 2), &[0xFF, 0xD9]].concat();
    assert!(jpeg_parts(&small).is_err());
}

#[test]
fn a_preview_in_the_header_goes_too() {
    let plain = jpeg();
    let small = segment(0xE0, &[JFIF, &[1, 2, 0, 0, 1, 0, 1, 1, 1], &[9, 9, 9]].concat());
    let rest = if plain[3] == 0xE0 { &plain[4 + u16::from_be_bytes([plain[4], plain[5]]) as usize..] } else { &plain[2..] };
    let b = [&plain[..2], &small, rest].concat();
    let mut f = Found::new();
    for p in jpeg_parts(&b).unwrap() { jpeg_part(&b, &p, &mut f) }
    assert_eq!(f.keys().collect::<Vec<_>>(), [&Carries::Preview]);
    let new = clean_jpeg(&b).unwrap();
    assert_eq!(new.len(), b.len() - 3);
    assert_eq!(seen(&new), seen(&b));
}

#[test]
fn what_can_not_be_cleaned_says_so_and_makes_no_copy() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let raw = d.path().join("a.nef");
    std::fs::write(&raw, exif_of_a_camera(1)).unwrap();
    let r = check(&raw).unwrap();
    assert!(!r.can_clean && !r.complete && r.found.contains_key(&Carries::Place) && r.found.contains_key(&Carries::Serial), "{r:?}");
    for (name, b) in [("b.psd", b"8BPS".to_vec()), ("c.mp4", b"film".to_vec()), ("fake.jpg", png()), ("cut.jpg", told_jpeg(1)[..900].to_vec()), ("cut.png", told_png(1)[..500].to_vec())] {
        std::fs::write(d.path().join(name), b).unwrap();
        assert!(save_clean(&d.path().join(name), &out).is_err(), "{name}");
    }
    assert!(save_clean(&raw, &out).is_err());
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
}

#[test]
fn damage_anywhere_is_no_crash() {
    for b in [told_jpeg(6), told_png(6)] {
        for cut in (0..b.len()).step_by(7) {
            let mut bad = b.clone();
            bad[cut] ^= 0xA5;
            for x in [&b[..cut], &bad[..]] {
                let mut f = Found::new();
                let _ = (in_jpeg(x, &mut f), in_png(x, &mut f));
                let _ = (clean_jpeg(x), clean_png(x));
            }
        }
    }
}

/// The kind of a tag alone, without the rest that a real one has.
#[test]
fn a_profile_with_a_tag_cut_short_is_refused() {
    for kind in [b"mAB ", b"mBA ", b"mpet", b"XYZ ", b"curv", b"para", b"mft1", b"mft2"] {
        for len in 0..8 {
            let mut b = vec![0; 128];
            b[8] = 2;
            b[12..24].copy_from_slice(b"mntrRGB XYZ ");
            b[36..40].copy_from_slice(b"acsp");
            b.extend([1u32.to_be_bytes(), *b"A2B0", 144u32.to_be_bytes(), (len as u32).to_be_bytes()].concat());
            b.extend([&kind[..], &[0; 4]].concat().iter().take(len));
            assert!(profile::plain(&b).is_none(), "{kind:?} {len}");
        }
    }
}
