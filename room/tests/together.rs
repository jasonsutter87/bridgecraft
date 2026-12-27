//! Two sides and a relay that is only a loop, so the rules can be tried without a network.
use bridgecraft_room::{guest::Guest, host::Host, keys::{new_code, tidy, Keys}, messages::{ToGuest, ToHost}, wire::{self, Pen, MOST_FRAME}};
use std::path::{Path, PathBuf};

fn photos(dir: &Path, n: usize) -> Vec<(PathBuf, u8)> { photos_of(dir, n, 900, 600) }
fn photos_of(dir: &Path, n: usize, wide: u32, high: u32) -> Vec<(PathBuf, u8)> {
    (0..n).map(|i| {
        let p = dir.join(format!("secret-client-{i}.jpg"));
        image::RgbImage::from_fn(wide, high, |x, y| image::Rgb([(x * 7 + i as u32) as u8, (y * 5) as u8, (x * y) as u8])).save(&p).unwrap();
        (p, 0)
    }).collect()
}

/// Everything that went over the wire.
fn talk(h: &mut Host, g: &mut Guest) -> Vec<String> {
    let mut all = vec![];
    loop {
        let (a, b) = (h.next_frame(), g.next_frame());
        if a.is_none() && b.is_none() {
            if !h.is_busy() { return all }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        if let Some(f) = a { g.take(&f); all.push(f) }
        if let Some(f) = b { h.take(&f); all.push(f) }
    }
}

fn pair(photos: &[(PathBuf, u8)]) -> (String, Host, Guest) {
    let code = new_code();
    let (h, g) = (Host::new(Keys::of(&code).unwrap(), "Annabelle", photos), Guest::new(Keys::of(&code).unwrap(), "Ben"));
    assert_eq!(h.room(), g.room());
    (code, h, g)
}

#[test]
fn two_people_pick_photos() {
    let dir = tempfile::tempdir().unwrap();
    let files = photos(dir.path(), 5);
    let before = std::fs::read(&files[1].0).unwrap();
    let (_, mut h, mut g) = pair(&files);
    g.hello(); g.ask();
    let mut wire = talk(&mut h, &mut g);
    assert_eq!((g.host_name.as_str(), h.guest_name.as_str(), g.items.len()), ("Annabelle", "Ben", 5));
    for (i, seen) in g.items.iter().enumerate() {
        assert_eq!(seen.name, format!("secret-client-{i}.jpg"));
        let img = image::load_from_memory(seen.small.whole().unwrap()).unwrap();
        assert!(img.width() <= 320 && img.width() > 100);
    }
    g.look_closer(2);
    h.give_stars(1, 5); h.give_stars(2, 4); g.give_stars(1, 4); g.give_stars(3, 5);
    g.write("the second one!"); h.write("yes\u{202e}\n");
    wire.extend(talk(&mut h, &mut g));
    assert_eq!(image::load_from_memory(g.items[2].large.whole().unwrap()).unwrap().width(), 900);
    assert_eq!(h.both(4), [1]);
    assert_eq!((g.items[1].theirs, h.items()[3].theirs), (5, 5));
    // Both wrote before either had arrived, so each sees their own line first.
    let (ann, ben) = ((true, "yes".to_owned()), (false, "the second one!".to_owned()));
    assert_eq!((&h.chat, &g.chat), (&vec![ann.clone(), ben.clone()], &vec![ben, ann]));
    for f in &wire {
        assert!(f.len() <= MOST_FRAME, "{}", f.len());
        // Long enough not to turn up by chance in what is sealed.
        for word in ["secret-client", "Annabelle", "the second"] { assert!(!f.contains(word), "{word}") }
    }
    // Nothing is ever written from here.
    assert_eq!(std::fs::read(&files[1].0).unwrap(), before);
}

#[test]
fn places_stay_at_home() {
    let dir = tempfile::tempdir().unwrap();
    let p = photos(dir.path(), 1).remove(0).0;
    // An Exif block, as a camera writes one.
    let mut b = std::fs::read(&p).unwrap();
    let exif = b"Exif\0\0MM\0*\0\0\0\x08\0\0GPS-MARKER";
    let mut seg = vec![0xff, 0xe1]; seg.extend((exif.len() as u16 + 2).to_be_bytes()); seg.extend(exif);
    b.splice(2..2, seg);
    std::fs::write(&p, b).unwrap();
    let (_, mut h, mut g) = pair(&[(p, 3)]);
    g.hello(); g.ask(); talk(&mut h, &mut g); g.look_closer(0); talk(&mut h, &mut g);
    for jpeg in [g.items[0].small.whole().unwrap(), g.items[0].large.whole().unwrap()] {
        assert!(!jpeg.windows(4).any(|w| w == b"Exif" || w == b"GPS-"));
    }
}

#[test]
fn a_third_person_and_old_or_changed_messages_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let (code, mut h, mut g) = pair(&photos(dir.path(), 2));
    g.hello(); g.ask(); talk(&mut h, &mut g);
    g.give_stars(0, 3);
    let old = g.next_frame().unwrap(); h.take(&old);
    g.give_stars(0, 1);
    talk(&mut h, &mut g);
    h.take(&old);
    assert_eq!(h.items()[0].theirs, 1, "an old message was played again");

    g.give_stars(0, 5);
    let f = g.next_frame().unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&f).unwrap();
    let value = v["payload"]["value"].as_str().unwrap().to_owned();
    let flipped = if value.as_bytes()[40] == b'A' { "B" } else { "A" };
    v["payload"]["value"] = format!("{}{flipped}{}", &value[..40], &value[41..]).into();
    h.take(&v.to_string());
    let mut other = serde_json::from_str::<serde_json::Value>(&f).unwrap();
    other["from"] = "0".repeat(26).into();
    h.take(&other.to_string());
    assert_eq!(h.items()[0].theirs, 1);

    let mut third = Guest::new(Keys::of(&code).unwrap(), "Eve");
    third.hello(); third.ask(); h.take(&third.next_frame().unwrap());
    let no = h.next_frame().unwrap();
    third.take(&no); g.take(&no);
    assert!(third.full && !third.joined() && !g.full);

    // Another code opens nothing, even in the same room.
    let wrong = Keys::of(&new_code()).unwrap();
    assert!(wire::open::<ToHost>(g.room(), &wrong.guest, &f).is_none());
    // And what a guest writes is never taken for the host's.
    let k = Keys::of(&code).unwrap();
    let forged = Pen::new(&k.room).seal(&k.guest, &ToGuest::Full { tries: 1 }, &[]);
    assert!(wire::open::<ToGuest>(&k.room, &k.host, &forged).is_none());
}

