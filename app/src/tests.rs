//! Drives the app's own actions on real files, without opening a window.
use crate::app::{Act, Bridge, Place};
use crate::tagger::Edit;
use crate::thumbs::{Pic, Thumbs, THUMB};
use eframe::egui;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(20);

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("bridgecraft-app-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}

fn picture(p: &Path) {
    image::RgbImage::from_fn(360, 240, |x, y| image::Rgb([x as u8, y as u8, 90])).save(p).unwrap();
}

#[test]
fn every_picture_loads_every_time() {
    let d = dir("thumbs");
    let files: Vec<PathBuf> = (0..24).map(|i| d.join(format!("{i}.{}", if i % 2 == 0 { "png" } else { "jpg" }))).collect();
    for f in &files { picture(f) }
    let ctx = egui::Context::default();
    for round in 0..5 {
        let mut t = Thumbs::new(&ctx);
        let start = Instant::now();
        loop {
            t.update(&ctx);
            let loading = files.iter().filter(|f| matches!(t.get(f, THUMB), Pic::Loading)).count();
            if loading == 0 { break }
            assert!(start.elapsed() < WAIT, "round {round}: {loading} never loaded");
            std::thread::sleep(Duration::from_millis(5));
        }
        let failed = files.iter().filter(|f| !matches!(t.get(f, THUMB), Pic::Ready(_))).count();
        assert_eq!(failed, 0, "round {round}");
        println!("round {round}: 24 pictures in {:?}", start.elapsed());
    }
    fs::remove_dir_all(d).unwrap();
}

fn settle(b: &mut Bridge) {
    let start = Instant::now();
    while b.tagger.pending > 0 || b.entries.iter().any(|e| !b.tags.contains_key(&e.path)) {
        b.collect_tags();
        assert!(start.elapsed() < WAIT, "tags never settled");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn tag_filter_collect_rename_undo() {
    let (d, config) = (dir("work"), dir("config"));
    std::env::set_var("BRIDGECRAFT_HOME", &config);
    for n in ["a.jpg", "b.jpg", "c.png"] { picture(&d.join(n)) }
    let ctx = egui::Context::default();
    let mut b = Bridge::new(&ctx, Some(d.clone()));
    settle(&mut b);

    b.act(Act::Pick(0));
    b.act(Act::Click(2, egui::Modifiers::COMMAND));
    b.act(Act::Tag(Edit::Rating(4)));
    b.act(Act::Tag(Edit::AddKeyword("sea".into())));
    settle(&mut b);
    assert_eq!(b.tags_of(&d.join("a.jpg")).rating, 4);
    assert_eq!(b.tags_of(&d.join("c.png")).keywords, ["sea"]);
    assert_eq!(b.tags_of(&d.join("b.jpg")).rating, 0);

    b.filter.ratings.insert(4);
    b.refilter();
    assert_eq!(b.shown.len(), 2);

    b.act(Act::NewCollection("Best".into()));
    b.rename.pattern = "best_{n:2}".into();
    b.act(Act::Rename);
    settle(&mut b);
    assert!(d.join("best_01.jpg").exists() && d.join("best_02.png").exists() && !d.join("a.jpg").exists());
    assert_eq!(b.tags_of(&d.join("best_02.png")).rating, 4, "the sidecar moved too");
    assert_eq!(b.library.collections["Best"], [d.join("best_01.jpg"), d.join("best_02.png")]);

    b.act(Act::UndoRename);
    settle(&mut b);
    b.act(Act::Go(Place::Collection("Best".into())));
    settle(&mut b);
    assert_eq!(b.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["a.jpg", "c.png"]);
    b.act(Act::Back);
    assert_eq!(b.entries.len(), 3);

    drop(b);
    let again = Bridge::new(&ctx, Some(d.clone()));
    assert_eq!(again.library.collections["Best"].len(), 2, "collections survive a restart");
    fs::remove_dir_all(d).unwrap();
    fs::remove_dir_all(config).unwrap();
}
