//! Files that are online only, with the stand-in that `files` in core has for tests.
//! Every picture here has a rating and a place inside, so that any reading would show.
#![cfg(debug_assertions)]
use super::*;
use super::map::photo_at;
use crate::map::Strip;

fn mark(p: &Path) -> PathBuf { p.with_file_name(format!(".{}.online", p.file_name().unwrap().to_str().unwrap())) }
/// Makes an empty hidden file. On Windows a dot in front of the name isn't enough.
fn hidden_file(p: &Path) {
    let mut o = fs::File::options();
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::attributes(&mut o, 0x2);
    o.write(true).create(true).truncate(true).open(p).unwrap();
}
fn online(p: &Path) { hidden_file(&mark(p)) }

/// a.jpg is here; b.jpg and c.jpg are online only, and so is the sidecar of d.heic.
fn desk(view: View, size: egui::Vec2) -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    for (n, lat) in [("a.jpg", 10.0), ("b.jpg", 20.0), ("c.jpg", 30.0)] { photo_at(&d.join(n), lat, 40.0); meta::edit(&d.join(n), &[Edit::Rating(4)]).unwrap(); }
    fs::write(d.join("d.heic"), "x").unwrap();
    fs::write(d.join("d.heic.xmp"), "x").unwrap();
    for n in ["b.jpg", "c.jpg", "d.heic.xmp"] { online(&d.join(n)) }
    let s = Screen::new(size);
    let mut b = open(&s.ctx, &d, &home);
    b.act(Act::View(view));
    until(&mut b, "what is here to be read", |b| b.files.facts.contains_key(&d.join("a.jpg")) && b.files.facts.contains_key(&d.join("d.heic")));
    s.rest(&mut b);
    (d, home, s, b)
}
const SIZE: egui::Vec2 = vec2(1360.0, 860.0);

fn says(s: &Screen, b: &mut Bridge, what: &str) -> bool { s.rest(b).iter().any(|t| t.text.contains(what)) }
/// Nothing is known about the two pictures, and they are still where they were.
fn unread(b: &mut Bridge, d: &Path) -> bool {
    ["b.jpg", "c.jpg"].iter().all(|n| {
        let p = d.join(n);
        mark(&p).exists() && !b.files.tags.contains_key(&p) && !b.files.facts.contains_key(&p) && !b.files.problems.contains_key(&p) && b.thumbs.had(&p).is_none()
    })
}

#[test]
fn looking_around_downloads_nothing() {
    for view in [View::Thumbnails, View::Details, View::List, View::Map] {
        let (d, _home, s, mut b) = desk(view, SIZE);
        if view != View::Map { assert!(says(&s, &mut b, "Online only"), "{view:?}") }
        assert!(b.files.tags_of(&d.join("a.jpg")).rating == 4);
        for i in 0..4 { b.act(Act::Pick(i)); s.rest(&mut b); }
        b.act(Act::Pick(1));
        assert!(says(&s, &mut b, "This file isn't on this computer"));
        b.act(Act::Review(true));
        b.act(Act::Step(1));
        s.rest(&mut b);
        b.act(Act::Review(false));
        b.files.filter.toggle(Facet::Rating, "4");
        b.files.refilter();
        assert_eq!(names(&b), ["a.jpg"], "what isn't known isn't guessed");
        b.files.filter.clear();
        b.act(Act::Refresh);
        b.files.filter.toggle(Facet::Rating, "0");
        b.files.refilter();
        assert!(!names(&b).contains(&"b.jpg"));
        b.files.filter.clear();
        b.files.refilter();
        // Long enough for the watcher to look a few times.
        throughout(&mut b, "nothing is read", |b| unread(b, &d));
    }
}

#[test]
fn tagging_is_refused_and_says_why() {
    let (d, _home, s, mut b) = desk(View::Thumbnails, SIZE);
    let before = fs::read(d.join("b.jpg")).unwrap();
    b.act(Act::SelectAll);
    b.act(Act::Tag(Edit::Rating(1)));
    until(&mut b, "the edit", |b| b.tagger.pending == 0 && b.files.tags_of(&d.join("a.jpg")).rating == 1);
    assert!(says(&s, &mut b, "3 files are online only and can't be tagged. Download them first"));
    assert_eq!((fs::read(d.join("b.jpg")).unwrap(), fs::read(d.join("d.heic.xmp")).unwrap()), (before, b"x".to_vec()));
    assert!(unread(&mut b, &d));
}

