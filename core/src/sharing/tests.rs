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
    let profile = segment(0xE2, &[ICC, &[1, 1], b"a wide profile"].concat());
    let adobe = segment(0xEE, b"Adobe\0\x64\0\0\0\0\x01");
    let b = [&plain[..2], &profile, &adobe, &plain[2..]].concat();
    let new = clean_jpeg(&b).unwrap();
    assert_eq!(new.len(), b.len(), "nothing but needed parts");
    let plain = png();
    let b = [&plain[..33], &chunk(b"gAMA", &45455u32.to_be_bytes()), &plain[33..]].concat();
    assert_eq!(clean_png(&b).unwrap(), b);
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
                for p in jpeg_parts(x).unwrap_or_default() { jpeg_part(x, &p, &mut f) }
                for p in png_parts(x).unwrap_or_default() { png_part(x, &p, &mut f) }
                let _ = (clean_jpeg(x), clean_png(x));
            }
        }
    }
}
