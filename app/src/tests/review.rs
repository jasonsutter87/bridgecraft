//! Full-size review, and the small windows.
use super::*;
use egui::{Key, KeyboardShortcut, Modifiers};

fn key(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::NONE, k) }
fn type_in(s: &Screen, b: &mut Bridge, text: &str) { s.frame(b, vec![egui::Event::Text(text.into())]); }

fn three() -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    for n in ["a.png", "b.jpg", "c.png"] { picture(&d.join(n)) }
    fs::write(d.join("d.txt"), "words").unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    s.rest(&mut b);
    (d, home, s, b)
}

#[test]
fn review_moves_rates_and_closes() {
    let (d, _home, s, mut b) = three();
    b.act(Act::Pick(0));
    s.press(&mut b, keys_of(Command::Review));
    assert!(b.review);
    let has = |t: &[Text], what: &str| t.iter().any(|t| t.text == what);
    let t = s.rest(&mut b);
    assert!(has(&t, "a.png") && has(&t, "No rating") && !has(&t, "Metadata"), "only the picture and a bar");
    s.press(&mut b, key(Key::ArrowDown));
    assert_eq!(current(&b), "b.jpg", "one at a time, whatever the grid was");
    s.press(&mut b, key(Key::Num4));
    s.press(&mut b, key(Key::Num6));
    settle(&mut b);
    let tags = b.files.tags_of(&d.join("b.jpg"));
    assert_eq!((tags.rating, tags.label.as_str()), (4, "Red"));
    let t = s.rest(&mut b);
    assert!(has(&t, "4 stars") && has(&t, "Red"));
    s.press(&mut b, key(Key::Escape));
    assert!(!b.review && current(&b) == "b.jpg");
    b.act(Act::Pick(0));
    b.act(Act::Review(true));
    s.click_text(&mut b, "Close");
    assert!(!b.review);
    b.act(Act::Pick(3));
    b.act(Act::Review(true));
    assert!(!b.review, "text has no full-size view");
}

#[test]
fn the_rename_window_previews_refuses_and_renames() {
    let (d, _home, s, mut b) = three();
    b.act(Act::Pick(0));
    b.act(Act::Click(1, Modifiers::COMMAND));
    b.act(Act::Ask(Dialog::Rename));
    b.forms.rename.pattern = "same".into();
    b.forms.rename.start = 5;
    let t = s.rest(&mut b);
    assert!(t.iter().any(|t| t.text == "a.png  to  same.png") && t.iter().any(|t| t.text == "Rename 2 files"));
    b.forms.rename.pattern = "c".into();
    let t = s.rest(&mut b);
    assert!(t.iter().any(|t| t.text.contains("already exists")) && !t.iter().any(|t| t.text.starts_with("Rename 2")));
    b.forms.rename.pattern = "{oops}".into();
    assert!(s.rest(&mut b).iter().any(|t| t.text.contains("unknown token")));
    b.forms.rename.pattern = "trip-".into();
    for (_, code) in crate::renaming::pieces() { b.forms.rename.pattern.push_str(code); assert!(b.rename_plan().is_ok(), "{code}") }
    b.forms.rename.pattern = "pic {n}".into();
    s.click_text(&mut b, "Rename 2 files");
    assert!(b.forms.dialog == Dialog::None && d.join("pic 5.png").exists() && d.join("pic 6.jpg").exists());
    assert_eq!((picked(&b), b.message.as_str()), (vec!["pic 5.png", "pic 6.jpg"], "Renamed 2 files"));
}

#[test]
fn a_new_folder_can_be_typed() {
    let (d, _home, s, mut b) = three();
    s.press(&mut b, keys_of(Command::NewFolder));
    s.rest(&mut b);
    type_in(&s, &mut b, "a/b");
    s.press(&mut b, key(Key::Enter));
    assert!(b.forms.dialog == Dialog::NewFolder && s.rest(&mut b).iter().any(|t| t.text.contains("can't be used")));
    b.forms.new_folder.clear();
    s.rest(&mut b);
    type_in(&s, &mut b, "Picks");
    s.press(&mut b, key(Key::Enter));
    assert!(b.forms.dialog == Dialog::None && d.join("Picks").is_dir() && current(&b) == "Picks");
}