#[test]
fn the_next_friend_can_come_when_one_left() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = photos(dir.path(), 2);
    std::fs::write(&files[1].0, "not a picture").unwrap();
    files[0].1 = 4;
    let (code, mut h, mut g) = pair(&files);
    g.hello(); g.ask();
    let hello = g.next_frame().unwrap();
    h.take(&hello);
    g.give_stars(0, 5);
    talk(&mut h, &mut g);
    assert!(g.items[0].theirs == 4 && !g.items[0].no_picture && g.items[1].no_picture);
    g.leave(); talk(&mut h, &mut g);
    assert!(!h.has_guest());
    h.take(&hello);
    assert!(!h.has_guest(), "an old message brought someone back");

    // Someone else begins anew, and gets the pictures too.
    let mut next = Guest::new(Keys::of(&code).unwrap(), "Cam");
    let mut v: serde_json::Value = serde_json::from_str(&next.hello()).unwrap();
    next.ask(); talk(&mut h, &mut next);
    assert_eq!((h.guest_name.as_str(), h.items()[0].theirs, next.items[0].mine), ("Cam", 0, 0));
    assert!(next.items[0].small.collect().is_some() && next.items[0].small.collect().is_none());
    // The relay says so when a connection breaks. Nobody else can.
    let who = v["from"].take(); let who = who.as_str().unwrap();
    h.take(&gone(h.room(), who, who)); assert!(!h.is_away());
    h.take(&gone(h.room(), &"0".repeat(26), who)); assert!(h.is_away() && h.has_guest());
    // Then a third may come in instead, and the second is told.
    let mut third = Guest::new(Keys::of(&code).unwrap(), "Dee");
    third.hello(); third.ask(); talk(&mut h, &mut third);
    assert_eq!(h.guest_name, "Dee");
    next.hello(); next.ask(); h.take(&next.next_frame().unwrap());
    let no = h.next_frame().unwrap();
    next.take(&no); third.take(&no);
    assert!(next.full && !third.full);
}

