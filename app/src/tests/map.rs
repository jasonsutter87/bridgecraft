//! The Map view. All photos and places are made up.
use super::*;
use bridgecraft_core::entry::{Entry, SortBy};
use bridgecraft_core::{facts::Facts, geo::Spot};
use egui::{Key, KeyboardShortcut, Modifiers};

/// A small photo that says it was taken here.
pub fn photo_at(p: &Path, lat: f64, lon: f64) {
    let mut jpeg = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(12, 8, image::Rgb([200, 90, 60])).write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
    let jpeg = jpeg.into_inner();
    let side = |v: f64, plus, minus| format!("{:.7}{}", v.abs(), if v < 0.0 { minus } else { plus });
    let xmp = format!("http://ns.adobe.com/xap/1.0/\0<r:RDF xmlns:r=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><r:Description xmlns:e=\"http://ns.adobe.com/exif/1.0/\" e:GPSLatitude=\"{}\" e:GPSLongitude=\"{}\"/></r:RDF>", side(lat, 'N', 'S'), side(lon, 'E', 'W'));
    fs::write(p, [&jpeg[..2], &[0xFF, 0xE1], &(xmp.len() as u16 + 2).to_be_bytes(), xmp.as_bytes(), &jpeg[2..]].concat()).unwrap();
}

struct Desk { d: Scratch, _home: Scratch, s: Screen, b: Bridge }

/// Two photos close together, one far away, two at one other place, and one that doesn't say.
fn desk(size: egui::Vec2) -> Desk {
    let (d, home) = (scratch(), scratch());
    for (n, lat, lon) in [("a.jpg", 20.0, 30.0), ("b.jpg", 20.4, 30.4), ("c.jpg", -30.0, -60.0), ("x.jpg", 40.0, 100.0), ("y.jpg", 40.0, 100.0)] { photo_at(&d.join(n), lat, lon) }
    picture(&d.join("none.jpg"));
    fs::write(d.join("notes.txt"), "not a photo").unwrap();
    open_map(d, home, size)
}
fn open_map(d: Scratch, home: Scratch, size: egui::Vec2) -> Desk {
    let s = Screen::new(size);
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    until(&mut b, "every header read", |b| b.files.facts.len() == b.files.entries.len());
    b.act(Act::View(View::Map));
    s.rest(&mut b);
    Desk { d, _home: home, s, b }
}

const fn plain(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::NONE, k) }

impl Desk {
    fn text(&mut self) -> Vec<Text> { self.s.rest(&mut self.b) }
    fn says(&mut self, what: &str) -> bool { self.text().iter().any(|t| t.text.contains(what)) }
    /// How many photos each hotspot in view says it has, and the middle of each. Those with one say nothing.
    fn counts(&mut self) -> Vec<(String, egui::Pos2)> {
        let mut all: Vec<_> = self.text().into_iter().filter(|t| t.clip.contains_rect(t.at) && t.clip.height() > 100.0 && t.text.parse::<usize>().is_ok()).map(|t| (t.text, t.at.center() + vec2(-23.0, 25.0))).collect();
        all.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.x.total_cmp(&b.1.x)));
        all
    }
    fn numbers(&mut self) -> Vec<String> { self.counts().into_iter().map(|c| c.0).collect() }
}

#[test]
fn hotspots_join_split_and_select() {
    let mut k = desk(vec2(1360.0, 860.0));
    assert_eq!(k.numbers(), ["2", "2"]);
    assert!(k.says("Click a hotspot to see its photos here") && k.says("1 photo has no location"));
    let at = k.counts()[0].1;
    k.s.click(&mut k.b, at);
    assert_eq!(picked(&k.b), ["a.jpg", "b.jpg"]);
    assert_eq!(current(&k.b), "a.jpg");
    assert!(k.says("2 photos") && k.text().iter().filter(|t| t.text == "a.jpg").count() >= 2, "Preview and Metadata follow");
    // One photo of the strip, which stays as it is.
    let strip = k.b.map.strip.clone();
    let at = k.text().iter().find(|t| t.text.starts_with("2 photos")).unwrap().at.left_bottom() + vec2(120.0, 40.0);
    k.s.click(&mut k.b, at);
    assert_eq!((picked(&k.b), k.b.map.strip == strip), (vec!["b.jpg"], true));

    k.b.act(Act::MapTo(bridgecraft_core::map::flat(bridgecraft_core::geo::Spot { lat: 20.2, lon: 30.2 })));
    for _ in 0..5 { k.s.press(&mut k.b, keys_of(Command::MapIn)) }
    assert!(k.numbers().is_empty(), "split into single photos");
    for _ in 0..7 { k.s.press(&mut k.b, keys_of(Command::MapOut)) }
    assert!(k.numbers().contains(&"2".into()));
    k.s.press(&mut k.b, keys_of(Command::MapFit));
    assert_eq!(k.numbers(), ["2", "2"]);
}

