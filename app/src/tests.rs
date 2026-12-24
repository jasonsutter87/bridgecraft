//! Drives the app's own actions on real files, without opening a window.
use crate::app::{color, shortcut, Act, Bridge, Dialog, Place, View};
use crate::tagger::{Done, Edit};
use crate::thumbs::{Pic, Thumbs, THUMB};
use bridgecraft_core::filter::Facet;
use bridgecraft_core::xmp::Change;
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

    b.filter.toggle(Facet::Rating, "4");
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
struct Block { at: Rect, fill: egui::Color32, edge: egui::Color32 }
struct Text { text: String, at: Rect, clip: Rect }

impl Screen {
    fn shapes(&self, b: &mut Bridge, events: Vec<egui::Event>) -> Vec<egui::epaint::ClippedShape> {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)), events, ..Default::default() };
        let mut out = self.ctx.run_ui(input, |ui| b.frame(ui));
        out.textures_delta.clear();
        std::mem::take(&mut out.shapes)
    }
    fn frame(&self, b: &mut Bridge, events: Vec<egui::Event>) -> Vec<Text> {
        let mut found = vec![];
        for s in self.shapes(b, events) {
            if let egui::Shape::Text(t) = &s.shape {
                found.push(Text { text: t.galley.text().into(), at: t.galley.rect.translate(t.pos.to_vec2()), clip: s.clip_rect });
            }
        }
        found
    }
    /// Every plain rectangle on screen.
    fn blocks(&self, b: &mut Bridge) -> Vec<Block> {
        self.rest(b);
        self.shapes(b, vec![]).into_iter().filter_map(|s| match s.shape {
            egui::Shape::Rect(r) => Some(Block { at: r.rect, fill: r.fill, edge: r.stroke.color }),
            _ => None,
        }).collect()
    }
    /// A few frames, so sizes and animations come to rest.
    fn rest(&self, b: &mut Bridge) -> Vec<Text> {
        for _ in 0..4 { self.frame(b, vec![]); }
        self.frame(b, vec![])
    }
}

impl Screen {
    fn new(size: egui::Vec2) -> Screen { Screen { ctx: egui::Context::default(), size } }
    /// Clicks a point the way a mouse does: move, press, release.
    fn click(&self, b: &mut Bridge, at: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        self.frame(b, vec![egui::Event::PointerMoved(at)]);
        self.frame(b, vec![button(true)]);
        self.frame(b, vec![button(false)]);
    }
    fn click_text(&self, b: &mut Bridge, text: &str) {
        let t = self.rest(b);
        let t = t.iter().find(|t| t.text == text).unwrap_or_else(|| panic!("{text} is not on screen"));
        self.click(b, t.at.center());
    }
    fn press(&self, b: &mut Bridge, s: egui::KeyboardShortcut) {
        self.frame(b, vec![egui::Event::Key { key: s.logical_key, physical_key: None, pressed: true, repeat: false, modifiers: s.modifiers }]);
    }
}

