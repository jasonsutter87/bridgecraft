//! The catalog: photos that can be found and seen while their drive is away.
use super::*;
use crate::catalog::{Do, Here};

const SIZE: egui::Vec2 = vec2(1360.0, 860.0);

struct Desk { d: Scratch, s: Screen, b: Bridge, _home: Scratch }
impl Desk {
    fn drive(&self) -> PathBuf { self.d.join("drive") }
    fn away(&mut self) {
        fs::rename(self.drive(), self.d.join("unplugged")).unwrap();
        self.look(Here::Away);
    }
    fn back(&mut self) {
        fs::rename(self.d.join("unplugged"), self.drive()).unwrap();
        self.look(Here::Yes);
    }
    fn look(&mut self, wanted: Here) {
        let p = self.drive();
        until_catalog(&mut self.b, |b| { b.catalog.look_now(); b.catalog.here(&p) == Some(wanted) && !b.catalog.is_busy() });
    }
    fn says(&mut self, what: &str) -> bool { self.s.rest(&mut self.b).iter().any(|t| t.text.contains(what)) }
}

pub fn until_catalog(b: &mut Bridge, done: impl Fn(&mut Bridge) -> bool) {
    let start = Instant::now();
    loop {
        b.collect_catalog();
        b.take_opened(Duration::from_millis(5));
        b.collect_tags();
        if done(b) { return }
        assert!(start.elapsed() < WAIT, "the catalog never got there");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Three photos on a drive, one with stars, in the catalog.
fn desk() -> Desk {
    let (d, home) = (scratch(), scratch());
    let drive = d.join("drive");
    fs::create_dir_all(drive.join("trip")).unwrap();
    fs::create_dir(d.join("other")).unwrap();
    for n in ["a.png", "b.png", "trip/c.png"] { picture(&drive.join(n)) }
    meta::edit(&drive.join("a.png"), &[Edit::Rating(4)]).unwrap();
    let s = Screen::new(SIZE);
    let mut b = open(&s.ctx, &drive, &home);
    b.act(Act::Catalog(Do::Add(drive.clone())));
    until_catalog(&mut b, |b| b.catalog.files() == 3 && !b.catalog.is_busy());
    Desk { d, s, b, _home: home }
}

#[test]
fn photos_are_there_while_their_drive_isnt() {
    let mut k = desk();
    k.away();
    k.b.act(Act::Go(Place::Catalog));
    until_catalog(&mut k.b, |b| b.files.entries.len() == 3);
    assert!(k.b.files.entries.iter().all(|e| e.offline));
    assert_eq!(k.b.files.tags_of(&k.drive().join("a.png")).rating, 4);
    assert_eq!(k.b.files.facts[&k.drive().join("a.png")].size, Some([360, 240]));
    let small = k.b.catalog.picture(&k.drive().join("a.png")).cloned().unwrap();
    let start = Instant::now();
    while !matches!(k.b.thumbs.get(&small, THUMB), Pic::Ready(_)) { k.s.rest(&mut k.b); assert!(start.elapsed() < WAIT) }
    assert!(k.says("Offline"));
    k.b.files.filter.toggle(Facet::Rating, "4");
    k.b.files.refilter();
    assert_eq!(names(&k.b), ["a.png"]);
}

#[test]
fn nothing_can_be_done_to_files_that_are_away() {
    let mut k = desk();
    k.away();
    k.b.act(Act::Go(Place::Catalog));
    until_catalog(&mut k.b, |b| b.files.entries.len() == 3);
    k.b.act(Act::SelectAll);
    for c in [Command::Rename, Command::MoveFiles, Command::Bin, Command::Sharing] { assert!(!c.enabled(&k.b), "{}", c.name()) }
    k.b.act(Act::Tag(Edit::Rating(1)));
    assert!(k.b.message.contains("offline"), "{}", k.b.message);
    assert_eq!(k.b.files.tags_of(&k.drive().join("a.png")).rating, 4);
    k.b.message.clear();
    k.b.open();
    assert!(k.b.message.contains("offline"));
    // As when they are dragged to a folder.
    k.b.message.clear();
    k.b.act(Act::MoveFiles(k.d.join("other"), false));
    assert!(k.b.message.contains("offline") && !k.b.moving.is_busy());
    assert!(k.b.absent().is_empty(), "there is nothing to download");
}

#[test]
fn a_folder_that_went_away_shows_what_is_known_until_it_is_back() {
    let mut k = desk();
    let drive = k.drive();
    k.away();
    until_catalog(&mut k.b, |b| b.open.from_catalog && b.files.entries.len() == 3);
    assert!(k.b.files.entries.iter().any(|e| e.kind == Kind::Folder && e.path == drive.join("trip")));
    k.b.act(Act::Go(Place::Folder(drive.join("trip"))));
    until_catalog(&mut k.b, |b| names(b) == ["c.png"]);
    assert!(k.b.message.contains("offline") && k.b.files.entries[0].offline && !k.b.can_add_folder());
    k.back();
    until_catalog(&mut k.b, |b| !b.open.from_catalog && b.files.entries.len() == 1 && !b.files.entries[0].offline);
}

#[test]
fn changes_made_here_are_known_at_once() {
    let mut k = desk();
    let drive = k.drive();
    let saved = |b: &mut Bridge| b.tagger.pending == 0 && b.files.tags.contains_key(&drive.join("b.png"));
    until_catalog(&mut k.b, saved);
    let b = k.b.files.position(&drive.join("b.png")).unwrap();
    k.b.act(Act::Pick(b));
    k.b.act(Act::Tag(Edit::Rating(5)));
    until_catalog(&mut k.b, saved);
    assert_eq!(k.b.files.tags_of(&drive.join("b.png")).rating, 5);
    picture(&drive.join("trip/new.png"));
    k.b.act(Act::Catalog(Do::Check));
    until_catalog(&mut k.b, |b| b.catalog.files() == 4 && !b.catalog.is_busy());
    k.away();
    k.b.act(Act::Go(Place::Catalog));
    until_catalog(&mut k.b, |b| b.files.entries.len() == 4);
    assert_eq!(k.b.files.tags_of(&drive.join("b.png")).rating, 5);
}

#[test]
fn a_drive_with_another_place_is_pointed_to() {
    let mut k = desk();
    k.away();
    let now = k.d.join("unplugged");
    k.b.act(Act::Go(Place::Folder(now.clone())));
    until_catalog(&mut k.b, |b| b.files.entries.len() == 3);
    k.b.act(Act::Ask(Dialog::Catalog));
    assert!(k.says("It is “unplugged” now"));
    k.s.click_text(&mut k.b, "It is “unplugged” now");
    until_catalog(&mut k.b, |b| b.catalog.here(&now) == Some(Here::Yes) && !b.catalog.is_busy());
    assert_eq!(k.b.catalog.files(), 3);
}

#[test]
fn a_folder_is_taken_out_only_after_a_yes() {
    let mut k = desk();
    k.b.act(Act::Ask(Dialog::Catalog));
    assert!(k.says("3 files"));
    k.s.click_text(&mut k.b, "Take out…");
    assert!(!k.b.catalog.is_empty());
    k.s.click_text(&mut k.b, "Yes, take it out");
    assert!(k.b.catalog.is_empty() && k.drive().join("a.png").is_file());
}

#[test]
fn assistants_learn_nothing_about_the_catalog() {
    let mut k = desk();
    k.b.act(Act::Go(Place::Catalog));
    until_catalog(&mut k.b, |b| b.files.entries.len() == 3);
    let state = k.b.state();
    assert!(state.files.is_empty() && state.selected.is_empty(), "{state:?}");
}

#[test]
fn only_the_files_of_one_folder() {
    let mut k = desk();
    k.b.act(Act::Go(Place::Catalog));
    until_catalog(&mut k.b, |b| b.files.entries.len() == 3);
    k.b.look.left_bottom = 1;
    k.s.click_text(&mut k.b, "trip (1)");
    assert_eq!(names(&k.b), ["c.png"]);
    assert!(k.b.files.is_filtered());
    k.b.clear_filter();
    assert_eq!(k.b.files.shown.len(), 3);
}
