//! Searching by what's in photos, with a tiny model of our own that only knows colors. Nothing here uses the network.
use super::*;
use crate::sight::{Eyes, Reader, Source, Stage};
use bridgecraft_sight::ModelFile;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

const SEES: &[u8] = b"see see see see ";
const READS: &[u8] = b"read read ";
const FILES: [ModelFile; 2] = [
    ModelFile { name: "sees", len: 16, sha256: "9762a1f28f7e9947412e0ba5b0021f9d1ade87e43da1a32f7ef009f19cfecc00" },
    ModelFile { name: "reads", len: 10, sha256: "4bc47ba9ba586b1d2f27b1e96b29c987932664240838f2bfff21e97bb6abab40" },
];

/// How many photos were looked at, in the test on this thread or on one it started.
static LOOKED: AtomicUsize = AtomicUsize::new(0);
/// Tests that count those run one after the other.
static TURN: Mutex<()> = Mutex::new(());
fn turn() -> std::sync::MutexGuard<'static, ()> { TURN.lock().unwrap_or_else(|e| e.into_inner()) }

struct Colors;
impl Eyes for Colors {
    /// Red, green and blue are directions of their own, and most of a photo is something else, as with the real one.
    fn look(&self, photo: &image::RgbaImage) -> io::Result<Vec<f32>> {
        LOOKED.fetch_add(1, SeqCst);
        let p = photo.get_pixel(photo.width() / 2, photo.height() / 2);
        let mut v = vec![0.0; 768];
        for i in 0..3 { v[i] = p[i] as f32 / 255.0 * 0.15 }
        v[700] = 1.0;
        Ok(v)
    }
}
impl Reader for Colors {
    fn read(&self, words: &str) -> io::Result<Vec<f32>> {
        if words == "strange" { return Err(io::Error::new(io::ErrorKind::InvalidData, "nothing useful")) }
        let mut v = vec![0.0; 768];
        v[["red", "green", "blue"].iter().position(|c| *c == words).unwrap_or(9)] = 1.0;
        Ok(v)
    }
}

type Asked = Arc<Mutex<Vec<(String, u64)>>>;
/// Gives out the files. `most` is how much it gives each time before it is cut off.
fn source(most: usize, sees: &'static [u8]) -> (Asked, Source) {
    let asked = Asked::default();
    let log = asked.clone();
    (asked, Source {
        files: FILES.into(),
        fetch: Arc::new(move |url, from, each| {
            let name = url.rsplit('/').next().unwrap();
            log.lock().unwrap().push((name.into(), from));
            let left = &if name == "sees" { sees } else { READS }[from as usize..];
            each(&left[..most.min(left.len())])?;
            if left.len() > most { Err("cut off".into()) } else { Ok(()) }
        }),
        eyes: |_| Ok(Box::new(Colors)), reader: |_| Ok(Box::new(Colors)),
    })
}

fn color(p: &Path, c: [u8; 3]) { image::RgbImage::from_pixel(60, 40, image::Rgb(c)).save(p).unwrap() }
fn photos() -> Scratch {
    let d = scratch();
    for (n, c) in [("a.png", [0, 0, 250]), ("b.png", [180, 0, 0]), ("c.png", [250, 0, 0]), ("d.png", [0, 0, 0])] { color(&d.join(n), c) }
    d
}
fn start(s: &Screen, d: &Path, home: &Path, sight: Source) -> Bridge {
    let mut b = Bridge::new(&s.ctx, Setup { start: Some(d.into()), home: home.into(), config: home.join("config"), thumbnails: None, web: no_web(), drives: Arc::new(NoDrives), updates: updates::none(), sight });
    settle(&mut b);
    b
}
fn ready(b: &mut Bridge) {
    b.act(Act::Sight(true));
    until(b, "the download", |b| b.sight.stage() != Stage::Fetching);
    assert_eq!(b.sight.stage(), Stage::Ready);
}
/// Until every photo here was looked at.
fn looked(b: &mut Bridge, n: usize) { until(b, "all looked at", |b| { b.collect_sight(); b.sight.looked() == (n, n) }) }
fn search(b: &mut Bridge, words: &str, want: &[&str]) {
    b.sight.on = true;
    b.sight.words = words.into();
    // Nothing is shown while it still looks, either.
    until(b, words, |b| { b.collect_sight(); b.sight.answered && names(b) == want });
}
/// Every byte of every file below a folder.
fn all_below(d: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let Ok(all) = fs::read_dir(d) else { return vec![] };
    all.map(|f| f.unwrap().path()).flat_map(|p| if p.is_dir() { all_below(&p) } else { vec![(p.clone(), fs::read(&p).unwrap())] }).collect()
}

