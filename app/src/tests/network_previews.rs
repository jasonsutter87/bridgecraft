//! Remote-aware scheduling: watcher quiet time, the first screenful of tags before the rest,
//! and preview settling. No network share is needed.
use super::*;
use bridgecraft_core::kept::{Kept, MOST};
use crate::opening::{split_remote, FIRST_SCREEN};
use crate::tagger::Tagger;
use crate::thumbs::{Pic, Thumbs, PREVIEW, SHARP, THUMB};
use crate::watch::rest_after;
use crate::act::Act;
use bridgecraft_core::meta::Edit;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[test]
fn a_remote_folder_is_not_polled_and_a_local_one_keeps_its_brief_check() {
    // Remote: no periodic check at all (refresh comes from the command or window focus).
    assert_eq!(rest_after(true, Duration::from_millis(1), false), None);
    assert_eq!(rest_after(true, Duration::from_secs(5), true), None);
    // Local: between 800 ms and 30 s, and a slow check rests longer.
    let quick = rest_after(false, Duration::ZERO, false).unwrap();
    let slow = rest_after(false, Duration::from_secs(1), false).unwrap();
    assert_eq!(quick, Duration::from_millis(800));
    assert!(slow >= quick && slow <= Duration::from_secs(30), "{slow:?}");
    // Deep folder trees may rest up to ten minutes.
    assert_eq!(rest_after(false, Duration::from_secs(600), true), Some(Duration::from_secs(600)));
}

#[test]
fn split_remote_reads_the_first_screen_and_the_selected_ones_before_the_rest() {
    let paths: Vec<PathBuf> = ["a.png", "b.png", "c.png", "d.png", "e.png", "f.png"].iter().map(PathBuf::from).collect();
    let shown: Vec<PathBuf> = ["c.png", "e.png", "a.png"].iter().map(PathBuf::from).collect();
    let selected: Vec<PathBuf> = [PathBuf::from("d.png")].to_vec();
    let (eager, later) = split_remote(&paths, &shown, &selected, 2);
    // First two shown (c, e) and the selected one (d), in the listing's own order.
    assert_eq!(eager, ["c.png", "d.png", "e.png"].map(PathBuf::from));
    assert_eq!(later, ["a.png", "b.png", "f.png"].map(PathBuf::from));
    // Everything fits in the first screen: nothing waits.
    let (eager, later) = split_remote(&paths, &paths, &[], FIRST_SCREEN);
    assert_eq!((eager.len(), later.len()), (paths.len(), 0));
}