#[test]
fn keywords_are_added_and_removed_from_the_panel() {
    let (d, _home, s, mut b) = three();
    b.act(Act::Pick(0));
    b.look.right_bottom = 1;
    s.click_text(&mut b, "Add a keyword");
    type_in(&s, &mut b, " sea ");
    s.press(&mut b, key(Key::Enter));
    settle(&mut b);
    assert_eq!(b.files.tags_of(&d.join("a.png")).keywords, ["sea"]);
    s.click_text(&mut b, "sea  ×");
    settle(&mut b);
    assert!(b.files.tags_of(&d.join("a.png")).keywords.is_empty());
}

#[test]
fn the_status_line_counts() {
    let (_d, _home, s, mut b) = three();
    let says = |b: &mut Bridge, text: &str| { let t = s.rest(b); assert!(t.iter().any(|t| t.text == text), "{text}: {:?}", t.iter().map(|t| &t.text).filter(|t| t.contains("item")).collect::<Vec<_>>()) };
    says(&mut b, "4 items");
    b.act(Act::Pick(3));
    says(&mut b, "4 items, 1 selected (5 bytes)");
    b.files.filter.text = "d.txt".into();
    b.files.refilter();
    b.message = "Hello".into();
    says(&mut b, "Hello. 1 item, 3 hidden by filters, 1 selected (5 bytes)");
}

#[test]
fn list_headings_sort_and_reverse() {
    let (_d, _home, s, mut b) = three();
    b.act(Act::View(View::List));
    // The path row has a sort box that says "Name" as well; the heading is lower.
    let heading = |b: &mut Bridge, name: &str| s.rest(b).into_iter().filter(|t| t.text == name && t.at.min.x > 200.0 && t.at.min.y > 60.0).map(|t| t.at.center()).next().unwrap();
    let at = heading(&mut b, "Name");
    s.click(&mut b, at);
    assert_eq!(names(&b), ["d.txt", "c.png", "b.jpg", "a.png"]);
    let at = heading(&mut b, "Type");
    s.click(&mut b, at);
    assert_eq!(names(&b), ["b.jpg", "a.png", "c.png", "d.txt"]);
}

#[test]
fn review_carries_on_after_the_bin_while_a_filter_is_on() {
    let (d, _home, _s, mut b) = three();
    for n in ["a.png", "b.jpg", "c.png"] { meta::edit(&d.join(n), &[Edit::Rating(5)]).unwrap(); }
    b.act(Act::Refresh);
    until(&mut b, "stars", |b| ["a.png", "b.jpg", "c.png"].iter().all(|n| b.files.tags_of(&d.join(n)).rating == 5));
    b.files.filter.toggle(Facet::Rating, "5");
    b.files.refilter();
    b.act(Act::Pick(0));
    b.act(Act::Review(true));
    fs::remove_file(d.join("a.png")).unwrap(); // as the bin does, without filling the real one
    b.act(Act::Refresh);
    b.keep_reviewing();
    assert!(b.review && current(&b) == "b.jpg");
}

#[test]
fn the_rename_window_refuses_to_mix_raw_tags() {
    let (d, home) = (scratch(), scratch());
    for n in ["a.cr3", "b.dng"] { fs::write(d.join(n), n).unwrap() }
    meta::edit(&d.join("a.cr3"), &[Edit::Rating(4)]).unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    b.act(Act::Pick(0));
    b.act(Act::Ask(Dialog::Rename));
    b.forms.rename.pattern = "b".into();
    let t = s.rest(&mut b);
    assert!(t.iter().any(|t| t.text.contains("would share its tags")) && !t.iter().any(|t| t.text == "Rename 1 file"));
}

