//! The computer and its drives, with made-up ones. Some hang until they are let go.
use super::*;
use bridgecraft_core::drives::{About, Source, COMPUTER};
use bridgecraft_core::link::{Request, Show};
use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex};

#[derive(Default)]
struct Made { waited: Mutex<usize>, drives: Mutex<Vec<(PathBuf, Option<&'static str>)>>, stuck: Mutex<HashSet<PathBuf>>, freed: Condvar }
impl Made {
    fn free(&self) { self.stuck.lock().unwrap().clear(); self.freed.notify_all() }
}
impl Source for Made {
    fn roots(&self) -> Vec<PathBuf> { self.drives.lock().unwrap().iter().map(|d| d.0.clone()).collect() }
    fn about(&self, root: &Path) -> Option<About> {
        let mut stuck = self.stuck.lock().unwrap();
        if stuck.contains(root) { *self.waited.lock().unwrap() += 1 }
        while stuck.contains(root) { stuck = self.freed.wait(stuck).unwrap() }
        drop(stuck);
        let name = self.drives.lock().unwrap().iter().find(|d| d.0 == root)?.1?;
        Some(About { name: name.into(), kind: "Drive" })
    }
}

struct Desk { s: Screen, b: Bridge, made: Arc<Made>, d: Scratch, _home: Scratch }
/// Four folders stand in for drives. "one" and "two" work, "empty" isn't ready and "slow" hangs.
fn desk() -> Desk {
    let (d, home) = (scratch(), scratch());
    for n in ["one", "two", "empty", "slow"] { fs::create_dir_all(d.join(n).join("sub")).unwrap() }
    picture(&d.join("one/a.jpg"));
    let made = Arc::new(Made::default());
    *made.drives.lock().unwrap() = [("empty", None), ("one", Some("Work Drive")), ("slow", Some("Shared")), ("two", Some(""))].map(|(n, name)| (d.join(n), name)).into();
    made.stuck.lock().unwrap().insert(d.join("slow"));
    let s = Screen::new(vec2(1360.0, 860.0));
    let drives: Arc<dyn Source> = made.clone();
    let mut b = Bridge::new(&s.ctx, Setup { start: Some(d.join("one")), home: home.to_path_buf(), config: home.join("config"), thumbnails: None, web: no_web(), drives, updates: updates::none(), sight: crate::sight::Source::real() });
    settle_files(&mut b);
    b.patience.files = Duration::from_millis(50);
    b.patience.branch = Duration::from_millis(50);
    Desk { s, b, made, d, _home: home }
}
const ALL: [&str; 4] = ["empty", "Work Drive", "slow", "two"];

impl Desk {
    fn go(&mut self, n: &str) { let to = Place::Folder(self.d.join(n)); self.b.act(Act::Go(to)) }
    fn says(&mut self, what: &str) -> bool { self.s.rest(&mut self.b).iter().any(|t| t.text.contains(what)) }
    /// At the computer, with every drive that answers having done so.
    fn at_computer(&mut self) {
        self.b.act(Act::Go(Place::Computer));
        self.s.rest(&mut self.b);
        until(&mut self.b, "names", |b| names(b) == ALL);
        until(&mut self.b, "the empty one", |b| b.files.entries.iter().any(|e| e.type_name == "Not ready"));
    }
}

#[test]
fn every_drive_can_be_reached_and_left_again() {
    let mut k = desk();
    k.s.click_text(&mut k.b, COMPUTER);
    assert!(k.b.at_computer() && k.b.files.entries.len() == 4, "from Favorites or the path");
    k.at_computer();
    k.b.act(Act::Pick(1));
    k.b.act(Act::Open);
    assert_eq!(k.b.history.place, Place::Folder(k.d.join("one")));
    until(&mut k.b, "its files", |b| names(b) == ["sub", "a.jpg"]);
    assert!(k.b.message.is_empty());
    k.go("one/sub");
    k.b.act(Act::Up);
    k.b.act(Act::Up);
    assert!(k.b.at_computer(), "above a drive");
    assert!(!Command::Up.enabled(&k.b));
    k.b.act(Act::Up);
    k.b.act(Act::Back);
    assert_eq!(k.b.history.place, Place::Folder(k.d.join("one")));
    k.b.act(Act::Forward);
    assert!(k.b.at_computer());
    assert!(!k.b.library.recent.contains(&k.d.to_path_buf()) && k.b.library.recent[0] == k.d.join("one"));
    // The path starts with the computer, and goes on with the drive.
    k.go("one/sub");
    let t = k.s.rest(&mut k.b);
    let row = t.iter().find(|t| t.text == "›").unwrap().at.center().y;
    let path: Vec<_> = t.iter().filter(|t| (t.at.center().y - row).abs() < 8.0 && t.text != "›" && t.at.min.x < 600.0).map(|t| t.text.as_str()).collect();
    assert_eq!(path, [COMPUTER, "one", "sub"]);
}

#[test]
fn the_top_of_everything_leads_to_the_computer() {
    let (d, home) = (scratch(), scratch());
    let mut b = open(&egui::Context::default(), &d, &home);
    for _ in 0..d.components().count() + 2 { b.act(Act::Up) }
    assert!(b.at_computer() && b.files.entries.is_empty());
}

#[test]
fn a_drive_that_hangs_or_is_empty_never_stops_the_window() {
    let mut k = desk();
    let start = Instant::now();
    k.at_computer();
    k.go("slow");
    assert!(names(&k.b).is_empty() && k.says("Opening"));
    assert!(![Command::NewFolder, Command::Bin, Command::Review].iter().any(|c| c.enabled(&k.b)));
    // Coming back again and again doesn't start another thread each time.
    for _ in 0..5 { k.b.act(Act::Up); assert_eq!(names(&k.b), ALL); k.go("slow") }
    assert!(k.b.open.opening.is_some() && k.b.open.late.is_empty());
    k.go("empty");
    until(&mut k.b, "an answer", |b| b.open.opening.is_none());
    assert!(k.says("isn't ready") && !Command::NewFolder.enabled(&k.b), "{:?}", k.b.open.trouble);
    k.go("one");
    until(&mut k.b, "a drive that works", |b| names(b) == ["sub", "a.jpg"]);
    // The tree opens the slow one, and goes on without it.
    k.b.look.left_top = 1;
    assert!(k.says("Work Drive"));
    let slow = k.d.join("slow");
    assert!(k.b.branch(&slow).folders.is_empty() && !k.b.branch(&slow).note.is_empty());
    let empty = k.d.join("empty");
    until(&mut k.b, "no answer from an empty drive", |b| b.branch(&empty).note.contains("Can't"));
    assert!(start.elapsed() < WAIT, "nothing waited");
    // When it answers after all, what it says goes only where it belongs.
    k.go("slow");
    k.go("one");
    until(&mut k.b, "the open drive", |b| names(b) == ["sub", "a.jpg"]);
    k.made.free();
    throughout(&mut k.b, "a late answer", |b| names(b) == ["sub", "a.jpg"]);
    k.go("slow");
    until(&mut k.b, "the slow one", |b| names(b) == ["sub"]);
    until(&mut k.b, "its branch", |b| b.branch(&slow).folders.len() == 1);
    picture(&k.d.join("slow/new.jpg"));
    until(&mut k.b, "it is watched like any other", |b| names(b) == ["sub", "new.jpg"]);
}

#[test]
fn drives_that_come_and_go_show_up_by_themselves() {
    let mut k = desk();
    k.at_computer();
    k.b.act(Act::Pick(1));
    let card = k.d.join("card");
    fs::create_dir(&card).unwrap();
    k.made.drives.lock().unwrap().push((card.clone(), Some("Card")));
    until(&mut k.b, "a new drive", |b| b.files.entries.iter().any(|e| e.path == card));
    k.made.drives.lock().unwrap().retain(|d| !d.0.ends_with("two"));
    until(&mut k.b, "one gone", |b| !names(b).contains(&"two"));
    assert_eq!(picked(&k.b), ["Work Drive"], "the choice stays");
    k.b.look.left_top = 1;
    assert!(k.says("Work Drive") && !k.says("two"));
}

#[test]
fn nothing_can_be_done_to_a_drive() {
    let mut k = desk();
    k.b.act(Act::View(View::Map));
    k.at_computer();
    assert!(k.b.look.view == View::Thumbnails);
    k.b.act(Act::View(View::Map));
    assert!(k.b.look.view == View::Thumbnails, "there is no map of drives");
    k.b.act(Act::SelectAll);
    assert_eq!(picked(&k.b).len(), 4);
    for c in [Command::Rename, Command::Bin, Command::NewFolder, Command::Review, Command::Download, Command::TakeOut, Command::Up, Command::MapIn, Command::MapOut, Command::MapFit] { assert!(!c.enabled(&k.b), "{c:?}") }
    for a in [Act::Bin, Act::Rename, Act::NewFolder("x".into()), Act::Tag(Edit::Rating(5)), Act::Review(true), Act::TakeOut, Act::NewCollection("All".into())] { k.b.act(a) }
    assert!(!k.b.review && k.b.library.collections["All"].is_empty() && k.b.taking_back.undo.is_empty() && k.b.tagger.pending == 0);
    let mut there: Vec<_> = fs::read_dir(&*k.d).unwrap().map(|f| f.unwrap().file_name()).collect();
    there.sort();
    assert_eq!(there, ["empty", "one", "slow", "two"]);
    for v in [View::Details, View::List] { k.b.act(Act::View(v)); assert!(k.says("Not ready")) }
}

#[test]
fn an_assistant_learns_nothing_about_the_drives() {
    let mut k = desk();
    k.b.act(Act::Assistants(true));
    k.at_computer();
    k.b.act(Act::SelectAll);
    let at = bridgecraft_core::link::windows(&k._home.join("config")).pop().unwrap();
    let mut ask = |r: Request| {
        let at = at.clone();
        let asking = std::thread::spawn(move || bridgecraft_core::link::ask(&at, &r));
        while !asking.is_finished() { k.b.answer_assistants(&k.s.ctx); std::thread::sleep(Duration::from_millis(2)) }
        asking.join().unwrap()
    };
    let (s, _) = ask(Request::State).unwrap();
    assert_eq!((&s.place, s.files.len(), s.shown, s.selected.len(), s.current), (&Place::Computer, 0, 0, 0, None));
    assert!(ask(Request::Picture).unwrap_err().contains("drives"));
    assert!(ask(Request::Show(Box::new(Show { place: Some(Place::Computer), ..Default::default() }))).is_err());
}

#[test]
fn switching_hidden_files_asks_a_stuck_drive_only_once() {
    let mut k = desk();
    let slow = k.d.join("slow");
    fs::create_dir(slow.join(".secret")).unwrap();
    k.b.look.left_top = 1;
    k.b.branch(&slow);
    k.s.rest(&mut k.b);
    let before = *k.made.waited.lock().unwrap();
    for n in 0..60 { k.b.act(Act::Hidden(n % 2 == 0)); k.b.branch(&slow); }
    let more = *k.made.waited.lock().unwrap() - before;
    assert!(more <= 1, "{more} more questions");
    // What was asked with the other setting isn't shown under this one.
    for on in [true, false] {
        k.b.act(Act::Hidden(on));
        k.b.branch(&slow);
        k.made.free();
        let mut first = vec![];
        until(&mut k.b, "its branch", |b| { first.clone_from(&b.branch(&slow).folders); !first.is_empty() });
        assert_eq!(first.iter().any(|f| f.ends_with(".secret")), on);
        k.made.stuck.lock().unwrap().insert(slow.clone());
    }
    k.made.free();
}

#[test]
fn pictures_dont_say_what_a_drive_is_called() {
    let mut k = desk();
    let one = k.d.join("one");
    k.b.act(Act::Favorite(one));
    let named = |k: &mut Desk| k.s.rest(&mut k.b).iter().filter(|t| t.text.contains("Work Drive")).count();
    k.b.look.left_top = 1;
    k.s.rest(&mut k.b);
    until(&mut k.b, "its name", |b| b.sidebar.drives.list().iter().any(|d| d.label() == "Work Drive"));
    k.b.look.left_top = 0;
    assert_eq!(named(&mut k), 2, "the heading and Favorites");
    let picture = k.b.remote.pose();
    assert_eq!(named(&mut k), 0);
    drop(picture);
    assert_eq!(named(&mut k), 2);
}
