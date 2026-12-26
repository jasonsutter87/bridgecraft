//! One's own order, made by dragging, with the real pointer events.
use super::*;
use bridgecraft_core::arranged;
use bridgecraft_core::entry::SortBy;
use egui::{pos2, Event, PointerButton, Pos2};

fn desk(names: &[&str]) -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    for n in names { picture(&d.join(n)) }
    fs::create_dir(d.join("folder")).unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle_files(&mut b);
    s.rest(&mut b);
    (d, home, s, b)
}
const FIVE: [&str; 5] = ["a.png", "b.png", "c.png", "d.png", "e.png"];
fn middle(t: &[Text], name: &str) -> Pos2 { t.iter().filter(|t| t.text == name).map(|t| t.at.center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or_else(|| panic!("{name} isn't shown")) }
fn button(at: Pos2, pressed: bool) -> Event { Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() } }
fn drag(s: &Screen, b: &mut Bridge, from: Pos2, to: Pos2) {
    s.frame(b, vec![Event::PointerMoved(from)]);
    s.frame(b, vec![button(from, true)]);
    for n in 1..=5 { s.frame(b, vec![Event::PointerMoved(from + (to - from) * (n as f32 / 5.0))]); }
    s.frame(b, vec![]);
    s.frame(b, vec![button(to, false)]);
    s.frame(b, vec![]);
}
fn on_disk(d: &Path) -> Vec<String> { arranged::read(d).unwrap_or_default().iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect() }

#[test]
fn a_photo_goes_where_it_is_dropped_and_stays_there() {
    let (d, home, s, mut b) = desk(&FIVE);
    assert_eq!(names(&b), ["folder", "a.png", "b.png", "c.png", "d.png", "e.png"]);
    let t = s.rest(&mut b);
    drag(&s, &mut b, middle(&t, "d.png"), middle(&t, "b.png") - vec2(40.0, 0.0));
    assert_eq!((names(&b), picked(&b)), (vec!["folder", "a.png", "d.png", "b.png", "c.png", "e.png"], vec!["d.png"]));
    assert_eq!(b.files.sort.0, SortBy::Manual);
    until(&mut b, "the order is saved", |_| on_disk(&d) == ["a.png", "d.png", "b.png", "c.png", "e.png"]);
    // Behind the last, two at once that aren't neighbours.
    b.act(Act::Pick(0));
    let t = s.rest(&mut b);
    b.act(Act::Pick(1));
    b.files.selected.insert(d.join("b.png"));
    drag(&s, &mut b, middle(&t, "a.png"), middle(&t, "e.png") + vec2(110.0, 0.0));
    assert_eq!(names(&b), ["folder", "d.png", "c.png", "e.png", "a.png", "b.png"]);
    until(&mut b, "the order is saved", |_| on_disk(&d) == ["d.png", "c.png", "e.png", "a.png", "b.png"]);
    drop(b);
    let mut b = open(&s.ctx, &d, &home);
    b.act(Act::Sort(SortBy::Manual, false));
    settle_files(&mut b);
    assert_eq!(names(&b), ["folder", "d.png", "c.png", "e.png", "a.png", "b.png"]);
    b.act(Act::Sort(SortBy::Name, true));
    assert_eq!(names(&b), ["folder", "e.png", "d.png", "c.png", "b.png", "a.png"]);
    b.act(Act::Sort(SortBy::Manual, false));
    assert_eq!(names(&b)[1..3], ["d.png", "c.png"], "another order for a while doesn't lose it");
}

#[test]
fn a_click_is_no_drag_and_letting_go_elsewhere_changes_nothing() {
    let (d, _home, s, mut b) = desk(&FIVE);
    let t = s.rest(&mut b);
    let (from, away) = (middle(&t, "d.png"), pos2(5.0, 5.0));
    s.click(&mut b, from);
    drag(&s, &mut b, from, away);
    assert_eq!(b.files.sort.0, SortBy::Name, "dropped outside");
    s.frame(&mut b, vec![Event::PointerMoved(from)]);
    s.frame(&mut b, vec![button(from, true)]);
    s.frame(&mut b, vec![Event::PointerMoved(middle(&t, "a.png"))]);
    s.frame(&mut b, vec![Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    s.frame(&mut b, vec![button(middle(&t, "a.png"), false)]);
    assert_eq!((names(&b)[1..].to_vec(), b.files.sort.0, d.join(arranged::NAME).exists()), (FIVE.to_vec(), SortBy::Name, false));
}

#[test]
fn keys_move_it_and_a_rename_numbers_in_that_order() {
    let (d, _home, s, mut b) = desk(&FIVE);
    b.act(Act::Pick(3));
    s.press(&mut b, keys_of(Command::Earlier));
    s.press(&mut b, keys_of(Command::Earlier));
    assert_eq!(names(&b)[1..], ["c.png", "a.png", "b.png", "d.png", "e.png"]);
    s.press(&mut b, keys_of(Command::Earlier));
    s.press(&mut b, keys_of(Command::Later));
    assert_eq!(names(&b)[1..], ["a.png", "c.png", "b.png", "d.png", "e.png"]);
    until(&mut b, "the order is saved", |_| on_disk(&d) == ["a.png", "c.png", "b.png", "d.png", "e.png"]);
    settle_files(&mut b);
    b.files.selected = ["a.png", "b.png", "c.png"].map(|n| d.join(n)).into_iter().collect();
    (b.forms.rename.pattern, b.forms.rename.start) = ("trip {n}".into(), 1);
    b.act(Act::Rename);
    settle_files(&mut b);
    assert_eq!(names(&b)[1..], ["trip 1.png", "trip 2.png", "trip 3.png", "d.png", "e.png"], "{}", b.message);
    assert_eq!(on_disk(&d), ["trip 1.png", "trip 2.png", "trip 3.png", "d.png", "e.png"]);
    b.act(Act::UndoRename);
    settle_files(&mut b);
    assert_eq!(names(&b)[1..], ["a.png", "c.png", "b.png", "d.png", "e.png"]);
}

#[test]
fn a_collection_has_an_order_too() {
    let (d, _home, _s, mut b) = desk(&FIVE);
    b.files.selected = ["a.png", "b.png", "c.png"].map(|n| d.join(n)).into_iter().collect();
    b.act(Act::AddTo("Best".into()));
    b.act(Act::Go(Place::Collection("Best".into())));
    settle_files(&mut b);
    b.act(Act::Pick(2));
    b.act(Act::MoveTo(0));
    assert_eq!(names(&b), ["c.png", "a.png", "b.png"]);
    until(&mut b, "the library has it", |b| b.library.collections["Best"] == ["c.png", "a.png", "b.png"].map(|n| d.join(n)));
    assert!(!d.join(arranged::NAME).exists());
}