#[test]
fn the_map_counts_them_apart() {
    for size in [SIZE, vec2(820.0, 520.0)] {
        let (d, _home, s, mut b) = desk(View::Map, size);
        assert_eq!((b.map.away.len(), b.map.nowhere.len(), b.map.photos()), (3, 0, 4));
        s.click_text(&mut b, "3 not downloaded");
        assert_eq!(b.map.strip, Strip::Away);
        assert!(says(&s, &mut b, "3 photos not downloaded"));
        s.click_text(&mut b, "Download all…");
        assert_eq!((b.forms.dialog, b.forms.download.files.len()), (Dialog::Download, 3));
        s.click_text(&mut b, "Cancel");
        assert!(b.fetching.is_none() && unread(&mut b, &d));
    }
    let (d, home) = (scratch(), scratch());
    photo_at(&d.join("a.jpg"), 1.0, 2.0);
    online(&d.join("a.jpg"));
    let s = Screen::new(SIZE);
    let mut b = open(&s.ctx, &d, &home);
    b.act(Act::View(View::Map));
    assert!(says(&s, &mut b, "Not on this computer") && !says(&s, &mut b, "no location"));
}

#[test]
fn a_download_asks_first_and_then_shows_everything() {
    let (d, _home, s, mut b) = desk(View::Thumbnails, SIZE);
    b.act(Act::Pick(0));
    assert!(!Command::Download.enabled(&b), "it is here");
    b.act(Act::Pick(1));
    s.click_text(&mut b, "Download…");
    let size = bridgecraft_core::entry::size_text(fs::metadata(d.join("b.jpg")).unwrap().len());
    assert!(says(&s, &mut b, "Download 1 file?") && says(&s, &mut b, &format!("{size} to download. The disk has ")) && unread(&mut b, &d));
    // No room for it.
    let free = b.forms.download.free;
    b.forms.download.free = Some(5);
    assert!(says(&s, &mut b, "That doesn't fit"));
    b.act(Act::Download);
    assert!(b.fetching.is_none() && unread(&mut b, &d));

    b.act(Act::Ask(Dialog::Download));
    b.forms.download.free = free.map(|_| u64::MAX);
    b.act(Act::Download);
    until(&mut b, "the download", |b| { b.collect_downloads(); b.fetching.is_none() });
    // A test computer's disk may really be full. Then it says so.
    if b.message.contains("almost full") { return }
    assert_eq!(b.message, "Downloaded 1 file");
    until(&mut b, "its tags and details", |b| b.files.tags_of(&d.join("b.jpg")).rating == 4 && b.files.facts.contains_key(&d.join("b.jpg")));
    let start = Instant::now();
    while b.thumbs.had(&d.join("b.jpg")).is_none() { s.rest(&mut b); assert!(start.elapsed() < WAIT, "its picture"); std::thread::sleep(Duration::from_millis(20)) }
    assert!(mark(&d.join("c.jpg")).exists() && !b.files.tags.contains_key(&d.join("c.jpg")), "only the one that was picked");

    // One that another app downloads shows up as well.
    fs::remove_file(mark(&d.join("c.jpg"))).unwrap();
    until(&mut b, "the other one", |b| b.files.tags_of(&d.join("c.jpg")).rating == 4 && b.files.facts.contains_key(&d.join("c.jpg")));
    // And one that goes away again keeps what we knew.
    online(&d.join("b.jpg"));
    until(&mut b, "it went away", |b| b.files.entries.iter().any(|e| e.name == "b.jpg" && e.online_only));
    assert!(b.files.tags_of(&d.join("b.jpg")).rating == 4 && b.thumbs.had(&d.join("b.jpg")).is_some());
}

#[test]
fn opening_one_says_that_it_downloads() {
    let (d, _home, s, mut b) = desk(View::Thumbnails, SIZE);
    b.act(Act::Pick(1));
    b.act(Act::Open);
    assert_eq!((b.forms.dialog, b.forms.risky), (Dialog::Run, false));
    assert!(says(&s, &mut b, "That downloads what isn't on this computer yet") && says(&s, &mut b, "Download and open"));
    b.forms.download.free = Some(5);
    assert!(says(&s, &mut b, "That doesn't fit"));
    s.click_text(&mut b, "Download and open");
    b.act(Act::OpenAnyway);
    assert!(b.forms.dialog == Dialog::Run && b.message.is_empty() && unread(&mut b, &d), "no room, so nothing was opened");
    s.click_text(&mut b, "Cancel");
    assert!(b.forms.dialog == Dialog::None && unread(&mut b, &d));
}
