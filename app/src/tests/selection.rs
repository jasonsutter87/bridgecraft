//! Which files are selected, which one is current, and getting from place to place.
use super::*;
use bridgecraft_core::entry::SortBy;

const CMD: egui::Modifiers = egui::Modifiers::COMMAND;
const SHIFT: egui::Modifiers = egui::Modifiers::SHIFT;

/// Five files, a.png to e.png, the first ones smaller.
fn five() -> (Scratch, Scratch, Bridge) {
    let (d, home) = (scratch(), scratch());
    for (i, n) in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"].iter().enumerate() { fs::write(d.join(n), "x".repeat(i + 1)).unwrap() }
    let b = open(&egui::Context::default(), &d, &home);
    (d, home, b)
}

#[test]
fn clicks_select_add_and_extend() {
    let (_d, _home, mut b) = five();
    assert!(picked(&b).is_empty() && current(&b).is_empty(), "nothing at first");
    b.act(Act::Click(1, Default::default()));
    assert_eq!((picked(&b), current(&b)), (vec!["b.txt"], "b.txt"));
    b.act(Act::Click(3, SHIFT));
    assert_eq!((picked(&b), current(&b)), (vec!["b.txt", "c.txt", "d.txt"], "d.txt"));
    b.act(Act::Click(0, SHIFT));
    assert_eq!((picked(&b), current(&b)), (vec!["a.txt", "b.txt"], "a.txt"), "from the same start");
    b.act(Act::Click(4, CMD));
    assert_eq!((picked(&b), current(&b)), (vec!["a.txt", "b.txt", "e.txt"], "e.txt"));
    b.act(Act::Click(1, CMD));
    assert_eq!(picked(&b), ["a.txt", "e.txt"]);
    b.act(Act::Click(2, Default::default()));
    assert_eq!(picked(&b), ["c.txt"]);
    b.act(Act::Click(99, Default::default()));
    assert_eq!(picked(&b), ["c.txt"], "no such file");
    b.act(Act::SelectAll);
    assert_eq!((picked(&b).len(), current(&b)), (5, "c.txt"));
    b.act(Act::SelectNone);
    assert!(picked(&b).is_empty() && current(&b).is_empty());
}

#[test]
fn steps_stop_at_the_ends() {
    let (_d, _home, mut b) = five();
    b.act(Act::Step(1));
    assert_eq!(current(&b), "a.txt", "the first step selects the first file");
    for (by, now) in [(1, "b.txt"), (2, "d.txt"), (9, "e.txt"), (-1, "d.txt"), (-9, "a.txt")] {
        b.act(Act::Step(by));
        assert_eq!((current(&b), picked(&b).len()), (now, 1));
    }
}

#[test]
fn the_current_file_keeps_its_place_when_the_order_changes() {
    let (d, _home, mut b) = five();
    b.act(Act::Pick(0));
    for (by, down) in [(SortBy::Name, true), (SortBy::Size, true), (SortBy::Size, false), (SortBy::Type, true), (SortBy::Modified, false)] {
        b.act(Act::Sort(by, down));
        assert_eq!((current(&b), picked(&b)), ("a.txt", vec!["a.txt"]), "{by:?} {down}");
    }
    b.act(Act::Sort(SortBy::Name, true));
    assert_eq!(names(&b), ["e.txt", "d.txt", "c.txt", "b.txt", "a.txt"]);
    fs::write(d.join("f.txt"), "").unwrap();
    b.act(Act::Refresh);
    assert_eq!((names(&b)[0], current(&b)), ("f.txt", "a.txt"));
}

