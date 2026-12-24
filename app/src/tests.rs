//! Drives the app's own actions on real files, without opening a window.
use crate::app::{Act, Bridge, Place};
use crate::tagger::Edit;
use crate::thumbs::{Pic, Thumbs, THUMB};
use eframe::egui::{self, pos2, vec2, Rect};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(20);

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("bridgecraft-app-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}

/// Keeps the tests' favorites and collections away from the real ones. Tests
/// that use them take turns.
fn config() -> MutexGuard<'static, PathBuf> {
    static HOME: LazyLock<Mutex<PathBuf>> = LazyLock::new(|| {
        let d = dir("config");
        std::env::set_var("BRIDGECRAFT_HOME", &d);
        Mutex::new(d)
    });
    HOME.lock().unwrap_or_else(|e| e.into_inner())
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
    let d = dir("work");
    let config = config();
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
    fs::remove_file(config.join("library.json")).unwrap();
}

/// The whole window without a screen: every piece of text, where it is, and what clips it.
struct Screen { ctx: egui::Context, size: egui::Vec2 }
struct Text { text: String, at: Rect, clip: Rect }

impl Screen {
    fn frame(&self, b: &mut Bridge, events: Vec<egui::Event>) -> Vec<Text> {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)), events, ..Default::default() };
        let mut out = self.ctx.run_ui(input, |ui| b.frame(ui));
        out.textures_delta.clear();
        let mut found = vec![];
        for s in out.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                found.push(Text { text: t.galley.text().into(), at: t.galley.rect.translate(t.pos.to_vec2()), clip: s.clip_rect });
            }
        }
        found
    }
    /// A few frames, so sizes and animations come to rest.
    fn rest(&self, b: &mut Bridge) -> Vec<Text> {
        for _ in 0..4 { self.frame(b, vec![]); }
        self.frame(b, vec![])
    }
}

const LONG: &str = "4a0dff54-87ba-4daa-b2bd-14de773ab61a Some Very Long Name 2304x4096 Some Very Long Name 2304x4096_20261218_092942_100.png";

#[test]
fn long_names_never_move_or_widen_a_panel() {
    let d = dir("long");
    let _config = config();
    picture(&d.join("a.png"));
    picture(&d.join(LONG));
    let deep = d.join(LONG.trim_end_matches(".png"));
    fs::create_dir(&deep).unwrap();
    picture(&deep.join("a.png"));
    for size in [vec2(820.0, 520.0), vec2(1360.0, 860.0)] {
        let s = Screen { ctx: egui::Context::default(), size };
        let mut b = Bridge::new(&s.ctx, Some(d.clone()));
        let fixed = |t: &[Text]| ["Favorites", "Folders", "Collections", "Preview", "Metadata", "Keywords", "Reject"].map(|name| {
            let t = t.iter().find(|t| t.text == name).unwrap_or_else(|| panic!("{name} is missing"));
            assert!(t.clip.expand(1.0).contains_rect(t.at), "{name} is cut off at {:?} by {:?}", t.at, t.clip);
            assert!(t.at.max.x <= size.x, "{name} is off the window");
            t.at.min.x
        });
        let pick = |b: &mut Bridge, name: &str| {
            let i = b.shown.iter().position(|&i| b.entries[i].path.ends_with(name)).unwrap();
            b.act(Act::Pick(i));
        };
        pick(&mut b, "a.png");
        let before = fixed(&s.rest(&mut b));
        pick(&mut b, LONG);
        assert_eq!(before, fixed(&s.rest(&mut b)), "a long file name moved something");
        b.act(Act::Favorite(deep.clone()));
        b.act(Act::NewCollection(LONG.into()));
        b.act(Act::Go(Place::Folder(deep.clone())));
        pick(&mut b, "a.png");
        assert_eq!(before, fixed(&s.rest(&mut b)), "a long folder name moved something");
        b.left_bottom ^= 1;
        assert_eq!(before, fixed(&s.rest(&mut b)), "a long collection name moved something");
        b.act(Act::Favorite(deep.clone()));
        b.act(Act::DeleteCollection(LONG.into()));
    }
    fs::remove_dir_all(d).unwrap();
}
