//! Tools > Check before sharing.
use super::*;

const PACKET: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:exif="http://ns.adobe.com/exif/1.0/" xmlns:aux="http://ns.adobe.com/exif/1.0/aux/" exif:GPSLatitude="41,53.4N" exif:GPSLongitude="12,29.5E" aux:SerialNumber="SN-777"/></rdf:RDF></x:xmpmeta>"#;
/// A PNG with a place and a serial number in it.
fn telling(p: &Path) {
    picture(p);
    let b = fs::read(p).unwrap();
    let body = [b"XML:com.adobe.xmp\0\0\0\0\0", PACKET.as_bytes()].concat();
    // The checksum that the PNG specification describes.
    let crc = !b"iTXt".iter().chain(&body).fold(!0u32, |c, x| (0..8).fold(c ^ *x as u32, |c, _| if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }));
    fs::write(p, [&b[..33], &(body.len() as u32).to_be_bytes(), b"iTXt", &body, &crc.to_be_bytes(), &b[33..]].concat()).unwrap();
}
#[test]
fn the_buttons_stay_in_the_smallest_window() {
    let home = scratch();
    let d = home.join("in");
    fs::create_dir(&d).unwrap();
    telling(&d.join("a.png"));
    for n in 0..20 { fs::write(d.join(format!("{n}.nef")), "raw").unwrap(); fs::write(d.join(format!("{n}.jpg")), "no photo").unwrap() }
    let s = Screen::new(vec2(820.0, 520.0));
    let mut b = open(&s.ctx, &d, &home);
    // The damaged ones have no tags to wait for.
    until(&mut b, "tags", |b| b.tagger.pending == 0);
    b.act(Act::SelectAll);
    b.act(Act::Ask(Dialog::Sharing));
    until(&mut b, "it looked", |b| !b.sharing.is_busy());
    let t = s.rest(&mut b);
    let close = t.iter().find(|t| t.text == "Close").unwrap().at;
    assert!(close.min.y > 0.0 && close.max.y < 520.0, "{close:?}");
}

fn shows(t: &[Text], what: &str) -> bool { t.iter().any(|t| t.text.contains(what)) }

#[test]
fn it_says_what_photos_tell_and_saves_copies_that_do_not() {
    let home = scratch();
    let d = home.join("in");
    fs::create_dir(&d).unwrap();
    telling(&d.join("a.png"));
    picture(&d.join("b.png"));
    fs::write(d.join("c.nef"), "raw").unwrap();
    let was = fs::read(d.join("a.png")).unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle_files(&mut b);
    assert!(!Command::Sharing.enabled(&b), "nothing is selected");
    b.act(Act::SelectAll);
    b.act(Act::Ask(Dialog::Sharing));
    until(&mut b, "it looked", |b| !b.sharing.is_busy());
    let t = s.rest(&mut b);
    for what in ["Where it was taken", "Serial numbers", "in 1 of 3", "SN-777", "c.nef", "only JPEG and PNG", "street sign"] { assert!(shows(&t, what), "{what}: {:?}", t.iter().map(|t| &t.text).collect::<Vec<_>>()) }
    assert!(!shows(&t, "53.4"), "the place itself is not written out");
    s.click_text(&mut b, "Save 2 clean copies");
    until(&mut b, "they are saved", |b| !b.sharing.is_busy());
    assert!(shows(&s.rest(&mut b), "nothing was left in it"));
    let out = d.join(crate::share::FOLDER);
    let mut made: Vec<_> = fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    made.sort();
    assert_eq!(made, ["a.png", "b.png"], "none of the RAW photo");
    assert!(!fs::read(out.join("a.png")).unwrap().windows(6).any(|w| w == b"SN-777"));
    assert_eq!(fs::read(d.join("a.png")).unwrap(), was);
    s.click_text(&mut b, "Show the copies");
    settle_files(&mut b);
    assert_eq!((names(&b), b.forms.dialog), (vec!["a.png", "b.png"], Dialog::None));
}