#[test]
fn photos_of_one_place_can_be_reached_at_full_zoom() {
    let mut k = desk(vec2(1360.0, 860.0));
    k.b.act(Act::MapTo(bridgecraft_core::map::flat(bridgecraft_core::geo::Spot { lat: 40.0, lon: 100.0 })));
    k.b.act(Act::MapZoom(99.0));
    assert_eq!((k.b.map.sight.zoom, k.numbers()), (bridgecraft_core::map::MOST_ZOOM, vec!["2".into()]));
    let at = k.counts()[0].1;
    k.s.click(&mut k.b, at);
    assert_eq!(picked(&k.b), ["x.jpg", "y.jpg"]);
    let at = k.text().iter().find(|t| t.text.starts_with("2 photos")).unwrap().at.left_bottom() + vec2(120.0, 40.0);
    k.s.click(&mut k.b, at);
    assert_eq!(picked(&k.b), ["y.jpg"]);
}

#[test]
fn moving_the_map_never_changes_the_hotspots() {
    let mut k = desk(vec2(1360.0, 860.0));
    let before = k.counts();
    k.s.press(&mut k.b, plain(Key::ArrowRight));
    let after = k.counts();
    for (a, b) in before.iter().zip(&after) { assert!(a.0 == b.0 && (a.1.x - b.1.x - 90.0).abs() < 1.0 && (a.1.y - b.1.y).abs() < 1.0, "{a:?} {b:?}") }
    // Dragging does the same as the arrow keys.
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    let from = pos2(480.0, 520.0);
    for e in [vec![egui::Event::PointerMoved(from)], vec![button(from, true)], vec![egui::Event::PointerMoved(from + vec2(30.0, 0.0))], vec![egui::Event::PointerMoved(from + vec2(90.0, 0.0))], vec![button(from + vec2(90.0, 0.0), false)]] { k.s.frame(&mut k.b, e); }
    for (a, b) in before.iter().zip(&k.counts()) { assert!((a.1.x - b.1.x).abs() < 1.0, "{a:?} {b:?}") }
    assert!(k.b.files.selected.is_empty(), "moving isn't clicking");
}

#[test]
fn filters_and_sorting_apply_to_the_map() {
    let mut k = desk(vec2(1360.0, 860.0));
    let at = k.counts()[0].1;
    k.s.click(&mut k.b, at);
    k.b.act(Act::Sort(bridgecraft_core::entry::SortBy::Name, true));
    assert_eq!((k.numbers(), picked(&k.b)), (vec!["2".into(), "2".into()], vec!["b.jpg", "a.jpg"]));
    k.b.files.filter.text = "a.jpg".into();
    k.b.files.refilter();
    assert!(k.numbers().is_empty() && !k.says("no location") && k.says("1 photo"));
    k.b.files.filter.text = "nothing like it".into();
    k.b.files.refilter();
    assert!(k.says("No files match your filters"));
    k.b.files.filter.text = "none".into();
    k.b.files.refilter();
    assert!(k.says("This photo doesn't say where it was taken"));
}

#[test]
fn photos_without_a_location_are_counted_and_shown() {
    let mut k = desk(vec2(1360.0, 860.0));
    k.s.click_text(&mut k.b, "1 photo has no location");
    assert!(k.says("1 photo with no location"));
    let at = k.text().iter().find(|t| t.text == "1 photo with no location").unwrap().at.left_bottom() + vec2(30.0, 40.0);
    k.s.click(&mut k.b, at);
    assert_eq!(picked(&k.b), ["none.jpg"]);
    // Once it says where, it moves to the map.
    photo_at(&k.d.join("none.jpg"), 40.0, 100.0);
    until(&mut k.b, "its location", |b| b.files.facts.values().filter(|f| f.spot.is_some()).count() == 6);
    std::thread::sleep(Duration::from_millis(320));
    assert_eq!(k.numbers(), ["2", "3"]);
    assert!(!k.says("no location"));
}