#[test]
fn off_means_no_download_and_no_look_at_any_photo() {
    let _turn = turn();
    let (d, home, s) = (photos(), scratch(), Screen::new(vec2(1300.0, 800.0)));
    let (asked, source) = source(99, SEES);
    let mut b = start(&s, &d, &home, source);
    let before = LOOKED.load(SeqCst);
    b.act(Act::Ask(Dialog::Sight));
    let text = s.rest(&mut b).into_iter().map(|t| t.text).collect::<Vec<_>>().join("\n");
    assert!(text.contains("It needs a download of") && text.contains("No photo leaves it"), "{text}");
    s.click_text(&mut b, "Cancel");
    s.rest(&mut b);
    assert!(asked.lock().unwrap().is_empty() && b.sight.stage() == Stage::Off && LOOKED.load(SeqCst) == before);
    assert!(!home.join("config/photo-search").exists());
}

#[test]
fn the_photos_that_fit_come_best_first() {
    let _turn = turn();
    let (d, home, s) = (photos(), scratch(), Screen::new(vec2(1300.0, 800.0)));
    let mut b = start(&s, &d, &home, source(99, SEES).1);
    b.act(Act::Ask(Dialog::Sight));
    s.click_text(&mut b, "Turn on and download");
    until(&mut b, "the download", |b| b.sight.is_ready());
    looked(&mut b, 4);
    search(&mut b, "red", &["c.png", "b.png"]);
    assert!(!b.can_arrange(), "the best come first, so there is no order to drag them into");
    search(&mut b, "blue", &["a.png"]);
    // Other filters count as well.
    b.files.filter.text = "zzz".into();
    b.files.refilter();
    assert!(names(&b).is_empty());
    b.files.filter.text.clear();
    search(&mut b, "a submarine", &[]);
    assert!(s.rest(&mut b).iter().any(|t| t.text == "No photo here seems to show that"));
    b.clear_filter();
    until(&mut b, "all files again", |b| { b.collect_sight(); names(b).len() == 4 });
    // What was typed isn't kept anywhere.
    search(&mut b, "green", &[]);
    until(&mut b, "saved", |_| !all_below(&home.join("config/photo-search/photos")).is_empty());
    for (p, bytes) in all_below(&home) { assert!(!bytes.windows(5).any(|w| w == b"green"), "{}", p.display()) }
}

#[test]
fn each_photo_is_looked_at_once_until_it_changes() {
    let _turn = turn();
    let (d, home, s) = (photos(), scratch(), Screen::new(vec2(1300.0, 800.0)));
    let mut b = start(&s, &d, &home, source(99, SEES).1);
    ready(&mut b);
    let before = LOOKED.load(SeqCst);
    looked(&mut b, 4);
    assert_eq!(LOOKED.load(SeqCst) - before, 4);
    // Tags of our own leave the picture as it was.
    b.act(Act::SelectAll);
    b.act(Act::Tag(bridgecraft_core::meta::Edit::Rating(3)));
    settle(&mut b);
    b.act(Act::Refresh);
    settle(&mut b);
    looked(&mut b, 4);
    // The numbers of all four before the stars, and after.
    let saved = || all_below(&home.join("config/photo-search/photos")).iter().map(|f| f.1.len() / 800).sum::<usize>();
    until(&mut b, "saved, also while it stays open", |_| saved() == 8);
    drop(b);
    let (asked, source) = source(99, SEES);
    let mut b = start(&s, &d, &home, source);
    assert!(b.sight.is_ready(), "it stays on");
    looked(&mut b, 4);
    assert_eq!((LOOKED.load(SeqCst) - before, asked.lock().unwrap().len()), (4, 0), "nothing twice");
    color(&d.join("a.png"), [255, 0, 0]);
    b.act(Act::Refresh);
    settle(&mut b);
    search(&mut b, "red", &["a.png", "c.png", "b.png"]);
    assert_eq!(LOOKED.load(SeqCst) - before, 5);
}

#[test]
fn a_download_that_was_cut_off_goes_on_where_it_was() {
    let (d, home, s) = (photos(), scratch(), Screen::new(vec2(1300.0, 800.0)));
    let (asked, source) = source(7, SEES);
    let mut b = start(&s, &d, &home, source);
    ready(&mut b);
    let of = |n: &str, from| (n.to_owned(), from);
    assert_eq!(*asked.lock().unwrap(), [of("sees", 0), of("sees", 7), of("sees", 14), of("reads", 0), of("reads", 7)]);
    let model = home.join("config/photo-search/model");
    assert_eq!((fs::read(model.join("sees")).unwrap(), fs::read(model.join("reads")).unwrap()), (SEES.to_vec(), READS.to_vec()));
}

#[test]
fn another_file_than_ours_is_never_used() {
    let (d, home, s) = (photos(), scratch(), Screen::new(vec2(1300.0, 800.0)));
    for wrong in [&b"see see see sea "[..], b"see see see see and more"] {
        let mut b = start(&s, &d, &home, source(99, wrong).1);
        b.act(Act::Sight(true));
        until(&mut b, "an end", |b| b.sight.stage() != Stage::Fetching);
        assert_eq!(b.sight.stage(), Stage::Stopped("the download was damaged. Try again".into()));
        assert!(!home.join("config/photo-search/model/sees").exists());
        b.act(Act::Ask(Dialog::Sight));
        assert!(s.rest(&mut b).iter().any(|t| t.text == "Go on with the download"));
        // The wrong bytes don't stay, so that another try can work.
        assert_eq!(fs::metadata(home.join("config/photo-search/model/sees.part")).unwrap().len(), 0);
    }
}