fn gone(room: &str, from: &str, who: &str) -> String { serde_json::json!({ "type": "presence", "room": room, "from": from, "payload": { "userId": who, "joined": false } }).to_string() }

/// Whichever side the connection breaks on, and whenever, both end up with the same.
#[test]
fn a_broken_connection_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let files = photos_of(dir.path(), 16, 240, 160);
    for (hosts, after) in [(false, 1), (false, 4), (true, 1), (true, 4), (true, 9)] {
        let (code, mut h, mut g) = pair(&files);
        h.hello(); g.hello(); g.ask();
        let mut sent = 0;
        // What is on its way when it breaks never arrives.
        while sent < after {
            if let Some(f) = g.next_frame() { h.take(&f) }
            if let Some(f) = h.next_frame() { g.take(&f); sent += 1 }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        h.give_stars(1, 3); h.write("one"); g.write("two");
        if !g.items.is_empty() { g.look_closer(5); g.give_stars(2, 4) }
        for _ in 0..3 { h.next_frame(); g.next_frame(); }
        h.write("three"); h.give_stars(3, 1);
        if hosts { h.hello(); } else { g.hello(); }
        // Given while there is no connection.
        h.give_stars(4, 5);
        if !g.items.is_empty() { g.give_stars(4, 5) }
        let had: Vec<usize> = (0..g.items.len()).filter(|&i| g.items[i].small.whole().is_some()).collect();
        h.ask(); g.ask();
        let again = talk(&mut h, &mut g);
        let what = format!("host's side: {hosts}, after {after}");
        assert!(!h.is_away() && g.items.len() == 16 && g.items.iter().all(|i| i.small.whole().is_some()), "{what}");
        if after == 9 {
            assert!(!had.is_empty(), "{what}: too early");
            let k = Keys::of(&code).unwrap();
            for f in &again {
                let Some(ToGuest::Pictures(parts)) = wire::open::<ToGuest>(&k.room, &k.host, f).map(|m| m.message) else { continue };
                assert!(parts.iter().all(|p| p.large || !had.contains(&p.item)), "{what}: sent twice");
            }
        }
        assert_eq!((g.items[1].theirs, g.items[3].theirs, g.items[4].theirs), (3, 1, 5), "{what}");
        for (i, n) in g.items.iter().enumerate() { assert_eq!(n.mine, h.items()[i].theirs, "{what}") }
        let lines = |c: &[(bool, String)], by_host: bool| c.iter().filter(|l| l.0 == by_host).map(|l| l.1.clone()).collect::<Vec<_>>();
        assert_eq!((lines(&g.chat, true), lines(&h.chat, false)), (vec!["one".to_owned(), "three".into()], vec!["two".to_owned()]), "{what}: each line once");
        if after == 9 { assert!(g.items[5].large.whole().is_some(), "{what}: the large one that was asked for") }
    }
}