#[test]
fn an_empty_map_says_why() {
    let (d, home) = (scratch(), scratch());
    for n in ["a.png", "b.png"] { picture(&d.join(n)) }
    let mut k = open_map(d, home, vec2(1360.0, 860.0));
    assert!(k.says("Nothing to put on the map") && k.says("These 2 photos don't say where they were taken") && k.says("2 photos have no location"));
    for n in ["a.png", "b.png"] { fs::remove_file(k.d.join(n)).unwrap() }
    fs::write(k.d.join("a.txt"), "words").unwrap();
    until(&mut k.b, "only a text", |b| names(b) == ["a.txt"]);
    assert!(k.says("No photos here"));
}

#[test]
fn the_map_works_from_the_keyboard() {
    let mut k = desk(vec2(1360.0, 860.0));
    let zoom = k.b.map.sight.zoom;
    k.s.press(&mut k.b, plain(Key::Equals));
    assert!((k.b.map.sight.zoom - zoom - 1.0).abs() < 1e-9);
    k.s.press(&mut k.b, keys_of(Command::MapFit));
    let mut tabs = 0;
    while k.b.map.focus.is_none() { k.s.press(&mut k.b, plain(Key::Tab)); k.text(); tabs += 1; assert!(tabs < 120, "no way to a hotspot") }
    k.s.press(&mut k.b, plain(Key::Enter));
    k.text();
    assert!(!picked(&k.b).is_empty() && k.b.message.is_empty(), "picks the hotspot and opens nothing");
    k.s.press(&mut k.b, keys_of(Command::MapIn));
    assert!(k.b.map.sight.zoom > zoom + 0.9, "though the hotspot has the keyboard");
    assert!(!k.b.review);
    // Typing stays typing.
    k.b.act(Act::Find);
    k.text();
    let zoom = k.b.map.sight.zoom;
    k.s.press(&mut k.b, keys_of(Command::MapIn));
    assert_eq!(k.b.map.sight.zoom, zoom);
}

#[test]
fn picking_changes_outlines_and_no_fill() {
    let mut k = desk(vec2(1360.0, 860.0));
    let map = |r: &Block| r.at.min.x > 205.0 && r.at.max.x < 975.0 && r.at.min.y > 100.0 && r.at.max.y < 690.0;
    // White is a picture, which may still be on its way.
    let fills = |all: &[Block]| all.iter().filter(|r| map(r) && r.fill.a() > 0 && r.fill != egui::Color32::WHITE).map(|r| r.fill).collect::<Vec<_>>();
    let golden = |all: &[Block]| all.iter().filter(|r| map(r) && r.edge == color::GOLD).count();
    let at = k.counts()[0].1;
    let plain = k.s.blocks(&mut k.b);
    k.s.click(&mut k.b, at);
    k.s.frame(&mut k.b, vec![egui::Event::PointerMoved(pos2(5.0, 5.0))]);
    let now = k.s.blocks(&mut k.b);
    assert_eq!((golden(&plain), golden(&now)), (0, 1));
    assert_eq!(fills(&plain), fills(&now));
}

#[test]
fn neighbours_across_the_date_line_share_a_hotspot() {
    let (d, home) = (scratch(), scratch());
    for (n, lon) in [("a.jpg", 179.95), ("b.jpg", -179.95), ("c.jpg", 170.0)] { photo_at(&d.join(n), 5.0, lon) }
    let mut k = open_map(d, home, vec2(1360.0, 860.0));
    assert_eq!(k.numbers(), ["2"]);
    assert!(k.b.map.sight.zoom > 5.0, "the short way around");
}

