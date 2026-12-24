use bridgecraft_core::facts::{self, named, Facts};
use bridgecraft_core::filter::{Facet, Filter};
use bridgecraft_core::{bin, entry, handoff, meta, rename, xmp::{self, Change, Tags}};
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
    let names: Vec<_> = handoff::find_mac(std::slice::from_ref(&d)).into_iter().map(|a| a.name).collect();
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
    let names: Vec<_> = handoff::find_windows(std::slice::from_ref(&d)).into_iter().map(|a| a.name).collect();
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
    assert!(entry::moment(e.modified.unwrap()).unwrap().contains(", ") && entry::moment(std::time::UNIX_EPOCH).unwrap().starts_with("19"));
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
    let facts = HashMap::from([(d.join("a.png"), Facts { size: Some([400, 600]), credits: vec![("Copyright", "Ann".into())], ..Default::default() })]);
    let shown = |f: &Filter| entries.iter().filter(|e| f.allows(e, tags.get(&e.path).unwrap_or(&Tags::default()), facts.get(&e.path).unwrap_or(&Facts::default()))).map(|e| e.name.clone()).collect::<Vec<_>>();
    let text = |v: &[(&str, usize)]| v.iter().map(|(a, n)| (a.to_string(), *n)).collect::<Vec<_>>();

    let mut f = Filter::default();
    let counts = f.count(&entries, &tags, &facts);
    assert_eq!(counts[&Facet::Label], text(&[("", 1), ("Red", 2)]), "folders have no label");
    assert_eq!(counts[&Facet::Rating], text(&[("4", 1), ("0", 1), ("-1", 1)]));
    assert_eq!(counts[&Facet::Type], text(&[("Folder", 1), ("PNG image", 2), ("Word document", 1)]));
    assert_eq!(counts[&Facet::Modified].iter().map(|c| c.1).sum::<usize>(), 4);

    assert_eq!(counts[&Facet::Orientation], text(&[("Portrait", 1)]));
    assert_eq!((&counts[&Facet::Aspect], &counts[&Facet::Copyright]), (&text(&[("3:2", 1)]), &text(&[("Ann", 1)])));
    f.toggle(Facet::Aspect, "3:2");
    assert_eq!(shown(&f), ["a.png"]);
    f.toggle(Facet::Aspect, "3:2");
    for k in ["sea", "land"] { f.toggle(Facet::Keyword, k) }
    assert_eq!(shown(&f), ["a.png", "c.docx"]);
    f.all_keywords = true;
    assert!(shown(&f).is_empty(), "no file has both keywords");
    f.toggle(Facet::Keyword, "land");
    assert_eq!(shown(&f), ["a.png"]);
    f.toggle(Facet::Keyword, "sea");

    f.toggle(Facet::Label, "Red");
    assert_eq!(shown(&f), ["a.png", "c.docx"]);
    f.toggle(Facet::Type, "PNG image");
    assert_eq!(shown(&f), ["a.png"], "groups narrow each other");
    f.toggle(Facet::Label, "");
    assert_eq!(shown(&f), ["a.png", "b.png"], "values in one group add up");
    f.toggle(Facet::Keyword, "gone");
    assert!(shown(&f).is_empty() && f.count(&entries, &tags, &facts)[&Facet::Keyword].contains(&("gone".into(), 0)));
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
    assert_eq!(bin::own_sidecar(&a, std::slice::from_ref(&a)), None);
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

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let body = [kind, data].concat();
    [&(data.len() as u32).to_be_bytes()[..], &body, &crc32fast::hash(&body).to_be_bytes()].concat()
}
/// A real one-pixel PNG, with a few extra chunks around the pixels.
fn png(before: &[u8], after: &[u8]) -> Vec<u8> {
    let pixels = [0x78, 0x9C, 0x63, 0x60, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01];
    [b"\x89PNG\r\n\x1a\n", &chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0])[..], &chunk(b"tEXt", b"Title\0Sea"),
        before, &chunk(b"IDAT", &pixels), after, &chunk(b"IEND", b"")].concat()
}
fn xmp_chunk(text: &str) -> Vec<u8> { chunk(b"iTXt", &[b"XML:com.adobe.xmp\0\0\0\0\0", text.as_bytes()].concat()) }
fn count(b: &[u8], what: &[u8]) -> usize { b.windows(what.len()).filter(|w| *w == what).count() }
fn rate(n: i8) -> Change { Change { rating: Some(n), ..Default::default() } }