#[test]
fn review_zooms_the_photo_and_not_the_window() {
    let (d, home) = (scratch(), scratch());
    // Larger than a piece, and than a preview.
    image::RgbImage::from_fn(5000, 2500, |x, y| image::Rgb([(x / 20) as u8, (y / 10) as u8, 90])).save(d.join("a.png")).unwrap();
    picture(&d.join("b.png"));
    let s = Screen::new(vec2(1000.0, 700.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    until(&mut b, "sizes", |b| b.files.facts.len() == 2);
    b.act(Act::Pick(0));
    b.act(Act::Review(true));
    // Pictures are plain meshes or rectangles with a texture. This gives where they are.
    let drawn = |b: &mut Bridge| { s.rest(b); s.shapes(b, vec![]).into_iter().filter(|c| c.shape.texture_id() != egui::TextureId::default()).map(|c| c.shape.visual_bounding_rect()).collect::<Vec<_>>() };
    let says = |b: &mut Bridge, what: &str| s.rest(b).iter().any(|t| t.text == what);
    let middle = pos2(500.0, 330.0);
    s.click(&mut b, middle);
    // A photo of this size takes a while, and longer when all tests run at once.
    let start = Instant::now();
    while !says(&mut b, "100%") { assert!(start.elapsed() < Duration::from_secs(90), "it never came"); std::thread::sleep(Duration::from_millis(20)) }
    let all = drawn(&mut b);
    assert!(all.iter().any(|r| r.width() == 2048.0), "its own pixels, in pieces: {all:?}");
    // Dragging moves it, and a drag is no click.
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    s.frame(&mut b, vec![egui::Event::PointerMoved(middle), button(middle, true)]);
    let to = middle + vec2(120.0, -40.0);
    s.frame(&mut b, vec![egui::Event::PointerMoved(to)]);
    s.frame(&mut b, vec![button(to, false)]);
    let moved = drawn(&mut b);
    let same = |a: &[Rect], b: &[Rect]| a.iter().any(|r| b.iter().any(|q| (r.translate(vec2(120.0, -40.0)).min - q.min).length() < 0.6 && r.size() == q.size()));
    assert!(same(&all, &moved), "{all:?} {moved:?}");
    // The keys step the photo. The window's own zoom stays.
    let cmd = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
    for (k, says_so) in [(Key::Plus, "150%"), (Key::Equals, "200%"), (Key::Minus, "150%")] {
        s.press(&mut b, cmd(k));
        assert!(says(&mut b, says_so), "{k:?}");
    }
    assert_eq!(s.ctx.zoom_factor(), 1.0);
    s.press(&mut b, key(Key::Z));
    assert!(!says(&mut b, "150%") && !says(&mut b, "100%"), "all of it again");
    // Another photo starts as a whole.
    s.press(&mut b, key(Key::Z));
    s.press(&mut b, key(Key::ArrowRight));
    assert_eq!(current(&b), "b.png");
    assert!(!s.rest(&mut b).iter().any(|t| t.text.ends_with('%')));
    // Outside review, the same keys make the window's text larger, as before.
    b.act(Act::Review(false));
    s.press(&mut b, cmd(Key::Plus));
    s.rest(&mut b);
    assert!(s.ctx.zoom_factor() > 1.0);
}

#[test]
fn rotating_shows_right_away_and_keeps_to_what_can_be_rotated() {
    let (d, _home, s, mut b) = three();
    until(&mut b, "sizes", |b| b.files.facts.len() == 4);
    let size = |b: &Bridge, n: &str| b.files.facts[&d.join(n)].size;
    b.act(Act::SelectAll);
    s.press(&mut b, key(Key::CloseBracket));
    assert_eq!(b.tagger.pending, 3);
    assert!(b.message.contains("1 file left as they were"), "{}", b.message);
    until(&mut b, "rotated", |b| b.tagger.pending == 0 && ["a.png", "b.jpg", "c.png"].iter().all(|n| size(b, n) == Some([240, 360])));
    // In review, Bridge's own keys do it too, and the picture on screen follows.
    b.act(Act::Pick(1));
    b.act(Act::Review(true));
    s.press(&mut b, KeyboardShortcut::new(Modifiers::COMMAND, Key::OpenBracket));
    assert!(b.review && b.tagger.pending == 1, "it doesn't go back a folder");
    until(&mut b, "back", |b| b.tagger.pending == 0 && size(b, "b.jpg") == Some([360, 240]));
    let wide = |b: &mut Bridge| match b.thumbs.get(&d.join("b.jpg"), crate::thumbs::PREVIEW) { crate::thumbs::Pic::Ready(t) => Some(t.aspect_ratio() > 1.0), _ => None };
    until(&mut b, "the picture", |b| { s.rest(b); wide(b) == Some(true) });
    fs::write(d.join("b.jpg"), "no longer a photo").unwrap();
    b.act(Act::Turn(true));
    until(&mut b, "an answer", |b| b.tagger.pending == 0);
    assert!(b.message.contains("Couldn't rotate b.jpg"), "{}", b.message);
}