#[test]
fn the_map_fits_at_every_window_size() {
    for size in [vec2(820.0, 520.0), vec2(1360.0, 860.0), vec2(3440.0, 1400.0)] {
        let mut k = desk(size);
        assert_eq!(k.numbers(), ["2", "2"], "{size:?}");
        let at = k.counts()[0].1;
        k.s.click(&mut k.b, at);
        let t = k.text();
        for name in ["1 photo has no location", "Favorites", "Metadata", "Review"] {
            assert!(t.iter().any(|t| t.text == name && t.clip.expand(1.0).contains_rect(t.at) && t.at.max.x <= size.x && t.at.max.y <= size.y), "{name} at {size:?}");
        }
        assert!(t.iter().any(|t| t.text.contains(" km · ") || t.text.contains(" km\u{a0}")), "a scale at {size:?}");
        // Another folder starts again.
        k.b.act(Act::Up);
        assert_eq!(k.b.map.strip, crate::map::Strip::Empty);
    }
}

/// A folder that claims to hold this many photos, all over the world. None of them is on the disk.
fn made_up(b: &mut Bridge, d: &Path, count: usize) {
    let one = b.files.entries.iter().find(|e| e.kind.is_photo()).unwrap().clone();
    let all: Vec<_> = (0..count).map(|i| Entry { path: d.join(format!("{i}.jpg")), name: format!("{i}.jpg"), ..one.clone() }).collect();
    b.files.replace(all);
    for i in 0..count {
        let n = i as f64;
        let spot = Spot { lat: (n * 0.618_033_988_75).fract() * 160.0 - 80.0, lon: (n * 0.414_213_562_37).fract() * 360.0 - 180.0 };
        b.files.facts.insert(d.join(format!("{i}.jpg")), Facts { spot: Some(spot), ..Default::default() });
    }
    b.files.facts_version += 1;
}

#[test]
fn many_photos_are_grouped_beside_the_window() {
    const PHOTOS: usize = 4000;
    let (d, home, s) = (scratch(), scratch(), Screen::new(vec2(1360.0, 860.0)));
    photo_at(&d.join("a.jpg"), 1.0, 2.0);
    let mut b = open(&s.ctx, &d, &home);
    until(&mut b, "the header", |b| b.files.facts.len() == 1);
    made_up(&mut b, &d, PHOTOS);
    b.act(Act::View(View::Map));
    s.frame(&mut b, vec![]);
    assert!(b.map.grouping.is_busy() && b.map.largest().is_none() && b.map.photos() == PHOTOS, "the window didn't wait");
    let there = |b: &mut Bridge| { let start = Instant::now(); while b.map.largest().is_none() { s.frame(b, vec![]); assert!(start.elapsed() < WAIT); std::thread::sleep(Duration::from_millis(5)) } };
    there(&mut b);
    // Another order gives every photo another number, so what was known is of no use.
    b.act(Act::Sort(SortBy::Name, true));
    s.frame(&mut b, vec![]);
    assert!(b.map.largest().is_none());
    there(&mut b);
    b.act(b.map.largest().unwrap());
    assert!(!picked(&b).is_empty());
    // Few again: at once, whatever is still being grouped.
    b.act(Act::Sort(SortBy::Name, false));
    s.frame(&mut b, vec![]);
    b.files.filter.text = "77".into();
    b.files.refilter();
    s.frame(&mut b, vec![]);
    let few = b.map.largest();
    let Some(Act::PickPlace(few, ..)) = few else { panic!() };
    assert!(!few.is_empty() && few.iter().all(|&i| b.files.at(i).unwrap().name.contains("77")));
    let start = Instant::now();
    while b.map.grouping.is_busy() { s.frame(&mut b, vec![]); assert!(start.elapsed() < WAIT) }
    let Some(Act::PickPlace(still, ..)) = b.map.largest() else { panic!() };
    assert_eq!(still, few, "the late answer is about other photos");
}

/// The limits are many times what a slow computer needs, as in `large_folder`.
#[test]
#[ignore = "about time, so it only runs on its own: cargo test -- --ignored large_world"]
fn a_large_world_never_holds_up_the_window() {
    const PHOTOS: usize = 100_000;
    let (d, home, s) = (scratch(), scratch(), Screen::new(vec2(1360.0, 860.0)));
    photo_at(&d.join("a.jpg"), 1.0, 2.0);
    let mut b = open(&s.ctx, &d, &home);
    until(&mut b, "the header", |b| b.files.facts.len() == 1);
    made_up(&mut b, &d, PHOTOS);
    let (mut slowest, start) = (Duration::ZERO, Instant::now());
    let mut frame = |b: &mut Bridge| { let one = Instant::now(); s.frame(b, vec![]); slowest = slowest.max(one.elapsed()) };
    b.act(Act::View(View::Map));
    while b.map.largest().is_none() { frame(&mut b); assert!(start.elapsed() < Duration::from_secs(120)) }
    println!("{PHOTOS} photos all over the world are on the map after {:?}", start.elapsed());
    for _ in 0..8 { b.act(Act::MapZoom(1.0)); for _ in 0..5 { frame(&mut b) } }
    println!("the slowest frame took {slowest:?}");
    assert!(slowest < Duration::from_secs(3));
}