#[test]
fn nonsense_does_no_harm() {
    let dir = tempfile::tempdir().unwrap();
    let (code, mut h, mut g) = pair(&photos(dir.path(), 1));
    g.hello(); g.ask(); talk(&mut h, &mut g);
    g.give_stars(9, 5); g.give_stars(0, 9); g.look_closer(9);
    assert!(g.next_frame().is_none());
    for f in ["", "{}", "[]", "null", r#"{"type":"nudge"}"#] { h.take(f); g.take(f) }
    let k = Keys::of(&code).unwrap();
    let sealed = Pen::new(&k.room).seal(&k.guest, &ToHost::Stars { item: usize::MAX, stars: 255 }, &[]);
    h.take(&sealed);
    assert_eq!(h.items()[0].theirs, 0);
}

#[test]
fn codes() {
    let c = new_code();
    assert_eq!(tidy(&format!(" {}-{} ", c[..4].to_lowercase(), &c[4..])), Some(c.clone()));
    assert!(tidy(&c[1..]).is_none() && tidy("O0O0O0O0O0O0").is_none());
}

/// What a guest who asks to come in wants to hear back.
fn asked(keys: &Keys, g: &mut Guest) -> u64 {
    g.ask();
    match wire::open::<ToHost>(&keys.room, &keys.guest, &g.next_frame().unwrap()).unwrap().message { ToHost::Join { tries, .. } => tries, m => panic!("{m:?}") }
}

/// The relay can keep what it passed on, and has all the time it wants.
#[test]
fn an_old_visit_can_not_be_played_to_a_new_guest() {
    let dir = tempfile::tempdir().unwrap();
    let (code, mut h, mut g) = pair(&photos(dir.path(), 2));
    g.hello(); g.ask();
    let old = talk(&mut h, &mut g);
    assert!(g.joined());
    let mut again = Guest::new(Keys::of(&code).unwrap(), "Ben");
    again.hello(); again.ask();
    for f in &old { again.take(f) }
    assert!(!again.joined() && again.items.is_empty());
    // Nor what it told someone who came too late.
    let mut late = Guest::new(Keys::of(&code).unwrap(), "Eve");
    late.hello(); late.ask(); h.take(&late.next_frame().unwrap());
    let full = h.next_frame().unwrap();
    late.take(&full); again.take(&full);
    assert!(late.full && !again.full);
}

/// Their app closed and they opened it again, before the host heard that the first one is gone.
#[test]
fn someone_who_starts_again_gets_back_in() {
    let dir = tempfile::tempdir().unwrap();
    let (code, mut h, mut g) = pair(&photos(dir.path(), 1));
    let v: serde_json::Value = serde_json::from_str(&g.hello()).unwrap();
    g.ask(); talk(&mut h, &mut g);
    drop(g);
    let mut again = Guest::new(Keys::of(&code).unwrap(), "Ben");
    again.hello(); again.ask(); talk(&mut h, &mut again);
    assert!(again.full && !again.joined());
    h.take(&gone(h.room(), &"0".repeat(26), v["from"].as_str().unwrap()));
    again.ask(); talk(&mut h, &mut again);
    assert!(again.joined() && !again.full && !again.items[0].name.is_empty());
}

#[test]
fn a_host_can_not_change_how_many_photos_there_are() {
    let code = new_code();
    let keys = Keys::of(&code).unwrap();
    let mut g = Guest::new(Keys::of(&code).unwrap(), "Ben");
    let mut pen = Pen::new(&keys.room);
    g.hello();
    let tries = asked(&keys, &mut g);
    let welcome = |items, tries| ToGuest::Welcome { host: "Mallory".into(), items, tries, chat: 0 };
    g.take(&pen.seal(&keys.host, &welcome(10, tries), &[]));
    for n in [2000, 3] {
        g.take(&pen.seal(&keys.host, &ToGuest::Back, &[]));
        let tries = asked(&keys, &mut g);
        g.take(&pen.seal(&keys.host, &welcome(n, tries), &[]));
        assert_eq!(g.items.len(), 10);
    }
}

#[test]
fn a_host_cannot_fill_the_guests_memory() {
    use bridgecraft_room::{messages::Part, MOST_SMALL};
    let code = new_code();
    let keys = Keys::of(&code).unwrap();
    let mut g = Guest::new(Keys::of(&code).unwrap(), "Ben");
    g.hello();
    let tries = asked(&keys, &mut g);
    let mut pen = Pen::new(&keys.room);
    pen.hello();
    let mut tell = |g: &mut Guest, m: ToGuest, blob: &[u8]| g.take(&pen.seal(&keys.host, &m, blob));
    let part = |large, total| ToGuest::Pictures(vec![Part { item: 0, large, at: 0, len: 100, total }]);
    tell(&mut g, ToGuest::Welcome { host: "Mallory".into(), items: 1, tries, chat: 0 }, &[]);
    tell(&mut g, ToGuest::Items { from: 0, items: vec![("\u{200b}\u{202e}".into(), 0, 0)] }, &[]);
    assert_eq!(g.items[0].name, "photo", "a name of nothing doesn't keep the guest waiting");
    tell(&mut g, part(true, 100), &[1; 100]);
    assert!(g.items[0].large.whole().is_none(), "nobody asked for it");
    g.look_closer(0);
    tell(&mut g, part(true, 100), &[1; 100]);
    assert_eq!(g.items[0].large.collect().unwrap(), [1; 100]);
    tell(&mut g, part(true, 100), &[2; 100]);
    assert!(g.items[0].large.whole().is_none(), "nor for a second one");
    tell(&mut g, part(false, MOST_SMALL + 1), &[3; 100]);
    tell(&mut g, ToGuest::Pictures(vec![Part { item: 0, large: false, at: 100, len: 100, total: MOST_SMALL + 1 }]), &[3; 100]);
    assert!(g.items[0].small.whole().is_none());
    tell(&mut g, part(false, 100), &[4; 100]);
    assert_eq!(g.items[0].small.collect().unwrap(), [4; 100]);
    tell(&mut g, part(false, 100), &[5; 100]);
    assert!(g.items[0].small.whole().is_none(), "it has that one");
}

/// Whichever message it is, both ways, and also the last one.
#[test]
fn a_message_that_gets_lost_is_made_up_for() {
    let dir = tempfile::tempdir().unwrap();
    let files = photos_of(dir.path(), 3, 240, 160);
    for lost in 0..14 {
        let (_, mut h, mut g) = pair(&files);
        g.hello(); g.ask(); talk(&mut h, &mut g);
        g.look_closer(0); g.give_stars(1, 4); h.give_stars(2, 5); g.write("one"); g.write("two"); h.write("three"); g.give_stars(0, 2);
        let mut n = 0;
        // Each round stands for the two seconds between asking.
        for _ in 0..8 {
            loop {
                let (a, b) = (h.next_frame(), g.next_frame());
                if a.is_none() && b.is_none() { if !h.is_busy() { break } std::thread::sleep(std::time::Duration::from_millis(1)); }
                if let Some(f) = a { if n != lost { g.take(&f) } n += 1 }
                if let Some(f) = b { if n != lost { h.take(&f) } n += 1 }
            }
            h.ask(); g.ask();
            h.give_stars(1, 1); g.give_stars(2, 3);
        }
        assert!(g.items[0].large.whole().is_some() && g.items.iter().all(|i| i.small.whole().is_some()), "{lost}");
        assert_eq!((h.items().iter().map(|i| i.theirs).collect::<Vec<_>>(), g.items.iter().map(|i| i.theirs).collect::<Vec<_>>()), (vec![2, 4, 3], vec![0, 1, 5]), "{lost}");
        assert_eq!((h.chat.len(), g.chat.len()), (3, 3), "{lost}");
    }
}

#[test]
fn a_guest_does_not_wait_for_a_picture_that_can_not_be_made() {
    let dir = tempfile::tempdir().unwrap();
    let files = photos_of(dir.path(), 1, 240, 160);
    let (_, mut h, mut g) = pair(&files);
    g.hello(); g.ask(); talk(&mut h, &mut g);
    std::fs::write(&files[0].0, "gone bad").unwrap();
    g.look_closer(0); talk(&mut h, &mut g);
    assert!(!g.items[0].no_picture && g.items[0].small.whole().is_some());
    for _ in 0..20 { g.ask(); assert!(g.next_frame().is_none(), "nothing is missing") }
}

/// The last thing sent, with nothing after it.
#[test]
fn a_guest_asks_again_when_pictures_stop_coming() {
    let dir = tempfile::tempdir().unwrap();
    let (_, mut h, mut g) = pair(&photos_of(dir.path(), 1, 240, 160));
    g.hello(); g.ask(); talk(&mut h, &mut g);
    g.look_closer(0);
    h.take(&g.next_frame().unwrap());
    // It is made and sent, and never arrives.
    let mut sent = 0;
    while sent == 0 || h.is_busy() { if h.next_frame().is_some() { sent += 1 } else { std::thread::sleep(std::time::Duration::from_millis(1)) } }
    while h.next_frame().is_some() {}
    for _ in 0..4 { g.ask(); assert!(g.next_frame().is_none(), "it can take a while") }
    g.ask(); talk(&mut h, &mut g);
    assert!(g.items[0].large.whole().is_some());
}