#[test]
fn panels_sit_where_people_look_for_them() {
    let d = dir("places");
    let _config = config();
    for n in ["a.png", "b.png", "c.png"] { picture(&d.join(n)) }
    let s = Screen::new(vec2(1920.0, 1040.0));
    let mut b = Bridge::new(&s.ctx, Some(d.clone()));
    let t = s.rest(&mut b);
    let find = |name: &str| t.iter().find(|t| t.text == name).unwrap_or_else(|| panic!("{name} is missing")).at.min;
    let folder = d.file_name().unwrap().to_str().unwrap();
    let header = t.iter().filter(|t| t.text == folder).map(|t| t.at.min).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    let (left, right) = (find("Collections"), find("Preview"));
    assert!(find("File").y < find("Name").y && find("Name").y < header.y, "menus, then one row, then the folder's tab");
    assert!(left.x < find("Filter").x && find("Favorites").y < left.y);
    assert!(left.x < header.x && header.x < right.x && right.y < find("Metadata").y);
    let count = find("3 items");
    assert!(count.x > left.x + 100.0 && count.x < right.x && count.y > 1000.0, "the item count belongs to the middle column");
    assert_eq!(b.columns, 3);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn stars_checkboxes_and_shortcuts_work_from_the_window() {
    let d = dir("clicks");
    let _config = config();
    for n in ["a.png", "b.jpg"] { picture(&d.join(n)) }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = Bridge::new(&s.ctx, Some(d.clone()));
    settle(&mut b);

    s.click_text(&mut b, "a.png");
    assert_eq!(b.current().unwrap().name, "a.png");
    // The row above the name is: clear or reject, then five stars.
    let names = s.rest(&mut b).into_iter().filter(|t| t.text == "a.png").map(|t| t.at);
    let name = names.min_by(|a, b| a.min.x.total_cmp(&b.min.x)).expect("the name under the thumbnail");
    s.click(&mut b, pos2(name.min.x + 10.0 + 4.0 * 20.0, name.min.y - 11.0));
    settle(&mut b);
    assert_eq!(b.tags_of(&d.join("a.png")).rating, 4);
    assert_eq!(b.tags_of(&d.join("b.jpg")).rating, 0);
    assert_eq!(image::open(d.join("a.png")).unwrap().width(), 360, "a tagged picture still opens");

    s.click_text(&mut b, "JPEG image");
    assert_eq!(b.shown.len(), 1);
    s.click_text(&mut b, "JPEG image");
    assert_eq!(b.shown.len(), 2);

    for (menu, inside) in [("File", "New folder…"), ("Edit", "Select none"), ("View", "Refresh"), ("Label", "3 stars"), ("Tools", "Batch rename…"), ("Window", "Minimize"), ("Help", "Keyboard shortcuts")] {
        s.click_text(&mut b, menu);
        assert!(s.rest(&mut b).iter().any(|t| t.text == inside), "{menu} has no {inside}");
        s.click_text(&mut b, menu);
    }

    s.press(&mut b, shortcut::SELECT_ALL);
    assert_eq!(b.selected.len(), 2);
    s.press(&mut b, shortcut::BIN);
    assert_eq!(b.dialog, Dialog::Bin, "asks before moving anything");
    s.rest(&mut b);
    s.click_text(&mut b, "Cancel");
    assert!(b.dialog == Dialog::None && d.join("a.png").exists());

    for v in [View::Details, View::List, View::Thumbnails] {
        b.act(Act::View(v));
        assert!(s.rest(&mut b).iter().any(|t| t.text == "a.png"), "{v:?}");
    }
    b.act(Act::NewFolder("Picks".into()));
    assert!(d.join("Picks").is_dir() && b.current().unwrap().name == "Picks");
    b.act(Act::NewFolder("Picks".into()));
    assert!(b.message.contains("already exists"));
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn selected_files_get_an_outline_and_no_fill() {
    let d = dir("outline");
    let _config = config();
    for n in ["a.png", "b.png", "c.png"] { picture(&d.join(n)) }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = Bridge::new(&s.ctx, Some(d.clone()));
    settle(&mut b);
    // Let the properties appear once first, so the columns have their final width.
    b.act(Act::Pick(0));
    s.rest(&mut b);
    for v in [View::Thumbnails, View::Details, View::List] {
        b.act(Act::View(v));
        b.act(Act::SelectNone);
        // Only the middle column: the side panels change with the selection.
        let fills = |all: &[Block]| all.iter().filter(|r| r.fill.a() > 0 && r.at.min.x > 205.0 && r.at.max.x < 975.0 && r.at.min.y > 100.0 && r.at.max.y < 820.0)
            .map(|r| (r.at, r.fill)).collect::<Vec<_>>();
        let gold = |all: &[Block]| all.iter().filter(|r| r.edge == color::GOLD).map(|r| r.at).collect::<Vec<_>>();
        let plain = s.blocks(&mut b);
        b.act(Act::Pick(0));
        b.act(Act::Click(1, egui::Modifiers::COMMAND));
        let picked = s.blocks(&mut b);
        assert_eq!(fills(&plain), fills(&picked), "{v:?}: selecting changed a fill");
        assert!(gold(&plain).is_empty() && gold(&picked).len() == 2, "{v:?}: each selected file has its own outline");
        if v == View::Thumbnails {
            let cell = gold(&picked)[0];
            assert!((cell.width() - cell.height()).abs() < 0.1, "around the picture, not the name");
            assert!(fills(&plain).contains(&(cell, color::SURFACE)));
        }
    }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_kept_filter_survives_a_folder_change() {
    let d = dir("keep");
    let _config = config();
    fs::create_dir(d.join("sub")).unwrap();
    for n in ["a.png", "sub/b.png", "sub/c.jpg"] { picture(&d.join(n)) }
    let mut b = Bridge::new(&egui::Context::default(), Some(d.clone()));
    for (keep, shown) in [(true, 1), (false, 2)] {
        b.keep_filter = keep;
        if b.filter.is_empty() { b.filter.toggle(Facet::Type, "PNG image") }
        b.act(Act::Go(Place::Folder(d.join("sub"))));
        assert_eq!(b.shown.len(), shown);
        b.act(Act::Back);
    }
    assert_eq!(b.library.recent[..2], [d.clone(), d.join("sub")]);
    fs::remove_dir_all(d).unwrap();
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
        let s = Screen::new(size);
        let mut b = Bridge::new(&s.ctx, Some(d.clone()));
        let fixed = |t: &[Text]| ["Favorites", "Folders", "Collections", "Preview", "Metadata", "Keywords", "Reject"].map(|name| {
            // "Keywords" is also a filter group, further left.
            let t = t.iter().filter(|t| t.text == name).max_by(|a, b| a.at.min.x.total_cmp(&b.at.min.x)).unwrap_or_else(|| panic!("{name} is missing"));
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

#[test]
fn filter_and_metadata_panels_say_what_the_file_says() {
    let d = dir("panels");
    let _config = config();
    picture(&d.join("a.png"));
    fs::write(d.join("b.txt"), "hello").unwrap();
    let s = Screen::new(vec2(1360.0, 1800.0));
    let mut b = Bridge::new(&s.ctx, Some(d.clone()));
    settle(&mut b);
    let start = Instant::now();
    while b.facts.len() < 2 {
        b.collect_tags();
        assert!(start.elapsed() < WAIT, "headers never read");
        std::thread::sleep(Duration::from_millis(5));
    }
    b.act(Act::Pick(0));
    let t = s.rest(&mut b);
    let mut last = 0.0;
    for name in ["Labels", "Ratings", "File type", "Keywords", "Copyright", "Date created", "Date modified", "Orientation", "Aspect ratio"] {
        let y = t.iter().find(|t| t.text == name && t.at.max.x < 210.0).unwrap_or_else(|| panic!("{name} is missing")).at.min.y;
        assert!(y > last, "{name} is out of order");
        last = y;
    }
    let (name, count) = (t.iter().find(|t| t.text == "PNG image" && t.at.max.x < 210.0).unwrap().at, t.iter().find(|t| t.text == "(1)").unwrap().at);
    assert!((0.0..12.0).contains(&(count.min.x - name.max.x)), "the count follows the name");
    assert!(name.min.x > t.iter().find(|t| t.text == "File type").unwrap().at.min.x + 15.0, "rows are indented");
    for text in ["360 × 240", "360 × 240 pixels", "8 bits per channel", "RGB"] { assert!(t.iter().any(|t| t.text == text), "{text} is missing") }
    assert!(t.iter().filter(|t| t.text == "–").count() >= 6, "unknown camera values are dashes");
    assert!(!t.iter().any(|t| ["Camera", "In inches", "Resolution"].contains(&t.text.as_str())), "unknown details are left out");

    s.click_text(&mut b, "Copyright");
    assert!(s.rest(&mut b).iter().any(|t| t.text == "None here"));
    b.filter.toggle(Facet::Orientation, "Landscape");
    b.refilter();
    assert_eq!(b.shown.len(), 1);
    fs::remove_dir_all(d).unwrap();
}

/// Lets the background work arrive until `ok`, as frames would. Never refreshes.
fn until(b: &mut Bridge, what: &str, ok: impl Fn(&mut Bridge) -> bool) {
    let start = Instant::now();
    loop {
        b.thumbs.update(&egui::Context::default());
        b.collect_news();
        b.collect_tags();
        if ok(b) { println!("{what}: {:?}", start.elapsed()); return }
        assert!(start.elapsed() < WAIT, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}
/// The same for a fixed time, checking that `ok` holds all along.
fn throughout(b: &mut Bridge, what: &str, ok: impl Fn(&mut Bridge) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(2600) { until(b, "", |_| true); assert!(ok(b), "{what}"); std::thread::sleep(Duration::from_millis(20)) }
}
fn names(b: &Bridge) -> Vec<&str> { b.shown.iter().map(|&i| b.entries[i].name.as_str()).collect() }

#[test]
fn changes_by_other_apps_show_up_by_themselves() {
    let d = dir("outside");
    let _config = config();
    for n in ["b.jpg", "c.png"] { picture(&d.join(n)) }
    fs::write(d.join("d.psd"), "8BPS").unwrap();
    // The rating as an attribute, the way other apps write it.
    let jpg = fs::read(d.join("b.jpg")).unwrap();
    let rated = |r: char| {
        let xmp = format!("http://ns.adobe.com/xap/1.0/\0<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmp:Rating=\"{r}\"/></rdf:RDF></x:xmpmeta>");
        [&jpg[..2], &[0xFF, 0xE1], &(xmp.len() as u16 + 2).to_be_bytes(), xmp.as_bytes(), &jpg[2..]].concat()
    };
    fs::write(d.join("b.jpg"), rated('2')).unwrap();
    let mut b = Bridge::new(&egui::Context::default(), Some(d.clone()));
    settle(&mut b);
    assert_eq!(b.tags_of(&d.join("b.jpg")).rating, 2);
    b.act(Act::Pick(1));
    b.act(Act::Ask(Dialog::Rename));
    b.rename.pattern = "half typed".into();
    b.new_folder = "Pi".into();

    let rate = |n: &str, r| bridgecraft_core::meta::write(&d.join(n), &Change { rating: Some(r), ..Default::default() }).unwrap();
    fs::write(d.join("b.jpg"), rated('5')).unwrap(); // the same size as before
    rate("c.png", 3);
    rate("d.psd", 4); // in a sidecar
    until(&mut b, "outside ratings", |b| ["b.jpg", "c.png", "d.psd"].map(|n| b.tags_of(&d.join(n)).rating) == [5, 3, 4]);

    picture(&d.join("a.png"));
    until(&mut b, "a new file", |b| names(b) == ["a.png", "b.jpg", "c.png", "d.psd"]);
    until(&mut b, "its details", |b| b.facts.get(&d.join("a.png")).is_some_and(|f| f.size == Some([360, 240])));
    assert_eq!(b.current().unwrap().name, "c.png", "the cursor follows its file");
    fs::remove_file(d.join("b.jpg")).unwrap();
    fs::remove_file(d.join("d.psd.xmp")).unwrap();
    until(&mut b, "a removed file and sidecar", |b| names(b) == ["a.png", "c.png", "d.psd"] && b.tags_of(&d.join("d.psd")).rating == 0);
    fs::rename(d.join("a.png"), d.join("z.png")).unwrap();
    until(&mut b, "a renamed file", |b| names(b) == ["c.png", "d.psd", "z.png"]);
    assert_eq!((b.current().unwrap().name.as_str(), b.selected.len()), ("c.png", 1));
    assert_eq!((b.dialog, b.rename.pattern.as_str(), b.new_folder.as_str()), (Dialog::Rename, "half typed", "Pi"));

    // Reviewing goes on when a file comes or goes.
    b.act(Act::Ask(Dialog::None));
    b.act(Act::Review(true));
    fs::remove_file(d.join("d.psd")).unwrap();
    until(&mut b, "one gone during review", |b| names(b) == ["c.png", "z.png"]);
    assert!(b.review && b.current().unwrap().name == "c.png");
    fs::remove_file(d.join("c.png")).unwrap();
    until(&mut b, "the reviewed one gone", |b| names(b) == ["z.png"]);
    assert!(b.review && b.current().unwrap().name == "z.png");

    b.act(Act::NewCollection("Outside".into()));
    b.act(Act::Go(Place::Collection("Outside".into())));
    rate("z.png", 1);
    until(&mut b, "a rating in a collection", |b| b.tags_of(&d.join("z.png")).rating == 1);
    b.act(Act::DeleteCollection("Outside".into()));
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_file_caught_mid_save_keeps_its_stars_and_picture() {
    let d = dir("halfway");
    let _config = config();
    let files = ["a.jpg", "b.png"].map(|n| d.join(n));
    let rate = |p: &Path, r| bridgecraft_core::meta::write(p, &Change { rating: Some(r), ..Default::default() }).unwrap();
    for p in &files { picture(p); rate(p, 4) }
    let whole = files.each_ref().map(|p| { rate(p, 5); let b = fs::read(p).unwrap(); rate(p, 4); b });
    let mut b = Bridge::new(&egui::Context::default(), Some(d.clone()));
    settle(&mut b);
    let ready = |b: &mut Bridge| files.iter().all(|p| matches!(b.thumbs.get(p, THUMB), Pic::Ready(_)));
    until(&mut b, "pictures", ready);

    for (p, all) in files.iter().zip(&whole) { fs::write(p, &all[..40]).unwrap() }
    throughout(&mut b, "halfway through a save", |b| ready(b) && b.message.is_empty() && names(b).len() == 2 && files.iter().all(|p| b.tags_of(p).rating == 4));
    // Some apps delete the file first.
    fs::remove_file(&files[0]).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    for (p, all) in files.iter().zip(&whole) { fs::write(p, all).unwrap() }
    until(&mut b, "saved", |b| files.iter().all(|p| b.tags_of(p).rating == 5));
    assert!(ready(&mut b));

    // A different picture under the same name replaces the one shown.
    let id = |b: &mut Bridge| if let Pic::Ready(t) = b.thumbs.get(&files[1], THUMB) { Some(t.resolution()) } else { None };
    image::RgbImage::new(100, 300).save(&files[1]).unwrap();
    until(&mut b, "a new picture", |b| { assert!(ready(b), "never blank"); id(b) == Some([120, 360]) || id(b) == Some([100, 300]) });
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn our_own_edits_win_and_then_all_is_quiet() {
    let d = dir("own");
    let _config = config();
    let p = d.join("a.jpg");
    picture(&p);
    let ctx = egui::Context::default();
    let repaints = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = repaints.clone();
    let count = move || repaints.load(std::sync::atomic::Ordering::SeqCst);
    ctx.set_request_repaint_callback(move |_| { counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst); });
    let mut b = Bridge::new(&ctx, Some(d.clone()));
    settle(&mut b);
    until(&mut b, "picture", |b| matches!(b.thumbs.get(&p, THUMB), Pic::Ready(_)));
    let shown = |b: &mut Bridge| if let Pic::Ready(t) = b.thumbs.get(&p, THUMB) { Some(t.id()) } else { None };
    let before = shown(&mut b);

    b.act(Act::Pick(0));
    b.act(Act::Tag(Edit::Rating(4)));
    settle(&mut b);
    // A read that began before the edit was saved, but arrives after it.
    b.tagger.reports.tags.send(Done { path: p.clone(), ticket: 0, result: Ok(Default::default()), wrote: false, stamps: None }).unwrap();
    throughout(&mut b, "an old read must not undo the edit", |b| b.tags_of(&p).rating == 4);
    assert_eq!(shown(&mut b), before, "tagging doesn't decode the picture again");

    // Another app's label and our rating, at about the same time.
    bridgecraft_core::meta::write(&p, &Change { label: Some("Red".into()), ..Default::default() }).unwrap();
    b.act(Act::Tag(Edit::Rating(2)));
    until(&mut b, "both changes", |b| b.tags_of(&p).rating == 2 && b.tags_of(&p).label == "Red");
    throughout(&mut b, "both stay", |b| b.tags_of(&p).rating == 2 && b.tags_of(&p).label == "Red");

    let quiet = count();
    throughout(&mut b, "nothing changed", |_| true);
    assert_eq!(count(), quiet, "no repaints while nothing changes");
    fs::remove_dir_all(d).unwrap();
}