/// The limits are many times what a slow computer needs, as in `large_folder`.
#[test]
#[ignore = "about time, so it only runs on its own: cargo test -- --ignored large_map"]
fn a_large_map_stays_quick() {
    const PHOTOS: usize = 10_000;
    let (d, home) = (scratch(), scratch());
    for i in 0..PHOTOS {
        // Forty towns, spread evenly enough to need no random numbers.
        let (town, n) = ((i % 40) as f64, i as f64);
        photo_at(&d.join(format!("{i}.jpg")), (town * 37.0) % 110.0 - 50.0 + (n * 0.618).fract() * 0.4, (town * 83.0) % 350.0 - 175.0 + (n * 0.414).fract() * 0.4);
    }
    let s = Screen::new(vec2(1360.0, 860.0));
    let slowest = std::cell::Cell::new(Duration::ZERO);
    let frames = |b: &mut Bridge, what: &str, done: &dyn Fn(&Bridge) -> bool| {
        let (start, mut n) = (Instant::now(), 0u32);
        slowest.set(Duration::ZERO);
        while !done(b) || n < 20 { let one = Instant::now(); s.frame(b, vec![]); slowest.set(slowest.get().max(one.elapsed())); n += 1; assert!(start.elapsed() < Duration::from_secs(180), "{what}") }
        println!("{what}: {:?} for {n} frames, {:?} each, the slowest {:?}", start.elapsed(), start.elapsed() / n, slowest.get());
        assert!(slowest.get() < Duration::from_secs(3), "{what}");
    };
    let mut b = open(&s.ctx, &d, &home);
    b.act(Act::View(View::Map));
    frames(&mut b, "reading all, with the map open", &|b| b.files.facts.len() == PHOTOS && b.files.tags.len() == PHOTOS);
    std::thread::sleep(Duration::from_millis(400));
    frames(&mut b, "standing still", &|_| true);
    let all: Vec<_> = b.files.shown.iter().enumerate().filter_map(|(i, &e)| Some((i as u32, bridgecraft_core::map::flat(b.files.facts[&b.files.entries[e].path].spot?)))).collect();
    let start = Instant::now();
    let h = bridgecraft_core::map::Hotspots::new(&all);
    println!("grouping {} photos for every zoom: {:?}", all.len(), start.elapsed());
    assert!(all.len() == PHOTOS && !h.at_zoom(3.0).is_empty() && start.elapsed() < Duration::from_secs(5));
    for z in 0..12 { b.act(Act::MapZoom(1.0)); b.act(Act::MapPan([40.0, -30.0])); s.frame(&mut b, vec![]); assert!(z < 12) }
    frames(&mut b, "zoomed in", &|_| true);
    b.act(Act::MapFit);
    b.act(Act::SelectAll);
    frames(&mut b, "all selected", &|_| true);
    b.files.filter.text = "77".into();
    b.files.refilter();
    frames(&mut b, "filtered", &|_| true);
}

#[test]
fn a_message_leaves_the_buttons_free() {
    let (d, home) = (scratch(), scratch());
    fs::write(d.join("notes.txt"), "not a photo").unwrap();
    let mut k = open_map(d, home, vec2(820.0, 560.0));
    let title = k.text().into_iter().find(|t| t.text == "No photos here").unwrap().at;
    let all = k.s.blocks(&mut k.b);
    let message = all.iter().filter(|r| r.at.contains_rect(title)).map(|r| r.at).min_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
    let buttons = all.iter().map(|r| r.at).filter(|r| r.width() < 50.0 && r.height() > 90.0 && r.height() < 140.0).min_by(|a, b| a.width().total_cmp(&b.width())).unwrap();
    assert!(!message.intersects(buttons), "{message:?} {buttons:?}");
}