#[test]
fn a_remote_folders_remaining_tags_wait_until_previews_have_settled() {
    let d = scratch();
    let files: Vec<PathBuf> = (0..6).map(|n| { let p = d.join(format!("{n}.txt")); fs::write(&p, b"x").unwrap(); p }).collect();
    let ctx = egui::Context::default();
    let tagger = Tagger::new(&ctx);
    let gate = Arc::new(AtomicBool::new(false));
    tagger.read_remote(files[..2].to_vec(), files[2..].to_vec(), gate.clone());
    // The first screenful is read at once, even while previews are busy.
    let mut done = 0;
    let start = Instant::now();
    while done < 2 {
        while let Ok(_done) = tagger.done.try_recv() { done += 1 }
        assert!(start.elapsed() < WAIT, "the first screenful's tags never came");
        std::thread::sleep(Duration::from_millis(10));
    }
    // The rest waits: for 250 ms nothing more is read while the gate is shut.
    std::thread::sleep(Duration::from_millis(250));
    let early = std::iter::from_fn(|| tagger.done.try_recv().ok()).count();
    assert_eq!(early, 0, "tags of the rest came before the previews settled");
    // Preview settling opens the gate; the rest follows.
    gate.store(true, Ordering::SeqCst);
    let start = Instant::now();
    while done < files.len() {
        while tagger.done.try_recv().is_ok() { done += 1 }
        assert!(start.elapsed() < WAIT, "the rest of the tags never came after the previews settled");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn previews_are_settled_when_none_is_waited_for() {
    let d = scratch();
    let p = d.join("a.png");
    picture(&p);
    let e = bridgecraft_core::entry::load(&p).unwrap();
    let ctx = egui::Context::default();
    let mut t = Thumbs::for_tests(&ctx, None);
    assert!(t.previews_settled(), "a folder without pictures has none to wait for");
    let _ = t.get_entry(&e, THUMB);
    assert!(!t.previews_settled(), "a preview is still waiting");
    while t.test_step() {}
    t.update(&ctx);
    assert!(matches!(t.get_entry(&e, THUMB), Pic::Ready(_)));
    assert!(t.previews_settled(), "the picture is ready");
}

#[test]
fn a_listing_refresh_keeps_unchanged_pictures_and_drops_the_rest() {
    let d = scratch();
    let (a, b) = (d.join("a.png"), d.join("b.png"));
    picture(&a);
    picture(&b);
    let (ea, eb) = (bridgecraft_core::entry::load(&a).unwrap(), bridgecraft_core::entry::load(&b).unwrap());
    let ctx = egui::Context::default();
    let mut t = Thumbs::for_tests(&ctx, None);
    let _ = t.get_entry(&ea, THUMB);
    let _ = t.get_entry(&eb, THUMB);
    while t.test_step() {}
    t.update(&ctx);
    let id_a_before = match t.get_entry(&ea, THUMB) { Pic::Ready(x) => x.id(), _ => panic!("a ready") };
    let id_b_before = match t.get_entry(&eb, THUMB) { Pic::Ready(x) => x.id(), _ => panic!("b ready") };
    assert_ne!(id_a_before, id_b_before);
    // Refresh of the same folder: a is untouched, b changed (new size/stamp).
    picture(&b);
    fs::write(&b, [fs::read(&b).unwrap(), vec![0u8]].concat()).unwrap();
    let eb2 = bridgecraft_core::entry::load(&b).unwrap();
    t.retain_known(&[ea.clone(), eb2.clone()]);
    assert!(matches!(t.get_entry(&ea, THUMB), Pic::Ready(_)), "the unchanged photo keeps its picture");
    // b (a new stamp) is asked for again at once, and its old picture stays until the new is ready.
    assert!(t.busy(), "the changed photo is being made again");
    assert!(matches!(t.get_entry(&eb2, THUMB), Pic::Ready(_)), "the old picture stays on screen meanwhile");
    while t.test_step() {}
    t.update(&ctx);
    assert!(matches!(t.get_entry(&eb2, THUMB), Pic::Ready(_)));
    assert!(!t.busy());
    // A photo that left the folder is forgotten.
    t.retain_known(std::slice::from_ref(&eb2));
    assert!(matches!(t.get_entry(&ea, THUMB), Pic::Loading), "a is needed again after being dropped");
}

#[test]
fn two_size_requests_for_a_listed_photo_share_one_decode_and_one_kept_set() {
    let d = scratch();
    let p = d.join("a.png");
    picture(&p);
    let e = bridgecraft_core::entry::load(&p).unwrap();
    let kept_dir = d.join("kept");
    let ctx = egui::Context::default();
    let mut t = Thumbs::for_tests(&ctx, Some(Kept::new(kept_dir.clone(), MOST)));
    t.test_set_remote(Some(true), Duration::ZERO);
    let _ = t.get_entry(&e, THUMB);
    let _ = t.get_entry(&e, PREVIEW);
    while t.test_step() {}
    t.update(&ctx);
    assert_eq!(t.test_decodes(), 1, "one read and one decode for both sizes");
    let kept = Kept::new(kept_dir, MOST);
    let known = crate::thumbs::Known::of(&e);
    for side in [THUMB, SHARP, PREVIEW] { assert!(kept.get_with(&p, known.stamp, 0, side).is_some(), "kept preview set has {side}"); }
}

/// A window on a folder that is taken for one on another computer. It is only read once, as such.
fn on_a_share(d: &Path, home: &Path) -> (Screen, Bridge) {
    let s = Screen::new(egui::vec2(1200.0, 800.0));
    let mut b = open(&s.ctx, home, home);
    b.open.pretend_remote = true;
    b.act(Act::Go(bridgecraft_core::library::Place::Folder(d.into())));
    until(&mut b, "the folder", |b| b.open.opening.is_none());
    assert!(b.open.remote);
    (s, b)
}
/// Frames, until this is so.
fn frames(s: &Screen, b: &mut Bridge, what: &str, mut ok: impl FnMut(&mut Bridge) -> bool) {
    let start = Instant::now();
    loop {
        s.frame(b, vec![]);
        if ok(b) { return }
        assert!(start.elapsed() < WAIT, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn in_a_remote_folder_without_pictures_all_tags_are_read() {
    let home = scratch();
    let d = home.join("notes");
    fs::create_dir(&d).unwrap();
    for n in 0..FIRST_SCREEN + 9 { fs::write(d.join(format!("{n:03}.txt")), b"x").unwrap() }
    let (s, mut b) = on_a_share(&d, &home);
    frames(&s, &mut b, "all tags", |b| b.files.tags.len() == FIRST_SCREEN + 9 && b.files.facts.len() == FIRST_SCREEN + 9);
}

#[test]
fn a_star_doesnt_make_a_photo_to_be_read_again() {
    let home = scratch();
    let d = home.join("photos");
    fs::create_dir(&d).unwrap();
    let (raw, png) = (d.join("a.nef"), d.join("b.png"));
    image::RgbImage::from_pixel(1000, 700, image::Rgb([90; 3])).save_with_format(&raw, image::ImageFormat::Jpeg).unwrap();
    picture(&png);
    let (s, mut b) = on_a_share(&d, &home);
    let ready = |b: &mut Bridge| [&raw, &png].iter().all(|p| b.thumbs.had(p).is_some()) && b.thumbs.previews_settled() && b.files.facts.len() == 2;
    frames(&s, &mut b, "pictures", ready);
    let made = b.thumbs.test_decodes();
    for (n, p) in [&raw, &png, &raw, &png].into_iter().enumerate() {
        b.tagger.edit(p.clone(), Edit::Rating(n as i8 + 1));
        frames(&s, &mut b, "the star", |b| b.tagger.pending == 0);
    }
    assert_eq!([&raw, &png].map(|p| b.files.tags_of(p).rating), [3, 4]);
    // What the folder says of them now is no news either.
    b.act(Act::Refresh);
    for _ in 0..20 { s.frame(&mut b, vec![]); std::thread::sleep(Duration::from_millis(10)) }
    frames(&s, &mut b, "all read", ready);
    assert_eq!(b.thumbs.test_decodes(), made);
}

/// Coming back to the window.
#[test]
fn a_look_at_a_share_finds_what_is_new_and_reads_only_that() {
    let home = scratch();
    let d = home.join("photos");
    fs::create_dir(&d).unwrap();
    for n in ["a.png", "b.png", "c.png"] { picture(&d.join(n)) }
    let (s, mut b) = on_a_share(&d, &home);
    frames(&s, &mut b, "all read", |b| b.files.tags.len() == 3 && b.files.facts.len() == 3 && b.thumbs.previews_settled());
    // Nothing reads the old ones again: a file that would say something else doesn't get to.
    b.files.tags.get_mut(&d.join("a.png")).unwrap().rating = 5;
    picture(&d.join("d.png"));
    fs::remove_file(d.join("b.png")).unwrap();
    b.watcher.look();
    frames(&s, &mut b, "the new one, without the one that is gone", |b| names(b) == ["a.png", "c.png", "d.png"] && b.files.tags.contains_key(&d.join("d.png")) && b.files.facts.contains_key(&d.join("d.png")));
    assert_eq!(b.files.tags_of(&d.join("a.png")).rating, 5);
}