#[test]
fn places_can_be_retraced() {
    let (d, _home, mut b) = five();
    for n in ["one", "two", "one/deep"] { fs::create_dir(d.join(n)).unwrap() }
    let at = |n: &str| Place::Folder(if n.is_empty() { d.to_path_buf() } else { d.join(n) });
    b.act(Act::Go(at("one")));
    b.act(Act::Go(at("one")));
    b.act(Act::Go(at("one/deep")));
    b.act(Act::Up);
    assert_eq!(b.history.place, at("one"));
    b.act(Act::Back);
    assert_eq!(b.history.place, at("one/deep"));
    b.act(Act::Back);
    b.act(Act::Back);
    assert_eq!(b.history.place, at(""), "the same place twice counts once");
    assert!(!b.history.can_go(false) && b.history.can_go(true));
    b.act(Act::Back);
    assert_eq!(b.history.place, at(""));
    b.act(Act::Forward);
    assert_eq!(b.history.place, at("one"));
    b.act(Act::Go(at("two")));
    assert!(!b.history.can_go(true), "a new turn forgets the old way forward");

    // A folder that is gone says so, and doesn't stop anything.
    b.act(Act::Go(at("missing")));
    assert!(b.files.entries.is_empty() && b.message.starts_with("Can't open"));
    b.act(Act::Back);
    assert!(b.history.place == at("two") && b.message.is_empty());
}

#[test]
fn collections_hold_files_and_never_touch_them() {
    let (d, _home, mut b) = five();
    b.act(Act::Pick(1));
    b.act(Act::NewCollection("  Trip ".into()));
    b.act(Act::Click(3, SHIFT));
    b.act(Act::AddTo("Trip".into()));
    let trip = Place::Collection("Trip".into());
    b.act(Act::Go(trip.clone()));
    assert_eq!(names(&b), ["b.txt", "c.txt", "d.txt"], "once each");
    b.act(Act::Pick(0));
    b.act(Act::TakeOut);
    assert_eq!(names(&b), ["c.txt", "d.txt"]);
    b.act(Act::NewCollection(" ".into()));
    assert_eq!(b.library.collections.len(), 1, "a name is needed");
    b.act(Act::DeleteCollection("Trip".into()));
    assert!(matches!(b.history.place, Place::Folder(_)) && b.library.collections.is_empty());
    b.act(Act::Back);
    assert_ne!(b.history.place, trip, "it can't be gone back to");
    assert_eq!(fs::read_dir(&*d).unwrap().count(), 5);

    let p = d.join("a.txt");
    b.act(Act::Favorite(p.clone()));
    assert_eq!(b.library.favorites.first(), Some(&p));
    b.act(Act::Favorite(p));
    assert!(b.library.favorites.is_empty());
}

#[test]
fn reloading_keeps_the_selection_while_a_filter_is_on() {
    let (d, home) = (scratch(), scratch());
    for n in ["a.png", "b.png", "c.png"] { picture(&d.join(n)); meta::edit(&d.join(n), &[Edit::Rating(4)]).unwrap(); }
    let mut b = open(&egui::Context::default(), &d, &home);
    settle(&mut b);
    b.files.filter.toggle(Facet::Rating, "4");
    b.files.refilter();
    b.act(Act::Pick(1));
    b.act(Act::Refresh);
    assert_eq!((names(&b).len(), current(&b)), (3, "b.png"), "at once, not when the tags have been read again");
    settle(&mut b);
    assert_eq!(current(&b), "b.png");

    b.forms.rename.pattern = "best".into();
    b.act(Act::Rename);
    assert_eq!((names(&b), current(&b)), (vec!["a.png", "best.png", "c.png"], "best.png"), "a new name, the same stars");
    b.act(Act::UndoRename);
    assert_eq!(current(&b), "b.png");

    // Changes made elsewhere are still taken in.
    meta::edit(&d.join("a.png"), &[Edit::Rating(1)]).unwrap();
    b.act(Act::Refresh);
    until(&mut b, "a.png leaves", |b| names(b) == ["b.png", "c.png"]);
    assert_eq!(current(&b), "b.png");
}

#[test]
fn some_file_is_current_whenever_any_is_selected() {
    let (_d, _home, mut b) = five();
    b.act(Act::Pick(0));
    b.act(Act::Click(3, CMD));
    b.act(Act::Click(4, CMD));
    b.act(Act::Click(4, CMD));
    assert_eq!((picked(&b), current(&b)), (vec!["a.txt", "d.txt"], "d.txt"), "the nearest one");
    b.files.filter.text = "a".into();
    b.files.refilter();
    assert_eq!((picked(&b), current(&b)), (vec!["a.txt"], "a.txt"));
    b.act(Act::Click(0, CMD));
    assert!(picked(&b).is_empty() && current(&b).is_empty());
}
