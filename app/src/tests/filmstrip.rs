//! The Filmstrip view: one photo large, and all of them in a row below.
use super::*;
use egui::{Key, KeyboardShortcut, Modifiers};

const fn plain(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::NONE, k) }

fn desk(photos: usize) -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    fs::create_dir(d.join("a folder")).unwrap();
    for n in 0..photos { picture(&d.join(format!("p{n:03}.png"))) }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle_files(&mut b);
    b.act(Act::View(View::Filmstrip));
    (d, home, s, b)
}
/// The names in the row, with where they are. Those of the panels beside it don't count.
fn row(s: &Screen, b: &mut Bridge) -> Vec<(String, f32)> {
    s.rest(b).into_iter().filter(|t| t.text.starts_with('p') && t.text.ends_with(".png") && t.at.min.y > 500.0 && t.at.min.x > 205.0 && t.at.min.x < 975.0).map(|t| (t.text, t.at.min.x)).collect()
}

#[test]
fn it_starts_with_a_photo_and_shows_the_rest_in_a_row() {
    let (_d, _home, s, mut b) = desk(40);
    // Not with the folder, which comes first.
    assert_eq!(picked(&b), ["p000.png"]);
    let all = row(&s, &mut b);
    assert!(all.len() > 3 && all.len() < 12, "only those in sight: {}", all.len());
    assert!(all.is_sorted_by(|a, b| a.1 < b.1), "side by side");
    // The panel beside it would show the same photo again.
    assert!(!s.rest(&mut b).iter().any(|t| t.text == "Preview"));
    b.act(Act::View(View::Thumbnails));
    assert!(s.rest(&mut b).iter().any(|t| t.text == "Preview"));
}

#[test]
fn what_was_selected_stays_so() {
    let (_d, _home, _s, mut b) = desk(3);
    b.act(Act::View(View::Thumbnails));
    b.act(Act::Pick(2));
    b.act(Act::View(View::Filmstrip));
    assert_eq!(picked(&b), ["p001.png"]);
}

#[test]
fn the_keys_go_on_and_set_stars_and_the_row_follows() {
    let (_d, _home, s, mut b) = desk(40);
    s.rest(&mut b);
    s.press(&mut b, plain(Key::ArrowRight));
    s.press(&mut b, plain(Key::ArrowDown));
    assert_eq!(picked(&b), ["p002.png"]);
    s.press(&mut b, plain(Key::Num4));
    let p = b.files.current().unwrap().path.clone();
    until(&mut b, "four stars", |b| { b.collect_tags(); b.files.tags_of(&p).rating == 4 });
    for _ in 0..25 { s.press(&mut b, plain(Key::ArrowRight)) }
    let all = row(&s, &mut b);
    let at = all.iter().find(|t| t.0 == "p027.png").expect("the photo is in sight").1;
    assert!((400.0..700.0).contains(&at), "in the middle: {at}");
    // The numbers alone do nothing in the grid.
    b.act(Act::View(View::Thumbnails));
    s.press(&mut b, plain(Key::Num2));
    let p = b.files.current().unwrap().path.clone();
    throughout(&mut b, "no stars", |b| b.files.tags_of(&p).rating == 0);
}

#[test]
fn a_click_selects_in_the_row_and_the_large_photo_zooms() {
    let (_d, _home, s, mut b) = desk(5);
    let third = row(&s, &mut b)[2].clone();
    s.click_text(&mut b, &third.0);
    assert_eq!(picked(&b), [third.0.as_str()]);
    until(&mut b, "its size", |b| b.files.current().is_some_and(|e| b.files.facts.contains_key(&e.path)));
    s.rest(&mut b);
    assert!(b.can_zoom() && b.closeup.says.is_empty());
    s.click(&mut b, pos2(590.0, 300.0));
    until(&mut b, "a closer look", |b| { s.rest(b); b.closeup.says.contains('%') });
    // Another photo, and another view, start as a whole again.
    s.press(&mut b, plain(Key::ArrowRight));
    s.rest(&mut b);
    assert!(b.closeup.says.is_empty());
    s.press(&mut b, plain(Key::Z));
    until(&mut b, "a closer look by key", |b| { s.rest(b); b.closeup.says.contains('%') });
    b.act(Act::View(View::Thumbnails));
    s.rest(&mut b);
    assert!(b.closeup.says.is_empty() && !b.can_zoom());
}

