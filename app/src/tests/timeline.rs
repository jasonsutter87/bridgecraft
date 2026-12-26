//! The Timeline view, on made-up photos.
use super::*;
use egui::{Key, KeyboardShortcut, Modifiers};

/// A small photo that says when it was taken.
fn photo_of(p: &Path, taken: &str, wide: u32, high: u32) {
    let mut jpeg = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(wide, high, image::Rgb([200, 90, 60])).write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
    let jpeg = jpeg.into_inner();
    // One directory that leads to another, with one text: DateTimeOriginal.
    let entry = |tag: u16, kind: u16, n: u32, v: u32| [&tag.to_be_bytes()[..], &kind.to_be_bytes(), &n.to_be_bytes(), &v.to_be_bytes()].concat();
    let exif = [b"Exif\0\0MM\0*\0\0\0\x08\0\x01".to_vec(), entry(0x8769, 4, 1, 26), vec![0; 4], vec![0, 1], entry(0x9003, 2, 20, 44), vec![0; 4], taken.as_bytes().to_vec(), vec![0]].concat();
    fs::write(p, [&jpeg[..2], &[0xFF, 0xE1], &(exif.len() as u16 + 2).to_be_bytes(), &exif, &jpeg[2..]].concat()).unwrap();
}

fn desk(photos: &[(&str, &str)]) -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    for (n, t) in photos { photo_of(&d.join(n), t, 24, 16) }
    fs::write(d.join("notes.txt"), "no photo").unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    until(&mut b, "every header read", |b| b.files.facts.len() == b.files.entries.len());
    b.act(Act::View(View::Timeline));
    (d, home, s, b)
}
const fn plain(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::NONE, k) }
const FOUR: [(&str, &str); 4] = [("a.jpg", "2023:08:01 10:00:00"), ("b.jpg", "2025:06:14 09:00:00"), ("c.jpg", "2025:06:14 08:00:00"), ("d.jpg", "2024:01:31 23:59:59")];

#[test]
fn photos_are_by_the_day_they_were_taken() {
    let (_d, _home, s, mut b) = desk(&FOUR);
    assert_eq!(names(&b), ["b.jpg", "c.jpg", "d.jpg", "a.jpg"]);
    let t = s.rest(&mut b);
    let y = |what: &str| t.iter().find(|t| t.text == what).unwrap_or_else(|| panic!("{what} is missing")).at.min.y;
    assert!(y("Saturday, 14 June 2025") < y("Wednesday, 31 January 2024") && y("Wednesday, 31 January 2024") < y("Tuesday, 1 August 2023"));
    assert!(b.status_text().contains("4 items, 1 not on the timeline") && !b.status_text().contains("filters"), "{}", b.status_text());
    // A heading selects its day.
    s.click_text(&mut b, "Saturday, 14 June 2025");
    assert_eq!(picked(&b), ["b.jpg", "c.jpg"]);
    // Down goes to the picture below, and right to the next one, also in review.
    b.act(Act::Pick(0));
    s.press(&mut b, plain(Key::ArrowDown));
    assert_eq!(picked(&b), ["d.jpg"]);
    s.press(&mut b, plain(Key::ArrowUp));
    b.act(Act::Review(true));
    s.press(&mut b, plain(Key::ArrowRight));
    assert_eq!(picked(&b), ["c.jpg"]);
    b.act(Act::Review(false));
    b.act(Act::OldestFirst(true));
    assert_eq!((names(&b), picked(&b)), (vec!["a.jpg", "d.jpg", "c.jpg", "b.jpg"], vec!["c.jpg"]));
    // The other views are as they were.
    b.act(Act::View(View::Thumbnails));
    assert_eq!(names(&b), ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "notes.txt"]);
}

#[test]
fn a_click_beside_the_photos_jumps_to_that_time() {
    let photos: Vec<(String, String)> = (0..240).map(|n| (format!("{n:03}.jpg"), format!("{}:{:02}:15 12:00:00", 2025 - n / 24, 12 - (n % 24) / 2))).collect();
    let (_d, _home, s, mut b) = desk(&photos.iter().map(|(a, t)| (a.as_str(), t.as_str())).collect::<Vec<_>>());
    let t = s.rest(&mut b);
    let shown = |t: &[Text], what: &str| t.iter().any(|t| t.text.ends_with(what) && t.text.contains(','));
    assert!(shown(&t, "December 2025") && !shown(&t, "2020"));
    let year = t.iter().find(|t| t.text == "2020").expect("the years are listed").at.center();
    s.click(&mut b, year);
    let t = s.rest(&mut b);
    assert!(shown(&t, "2020") && !shown(&t, "2025"), "{:?}", t.iter().map(|t| &t.text).filter(|t| t.contains(',')).collect::<Vec<_>>());
    // A step from there with the keys keeps what is selected in sight.
    b.act(Act::Pick(239));
    b.look.reveal = true;
    assert!(shown(&s.rest(&mut b), "January 2016"));
}

#[test]
fn it_says_why_it_is_empty() {
    let (_d, _home, s, mut b) = desk(&[]);
    assert!(s.rest(&mut b).iter().any(|t| t.text == "No photos or videos here. 1 item in the other views"));
}