#[test]
fn png_tags_go_inside_and_other_chunks_stay() {
    let d = dir("png");
    let p = d.join("a.png");
    // The XMP packet of another app, once before the pixels and once after them.
    let theirs = xmp_chunk(r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><r:Description xmlns:z="urn:z" z:Exposure="+0.35"/></r:RDF>"#);
    for (before, after) in [(vec![], vec![]), (theirs.clone(), vec![]), (vec![], theirs.clone())] {
        fs::write(&p, png(&before, &after)).unwrap();
        meta::write(&p, &rate(3)).unwrap();
        meta::write(&p, &Change { keywords: Some(vec!["sea".into(), "été".into()]), ..Default::default() }).unwrap();
        let t = meta::read(&p).unwrap();
        assert_eq!((t.rating, t.keywords), (3, vec!["sea".to_string(), "été".into()]));

        let b = fs::read(&p).unwrap();
        assert_eq!(count(&b, b"XML:com.adobe.xmp"), 1, "one block, replaced");
        assert_eq!(count(&b, b"z:Exposure"), count(&[before, after].concat(), b"z:Exposure"), "their settings survive");
        // Take our chunk out again: it sits right after the header, and the rest is the plain file.
        const HEADER: usize = 33;
        let len = u32::from_be_bytes(b[HEADER..HEADER + 4].try_into().unwrap()) as usize;
        let ours = &b[HEADER..HEADER + 12 + len];
        assert_eq!(ours, chunk(b"iTXt", &ours[8..8 + len]), "length and CRC are right");
        assert_eq!([&b[..HEADER], &b[HEADER + 12 + len..]].concat(), png(&[], &[]));
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "no sidecar or temp file left");
    }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn damaged_pngs_are_left_alone() {
    let d = dir("badpng");
    let p = d.join("a.png");
    let good = png(&[], &[]);
    let mut flipped = good.clone();
    let at = good.windows(4).position(|w| w == b"IDAT").unwrap() + 6;
    flipped[at] ^= 1;
    let mut long = good.clone();
    long[33] = 0x7F; // a chunk that claims to be 2 GB
    let headless = [&good[..8], &good[33..]].concat();
    let zipped = png(&chunk(b"iTXt", b"XML:com.adobe.xmp\0\x01\0\0\0xx"), &[]);
    let twice = png(&xmp_chunk("<a/>"), &xmp_chunk("<a/>"));
    let unreadable = png(&xmp_chunk("<oops"), &[]);
    for bad in [b"not a png".to_vec(), vec![], good[..good.len() - 12].to_vec(), good[..60].to_vec(), flipped, long, headless, zipped, twice, unreadable] {
        fs::write(&p, &bad).unwrap();
        assert!(meta::write(&p, &rate(3)).is_err(), "{} bytes", bad.len());
        assert_eq!(fs::read(&p).unwrap(), bad);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
    }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn older_png_sidecars_are_read_then_moved_inside() {
    let d = dir("oldpng");
    let (p, side) = (d.join("a.png"), d.join("a.png.xmp"));
    let label = |l: &str| Change { label: Some(l.into()), ..Default::default() };
    let tags = Change { rating: Some(4), label: Some("Red".into()), keywords: Some(vec!["sea".into()]) };
    let ours = xmp::edit(xmp::EMPTY, &tags).unwrap();

    // Only our sidecar: everything moves in, and the empty sidecar goes.
    fs::write(&p, png(&[], &[])).unwrap();
    fs::write(&side, &ours).unwrap();
    assert_eq!(meta::read(&p).unwrap().rating, 4);
    meta::write(&p, &label("Blue")).unwrap();
    let t = meta::read(&p).unwrap();
    assert_eq!((t.rating, t.label.as_str(), t.keywords), (4, "Blue", vec!["sea".to_string()]));
    assert!(!side.exists());

    // Tags in both places: the sidecar's are the ones BridgeCraft was showing.
    // Its other settings are not ours to move or remove.
    fs::write(&p, png(&xmp_chunk(&xmp::edit(xmp::EMPTY, &rate(1)).unwrap()), &[])).unwrap();
    fs::write(&side, ours.replace("rdf:about=\"\"", "rdf:about=\"\" xmlns:z=\"urn:z\" z:Exposure=\"1\"")).unwrap();
    assert_eq!(meta::read(&p).unwrap().rating, 4);
    meta::write(&p, &label("")).unwrap();
    let t = meta::read(&p).unwrap();
    assert_eq!((t.rating, t.label.as_str(), t.keywords), (4, "", vec!["sea".to_string()]));
    let left = fs::read_to_string(&side).unwrap();
    assert!(left.contains("z:Exposure") && xmp::present(&left).unwrap() == Change::default());
    meta::write(&p, &rate(0)).unwrap();
    assert_eq!(meta::read(&p).unwrap().rating, 0, "an old rating doesn't come back");

    // A sidecar we can't read stops the save before the picture is touched.
    let before = fs::read(&p).unwrap();
    fs::write(&side, "<oops").unwrap();
    assert!(meta::write(&p, &rate(2)).is_err());
    assert!(fs::read(&p).unwrap() == before && fs::read_to_string(&side).unwrap() == "<oops");
    fs::remove_dir_all(d).unwrap();
}

#[test]
#[cfg(any(windows, target_os = "macos"))]
fn tagging_keeps_the_created_date() {
    let d = dir("born");
    let p = d.join("a.png");
    fs::write(&p, png(&[], &[])).unwrap();
    let born = fs::metadata(&p).unwrap().created().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    meta::write(&p, &rate(3)).unwrap();
    let now = fs::metadata(&p).unwrap().created().unwrap();
    assert!(now.duration_since(born).unwrap_or_default().as_millis() < 5);
    fs::remove_dir_all(d).unwrap();
}

/// A little-endian TIFF directory with one entry for each field, as Exif uses.
/// Long values go after the entries. `sub` becomes the Exif directory.
fn exif(main: &[(u16, u16, Vec<u8>)], sub: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
    fn directory(at: usize, fields: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let (mut list, mut rest) = ((fields.len() as u16).to_le_bytes().to_vec(), vec![]);
        let after = at + 2 + fields.len() * 12 + 4;
        for (tag, kind, data) in fields {
            let each = match kind { 2 => 1, 3 => 2, 4 => 4, _ => 8 };
            list.extend([&tag.to_le_bytes()[..], &kind.to_le_bytes(), &((data.len() / each) as u32).to_le_bytes()].concat());
            if data.len() <= 4 { list.extend(data.iter().copied().chain([0; 4]).take(4)) }
            else { list.extend(((after + rest.len()) as u32).to_le_bytes()); rest.extend(data) }
        }
        [list, vec![0; 4], rest].concat()
    }
    let mut main = main.to_vec();
    main.push((0x8769, 4, vec![0; 4]));
    let at = 8 + directory(8, &main).len();
    main.last_mut().unwrap().2 = (at as u32).to_le_bytes().to_vec();
    [b"II*\0\x08\0\0\0".to_vec(), directory(8, &main), directory(at, sub)].concat()
}
fn ratio(a: i32, b: i32) -> Vec<u8> { [a.to_le_bytes(), b.to_le_bytes()].concat() }
fn segment(marker: u8, body: &[u8]) -> Vec<u8> { [&[0xFF, marker][..], &(body.len() as u16 + 2).to_be_bytes(), body].concat() }

#[test]
fn facts_from_a_camera_jpeg() {
    let d = dir("facts");
    let p = d.join("a.jpg");
    let e = exif(&[(0x010F, 2, b"Acme\0".to_vec()), (0x0110, 2, b"One\0".to_vec()), (0x0112, 3, vec![6, 0]), (0x8298, 2, b"Ann\0".to_vec())],
        &[(0x829A, 5, ratio(10, 2000)), (0x829D, 5, ratio(28, 10)), (0x8827, 3, vec![200, 0]), (0x9003, 2, b"2026:12:18 09:29:42\0".to_vec()),
            (0x9204, 10, ratio(-1, 3)), (0x920A, 5, ratio(0, 0))]);
    let frame = [8, 0x0F, 0xA0, 0x17, 0x70, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]; // 6000 x 4000, 3 channels
    fs::write(&p, [&[0xFF, 0xD8][..], &segment(0xE0, b"JFIF\0\x01\x02\x01\x01\x2c\x01\x2c\0\0"), &segment(0xE1, &[b"Exif\0\0", &e[..]].concat()),
        &segment(0xC0, &frame), &[0xFF, 0xDA, 0, 2, 1, 2, 3, 0xFF, 0xD9]].concat()).unwrap();
    let f = facts::read(&p);
    assert_eq!((f.size, f.bits, f.mode, f.dpi), (Some([4000, 6000]), Some(8), Some("RGB"), Some([300.0, 300.0])), "turned upright");
    assert_eq!(f.taken.as_deref(), Some("2026-12-18 09:29:42"));
    let say = |n| named(&f.camera, n);
    assert_eq!([say("Camera"), say("Aperture"), say("Shutter"), say("ISO"), say("Exposure bias")], [Some("Acme One"), Some("f/2.8"), Some("1/200 s"), Some("200"), Some("-0.3 EV")]);
    assert_eq!((say("Focal length"), say("Lens"), f.profile.as_ref()), (None, None, None), "unknown stays unknown");
    assert_eq!(named(&f.credits, "Copyright"), Some("Ann"));
    // Tagging the file must not lose any of it.
    meta::write(&p, &rate(3)).unwrap();
    assert_eq!(facts::read(&p), f);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn facts_from_png_and_photoshop_headers() {
    let d = dir("facts2");
    let p = d.join("a.png");
    let dots = [&2835u32.to_be_bytes()[..], &2835u32.to_be_bytes(), &[1]].concat();
    let credit = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><r:Description xmlns:dc="http://purl.org/dc/elements/1.1/" dc:rights="Bo"/></r:RDF>"#;
    fs::write(&p, png(&[chunk(b"pHYs", &dots), chunk(b"sRGB", &[0]), xmp_chunk(credit)].concat(), &[])).unwrap();
    let f = facts::read(&p);
    assert_eq!((f.size, f.bits, f.mode, f.profile.as_deref()), (Some([1, 1]), Some(8), Some("Grayscale"), Some("sRGB")));
    assert_eq!(f.dpi.unwrap()[0].round(), 72.0);
    assert_eq!(f.credits, [("Copyright", "Bo".to_string())]);

    let p = d.join("a.psd");
    let header = b"8BPS\0\x01\0\0\0\0\0\0\0\x04\0\0\x01\0\0\0\x02\0\0\x10\0\x04";
    // An unknown block with an odd length first, then 240 pixels per inch.
    let blocks = [&b"8BIM\x04\x00\x02ab\0\0\0\0\x01z\0"[..], b"8BIM\x03\xED\0\0\0\0\0\x10\0\xF0\0\0\0\x01\0\x01\0\xF0\0\0\0\x01\0\x01"].concat();
    fs::write(&p, [&header[..], &[0; 4], &(blocks.len() as u32).to_be_bytes(), &blocks].concat()).unwrap();
    let f = facts::read(&p);
    assert_eq!((f.size, f.bits, f.mode, f.dpi), (Some([512, 256]), Some(16), Some("CMYK"), Some([240.0, 240.0])));

    // Broken and empty files say nothing, and never stop the reader.
    for n in ["x.jpg", "x.png", "x.psd", "x.tif", "x.cr2", "x.heic", "x.txt"] {
        for b in [&b""[..], b"\xFF\xD8\xFF\xE1\xFF\xFF", b"\x89PNG\r\n\x1a\n\xFF\xFF\xFF\xFFIHDR", b"II*\0\xFF\xFF\xFF\xFF"] {
            fs::write(d.join(n), b).unwrap();
            assert_eq!(facts::read(&d.join(n)), Facts::default(), "{n}");
        }
    }
    fs::remove_dir_all(d).unwrap();
}