#[test]
fn an_ordinary_wheel_scrolls_the_row() {
    let (_d, _home, s, mut b) = desk(40);
    let before = row(&s, &mut b)[0].0.clone();
    let turn = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -600.0), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel };
    s.frame(&mut b, vec![egui::Event::PointerMoved(pos2(590.0, 700.0))]);
    s.frame(&mut b, vec![turn]);
    for _ in 0..30 { s.rest(&mut b); }
    assert!(row(&s, &mut b)[0].0 > before);
    assert_eq!(picked(&b), ["p000.png"]);
}

#[test]
fn it_fits_a_small_window_and_a_large_slider() {
    let (_d, _home, _s, mut b) = desk(5);
    for (size, cell) in [(vec2(900.0, 560.0), 480.0), (vec2(900.0, 560.0), 100.0), (vec2(2560.0, 1400.0), 480.0)] {
        let s = Screen::new(size);
        b.look.cell = cell;
        let gold = s.blocks(&mut b).into_iter().find(|r| r.edge == color::GOLD).expect("the selected one has its outline").at;
        assert!(gold.max.y < size.y && gold.min.y > size.y * 0.3, "{size:?} {cell}: {gold:?}");
    }
}

/// Presses at the first point, goes along the others, holds still and lets go if asked.
fn drag(s: &Screen, b: &mut Bridge, way: &[(f32, f32)], let_go: bool) {
    let button = |p: (f32, f32), pressed| egui::Event::PointerButton { pos: p.into(), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    s.frame(b, vec![egui::Event::PointerMoved(way[0].into())]);
    s.frame(b, vec![button(way[0], true)]);
    for p in &way[1..] { s.frame(b, vec![egui::Event::PointerMoved((*p).into())]); }
    // Long enough that it isn't a throw.
    for _ in 0..12 { s.frame(b, vec![]); }
    if let_go { s.frame(b, vec![button(way[way.len() - 1], false)]); for _ in 0..60 { s.frame(b, vec![]); } }
}

#[test]
fn a_swipe_goes_to_the_next_photo_and_a_small_one_comes_back() {
    let (_d, _home, s, mut b) = desk(5);
    s.rest(&mut b);
    drag(&s, &mut b, &[(700.0, 300.0), (600.0, 300.0), (400.0, 300.0)], true);
    assert_eq!(picked(&b), ["p001.png"]);
    drag(&s, &mut b, &[(600.0, 300.0), (560.0, 300.0)], true);
    assert_eq!(picked(&b), ["p001.png"], "too little");
    drag(&s, &mut b, &[(400.0, 300.0), (500.0, 300.0), (700.0, 300.0)], true);
    assert_eq!(picked(&b), ["p000.png"]);
    // In full-size review as well, where the last photo has nothing after it.
    b.act(Act::Pick(5));
    b.act(Act::Review(true));
    s.rest(&mut b);
    drag(&s, &mut b, &[(900.0, 300.0), (600.0, 300.0), (300.0, 300.0)], true);
    assert_eq!(picked(&b), ["p004.png"]);
    drag(&s, &mut b, &[(300.0, 300.0), (600.0, 300.0), (900.0, 300.0)], true);
    assert_eq!(picked(&b), ["p003.png"]);
    assert!(b.closeup.says.is_empty(), "and none of it was a click that zooms");
}

#[test]
fn the_row_slides_with_the_mouse_and_selects_nothing() {
    let (_d, _home, s, mut b) = desk(40);
    let before = row(&s, &mut b);
    drag(&s, &mut b, &[(800.0, 700.0), (600.0, 702.0), (300.0, 705.0)], true);
    let after = row(&s, &mut b);
    assert!(after[0].0 > before[0].0, "{} {}", before[0].0, after[0].0);
    assert!(picked(&b) == ["p000.png"] && b.look.drag.is_none());
}

#[test]
fn a_photo_dragged_up_out_of_the_row_is_picked_up() {
    let (_d, _home, s, mut b) = desk(40);
    let (name, x) = row(&s, &mut b)[3].clone();
    drag(&s, &mut b, &[(x + 40.0, 700.0), (x + 42.0, 680.0), (x + 44.0, 640.0), (400.0, 300.0)], false);
    assert!(b.look.drag.is_some());
    assert_eq!(picked(&b), [name.as_str()]);
    // Dropped where there is no folder, nothing happens.
    s.frame(&mut b, vec![egui::Event::PointerButton { pos: pos2(400.0, 300.0), button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
    s.rest(&mut b);
    assert!(b.look.drag.is_none() && names(&b).len() == 41);
}

/// The row stops at its end, so the mouse is over another file by then.
#[test]
fn it_is_the_photo_that_was_pressed_even_at_the_end_of_the_row() {
    let (_d, _home, s, mut b) = desk(40);
    let (name, x) = row(&s, &mut b)[1].clone();
    drag(&s, &mut b, &[(x + 40.0, 700.0), (x + 200.0, 700.0), (x + 420.0, 700.0), (x + 420.0, 400.0)], false);
    assert_eq!((picked(&b), b.look.drag.is_some()), (vec![name.as_str()], true));
}

/// The photos in the large part, by their names, with where those are.
fn beside(s: &Screen, b: &mut Bridge) -> Vec<(String, egui::Pos2)> {
    s.rest(b).into_iter().filter(|t| t.text.starts_with('p') && t.text.ends_with(".png") && t.at.max.y < 620.0 && t.at.min.x > 205.0 && t.at.min.x < 975.0).map(|t| (t.text, t.at.min)).collect()
}
fn beside_names(s: &Screen, b: &mut Bridge) -> Vec<String> { beside(s, b).into_iter().map(|t| t.0).collect() }

#[test]
fn several_selected_photos_are_side_by_side_until_one_is_left() {
    let (_d, _home, s, mut b) = desk(6);
    assert!(beside(&s, &mut b).is_empty(), "one is large, as always");
    // The folder is selected too, and isn't a photo.
    b.act(Act::Click(0, Modifiers::COMMAND));
    assert!(beside(&s, &mut b).is_empty() && !b.is_side_by_side());
    b.act(Act::Click(3, Modifiers::SHIFT));
    b.act(Act::Click(5, Modifiers::COMMAND));
    let all = beside(&s, &mut b);
    assert_eq!((all.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), picked(&b)[0]), (picked(&b)[1..].to_vec(), "a folder"));
    assert!(all.len() == 4 && b.is_side_by_side());
    // One is taken out with the same key, and a plain click leaves only that one.
    b.act(Act::Click(5, Modifiers::COMMAND));
    let left = beside(&s, &mut b);
    assert_eq!(left.len(), all.len() - 1);
    s.click(&mut b, left[1].1 + vec2(20.0, -60.0));
    assert_eq!(picked(&b), [left[1].0.as_str()]);
    assert!(beside(&s, &mut b).is_empty() && !b.is_side_by_side());
}

#[test]
fn stars_go_to_all_that_are_side_by_side_and_there_is_nothing_to_zoom() {
    let (_d, _home, s, mut b) = desk(5);
    until(&mut b, "its size", |b| b.files.current().is_some_and(|e| b.files.facts.contains_key(&e.path)));
    s.press(&mut b, plain(Key::Z));
    until(&mut b, "a closer look", |b| { s.rest(b); b.closeup.says.contains('%') });
    b.act(Act::PickAll(vec![1, 2], 2));
    s.rest(&mut b);
    assert!(b.closeup.says.is_empty() && !b.can_zoom());
    s.press(&mut b, plain(Key::Z));
    s.press(&mut b, plain(Key::Num3));
    let two: Vec<_> = b.files.selected_files();
    until(&mut b, "three stars each", |b| { b.collect_tags(); two.iter().all(|p| b.files.tags_of(p).rating == 3) });
    // Full-size review is about one photo, whatever is selected.
    b.act(Act::Review(true));
    s.rest(&mut b);
    assert!(b.can_zoom() && !b.is_side_by_side());
    b.act(Act::Review(false));
    s.press(&mut b, plain(Key::ArrowRight));
    assert_eq!((picked(&b), b.is_side_by_side()), (vec!["p002.png"], false));
}

#[test]
fn of_very_many_only_some_are_side_by_side() {
    let (_d, _home, s, mut b) = desk(40);
    b.act(Act::SelectAll);
    let words = s.rest(&mut b);
    assert!(words.iter().any(|t| t.text == "Only the first 16 are shown"));
    assert_eq!(beside_names(&s, &mut b).len(), 16);
    b.look.captions = false;
    assert!(b.is_side_by_side() && beside(&s, &mut b).is_empty());
}