#[test]
fn photos_like_one_are_found() {
    let _turn = turn();
    let (d, home, s) = (photos(), scratch(), Screen::new(vec2(1300.0, 800.0)));
    let mut b = start(&s, &d, &home, source(99, SEES).1);
    assert!(!Command::Similar.enabled(&b), "not before it is on");
    ready(&mut b);
    // Even before its turn has come.
    let at = names(&b).iter().position(|n| *n == "c.png").unwrap();
    b.act(Act::Click(at, Default::default()));
    b.act(Act::Similar);
    until(&mut b, "those like it", |b| { b.collect_sight(); b.sight.looked() == (4, 4) && names(b).first() == Some(&"c.png") });
    assert_eq!(names(&b)[1], "b.png", "the most alike first");
    assert!(s.rest(&mut b).iter().any(|t| t.text == "Similar to c.png"));
    search(&mut b, "blue", &["a.png"]);
    b.sight.words.clear();
    until(&mut b, "all files, because typing ended it", |b| { b.collect_sight(); names(b) == ["a.png", "b.png", "c.png", "d.png"] });
}

#[test]
fn turning_it_off_deletes_all_of_it() {
    let _turn = turn();
    let (d, home, s) = (photos(), scratch(), Screen::new(vec2(1300.0, 800.0)));
    let mut b = start(&s, &d, &home, source(99, SEES).1);
    ready(&mut b);
    looked(&mut b, 4);
    search(&mut b, "red", &["c.png", "b.png"]);
    until(&mut b, "saved", |_| !all_below(&home.join("config/photo-search/photos")).is_empty());
    b.act(Act::Ask(Dialog::Sight));
    s.click_text(&mut b, "Turn off and delete the download");
    throughout(&mut b, "it stays away", |b| { b.collect_sight(); !home.join("config/photo-search").exists() && names(b).len() == 4 && b.sight.stage() == Stage::Off });
}

/// The download is large, so nothing but wrong files is a reason to delete it.
#[test]
fn only_wrong_files_are_deleted() {
    let _turn = turn();
    let (d, home, s) = (photos(), scratch(), Screen::new(vec2(1300.0, 800.0)));
    let mut b = start(&s, &d, &home, source(99, SEES).1);
    ready(&mut b);
    looked(&mut b, 4);
    b.sight.on = true;
    search(&mut b, "strange", &[]);
    search(&mut b, "blue", &["a.png"]);
    let model = home.join("config/photo-search/model");
    assert!(b.sight.is_ready() && model.join("sees").is_file() && model.join("reads").is_file());
    let files: Vec<_> = FILES.into();
    assert!(!crate::sight::model::remove_wrong(&model, &files));
    fs::write(model.join("sees"), "see see see sea ").unwrap();
    assert!(crate::sight::model::remove_wrong(&model, &files) && !model.join("sees").exists() && model.join("reads").is_file());
}

#[test]
fn turning_it_off_during_the_download_leaves_nothing() {
    static GO_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let (d, home, s) = (photos(), scratch(), Screen::new(vec2(1300.0, 800.0)));
    let (asked, mut slow) = source(99, SEES);
    let all = slow.fetch.clone();
    slow.fetch = Arc::new(move |url, from, each| { all(url, from, each)?; while !GO_ON.load(SeqCst) { std::thread::sleep(std::time::Duration::from_millis(2)) } Ok(()) });
    let mut b = start(&s, &d, &home, slow);
    b.act(Act::Sight(true));
    until(&mut b, "it began", |_| !asked.lock().unwrap().is_empty());
    b.act(Act::Sight(false));
    GO_ON.store(true, SeqCst);
    until(&mut b, "all is gone", |_| !home.join("config/photo-search").exists());
    throughout(&mut b, "it stays away", |b| !home.join("config/photo-search").exists() && b.sight.stage() == Stage::Off);
}

#[test]
fn the_search_box_changes_between_names_and_photos() {
    let _turn = turn();
    let (d, home, s) = (photos(), scratch(), Screen::new(vec2(1300.0, 800.0)));
    let mut b = start(&s, &d, &home, source(99, SEES).1);
    ready(&mut b);
    looked(&mut b, 4);
    assert!(s.rest(&mut b).iter().any(|t| t.text == "Find in this view"));
    b.sight.on = true;
    assert!(s.rest(&mut b).iter().any(|t| t.text == "What's in the photo?"));
    search(&mut b, "blue", &["a.png"]);
    // Another folder begins without the words, as with a name.
    let other = scratch();
    b.act(Act::Go(bridgecraft_core::library::Place::Folder(other.to_path_buf())));
    until(&mut b, "the other folder", |b| { b.collect_sight(); b.files.entries.is_empty() });
    assert!(b.sight.words.is_empty() && b.sight.on);
}
