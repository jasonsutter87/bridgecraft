//! Photos that go to another folder, with the real pointer events.
use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2};

fn desk() -> (Scratch, Screen, Bridge) {
    let home = scratch();
    for n in ["Pictures", "in", "out"] { fs::create_dir(home.join(n)).unwrap() }
    for n in ["a.png", "b.png", "c.png"] { picture(&home.join("in").join(n)) }
    fs::write(home.join("in/raw.cr3"), "raw").unwrap();
    meta::edit(&home.join("in/raw.cr3"), &[Edit::Rating(4)]).unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &home.join("in"), &home);
    b.look.left_top = 1;
    settle_files(&mut b);
    s.rest(&mut b);
    (home, s, b)
}
fn at(t: &[Text], what: &str, left: bool) -> Pos2 { t.iter().find(|t| t.text == what && if left { t.at.max.x < 200.0 } else { t.at.min.x > 200.0 && t.at.max.x < 960.0 }).unwrap_or_else(|| panic!("{what} isn't shown")).at.center() }
fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event { Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers } }
/// Held over the place, but not let go yet.
fn hold(s: &Screen, b: &mut Bridge, from: Pos2, to: Pos2) -> Vec<Text> {
    s.frame(b, vec![Event::PointerMoved(from)]);
    s.frame(b, vec![button(from, true, Modifiers::NONE)]);
    for n in 1..=5 { s.frame(b, vec![Event::PointerMoved(from + (to - from) * (n as f32 / 5.0))]); }
    s.frame(b, vec![])
}
fn seen(d: &Path) -> Vec<String> { let mut v: Vec<_> = fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect(); v.sort(); v }
fn pick(b: &mut Bridge, all: &[&str]) { let i: Vec<usize> = all.iter().map(|n| names(b).iter().position(|x| x == n).unwrap()).collect(); b.act(Act::PickAll(i.clone(), i[0])) }

#[test]
fn photos_dropped_on_a_folder_move_there_and_come_back() {
    let (home, s, mut b) = desk();
    let raw = home.join("in/raw.cr3");
    b.act(Act::NewCollection("Best".into()));
    pick(&mut b, &["b.png", "raw.cr3"]);
    b.act(Act::NewCollection("Best".into()));
    let t = s.rest(&mut b);
    let (from, to) = (at(&t, "b.png", false), at(&t, "out", true));
    assert!(hold(&s, &mut b, from, to).iter().any(|t| t.text == "Move 2 files to out"));
    assert_eq!(seen(&home.join("out")), [""; 0], "not before it is let go");
    s.frame(&mut b, vec![button(to, false, Modifiers::NONE)]);
    until(&mut b, "they moved", |b| !b.moving.is_busy());
    assert_eq!((names(&b), b.message.as_str()), (vec!["a.png", "c.png"], "Moved 2 files to out"));
    assert_eq!(seen(&home.join("out")), ["b.png", "raw.cr3", "raw.xmp"]);
    assert_eq!(meta::read(&home.join("out/raw.cr3")).unwrap().rating, 4);
    assert!(b.library.collections["Best"].contains(&home.join("out/raw.cr3")) && !b.library.collections["Best"].contains(&raw));
    b.act(Act::UndoRename);
    until(&mut b, "they came back", |b| !b.moving.is_busy());
    assert_eq!((names(&b), picked(&b)), (vec!["a.png", "b.png", "c.png", "raw.cr3"], vec!["b.png", "raw.cr3"]));
    assert!(b.library.collections["Best"].contains(&raw) && seen(&home.join("out")).is_empty() && !Command::Undo.enabled(&b));
}

#[test]
fn their_place_in_your_own_order_goes_and_comes_back() {
    let (home, _s, mut b) = desk();
    let dir = home.join("in");
    let order = ["c.png", "b.png", "a.png"].map(|n| dir.join(n));
    bridgecraft_core::arranged::save(&dir, &order).unwrap();
    let named = || fs::read_to_string(dir.join(".BridgeSort")).unwrap().contains("b.png");
    pick(&mut b, &["b.png"]);
    b.act(Act::MoveFiles(home.join("out"), false));
    until(&mut b, "it moved", |b| !b.moving.is_busy());
    assert!(home.join("out/b.png").exists() && !named());
    b.act(Act::UndoRename);
    until(&mut b, "it came back", |b| !b.moving.is_busy());
    assert_eq!(bridgecraft_core::arranged::read(&dir).unwrap(), order);
}

#[test]
fn those_that_could_not_come_back_can_try_again() {
    let (home, _s, mut b) = desk();
    let dir = home.join("in");
    let order = ["c.png", "b.png", "a.png"].map(|n| dir.join(n));
    bridgecraft_core::arranged::save(&dir, &order).unwrap();
    pick(&mut b, &["b.png", "c.png"]);
    b.act(Act::MoveFiles(home.join("out"), false));
    until(&mut b, "they moved", |b| !b.moving.is_busy());
    // Something else has the name of one of them now.
    fs::write(dir.join("c.png"), "another").unwrap();
    b.act(Act::UndoRename);
    until(&mut b, "one came back", |b| !b.moving.is_busy());
    assert_eq!((seen(&home.join("out")), fs::read(dir.join("c.png")).unwrap()), (vec!["c.png".to_owned()], b"another".to_vec()));
    assert!(dir.join("b.png").exists() && Command::Undo.enabled(&b), "{}", b.message);
    fs::remove_file(dir.join("c.png")).unwrap();
    b.act(Act::UndoRename);
    until(&mut b, "the other came back", |b| !b.moving.is_busy());
    assert!(seen(&home.join("out")).is_empty() && !Command::Undo.enabled(&b), "{}", b.message);
    assert_eq!(bridgecraft_core::arranged::read(&dir).unwrap(), order);
}

/// Its name would stay in the hidden file with the order, and its small picture in ours.
#[test]
fn a_photo_in_the_trash_leaves_nothing_behind() {
    use bridgecraft_core::kept::{Kept, MOST};
    let (home, _s, mut b) = desk();
    let (dir, saved) = (home.join("in"), home.join("saved"));
    b.to_bin = |all| all.iter().try_for_each(|p| if p.ends_with("c.png") { Err("c.png: it is locked".into()) } else { fs::remove_file(p).map_err(|e| e.to_string()) });
    let kept = Kept::new(saved.clone(), MOST);
    let img = image::RgbaImage::from_pixel(9, 9, image::Rgba([9, 9, 9, 255]));
    for n in ["b.png", "c.png"] { for side in bridgecraft_core::kept::TIERS { kept.put(&dir.join(n), side, &img) } }
    b.thumbs.kept = Some(std::sync::Arc::new(kept));
    bridgecraft_core::arranged::save(&dir, &["c.png", "b.png", "a.png"].map(|n| dir.join(n))).unwrap();
    assert_eq!(seen(&saved).len(), 6, "three kept sizes for each of two photos");
    pick(&mut b, &["b.png", "c.png"]);
    b.act(Act::Bin);
    assert_eq!((names(&b), seen(&saved).len(), b.message.as_str()), (vec!["a.png", "c.png", "raw.cr3"], 3, "Couldn't move c.png: it is locked"));
    assert_eq!(bridgecraft_core::arranged::read(&dir).unwrap(), ["c.png", "a.png"].map(|n| dir.join(n)));
}

#[test]
fn alt_copies_and_their_own_folder_does_nothing() {
    let (home, s, mut b) = desk();
    let t = s.rest(&mut b);
    let (from, to, own) = (at(&t, "a.png", false), at(&t, "out", true), at(&t, "in", true));
    assert!(!hold(&s, &mut b, from, own).iter().any(|t| t.text.starts_with("Move 1 file")));
    s.frame(&mut b, vec![button(own, false, Modifiers::NONE)]);
    assert_eq!((names(&b).len(), b.message.as_str()), (4, ""));
    hold(&s, &mut b, from, to);
    s.frame(&mut b, vec![Event::ModifiersChanged(Modifiers::ALT)]);
    assert!(s.frame(&mut b, vec![]).iter().any(|t| t.text == "Copy 1 file to out"));
    s.frame(&mut b, vec![button(to, false, Modifiers::ALT)]);
    until(&mut b, "it was copied", |b| !b.moving.is_busy());
    assert_eq!((names(&b).len(), b.message.as_str(), seen(&home.join("out"))), (4, "Copied 1 file to out", vec!["a.png".into()]));
    assert!(!Command::Undo.enabled(&b), "there is nothing to take back");
}

#[test]
fn a_taken_name_is_asked_about() {
    let (home, s, mut b) = desk();
    fs::write(home.join("out/a.png"), "other").unwrap();
    pick(&mut b, &["a.png", "b.png"]);
    b.act(Act::MoveFiles(home.join("out"), false));
    assert_eq!((b.forms.dialog, names(&b).len()), (Dialog::Taken, 4), "nothing moved yet");
    s.click_text(&mut b, "Cancel");
    assert_eq!(names(&b).len(), 4);
    b.act(Act::MoveFiles(home.join("out"), false));
    s.click_text(&mut b, "Leave that one here");
    assert_eq!((names(&b), b.message.as_str()), (vec!["a.png", "c.png", "raw.cr3"], "Moved 1 file to out. Left 1 file here"));
    pick(&mut b, &["a.png"]);
    b.act(Act::MoveFiles(home.join("out"), false));
    s.click_text(&mut b, "Keep both");
    assert_eq!(seen(&home.join("out")), ["a 2.png", "a.png", "b.png"]);
    assert_eq!(fs::read_to_string(home.join("out/a.png")).unwrap(), "other");
}

#[test]
fn the_keyboard_can_do_it_and_problems_are_named() {
    let (home, s, mut b) = desk();
    pick(&mut b, &["c.png"]);
    s.press(&mut b, keys_of(Command::MoveFiles));
    assert_eq!(b.forms.dialog, Dialog::MoveFiles);
    s.rest(&mut b);
    s.frame(&mut b, vec![Event::Text("~/out".into())]);
    s.press(&mut b, egui::KeyboardShortcut::new(Modifiers::NONE, egui::Key::Enter));
    until(&mut b, "it moved", |b| !b.moving.is_busy());
    assert_eq!((seen(&home.join("out")), b.forms.dialog), (vec!["c.png".into()], Dialog::None));
    pick(&mut b, &["a.png"]);
    b.act(Act::MoveFiles(home.join("nowhere"), false));
    assert_eq!((b.message.as_str(), names(&b).len()), ("Couldn't move nowhere: that folder isn't there", 3));
    // What is gone doesn't keep the others.
    pick(&mut b, &["a.png", "b.png"]);
    fs::remove_file(home.join("in/a.png")).unwrap();
    b.act(Act::MoveFiles(home.join("out"), false));
    assert_eq!(b.message, "Moved 1 file to out. Couldn't move a.png: it isn't there any more");
}

#[test]
fn after_a_move_and_a_rename_only_the_last_is_taken_back() {
    let (home, _s, mut b) = desk();
    let (dir, out) = (home.join("in"), home.join("out"));
    let undo = |b: &mut Bridge| { b.act(Act::UndoRename); until(b, "taken back", |b| !b.moving.is_busy()) };
    let rename = |b: &mut Bridge, from, to: &str| { pick(b, &[from]); b.forms.rename.pattern = to.into(); b.act(Act::Rename); settle_files(b) };
    let go = |b: &mut Bridge, what| { pick(b, &[what]); b.act(Act::MoveFiles(out.clone(), false)); until(b, "moved", |b| !b.moving.is_busy()) };
    go(&mut b, "a.png");
    rename(&mut b, "c.png", "d");
    undo(&mut b);
    assert_eq!((seen(&out), dir.join("c.png").exists(), Command::Undo.enabled(&b)), (vec!["a.png".into()], true, false));
    rename(&mut b, "c.png", "d");
    go(&mut b, "d.png");
    undo(&mut b);
    assert_eq!((seen(&out), dir.join("d.png").exists(), Command::Undo.enabled(&b)), (vec!["a.png".into()], true, false));
    // The place in your own order is that of the last move, whatever happened before it.
    let named = |all: &[&str]| all.iter().map(|n| dir.join(n)).collect::<Vec<_>>();
    bridgecraft_core::arranged::save(&dir, &named(&["d.png", "b.png", "raw.cr3"])).unwrap();
    b.act(Act::Refresh);
    settle_files(&mut b);
    go(&mut b, "b.png");
    rename(&mut b, "raw.cr3", "r");
    go(&mut b, "d.png");
    undo(&mut b);
    assert_eq!(bridgecraft_core::arranged::read(&dir).unwrap(), named(&["d.png", "r.cr3"]));
}

/// The drive they went to may be back later.
#[test]
fn a_move_back_that_moves_nothing_can_be_tried_again() {
    let (home, _s, mut b) = desk();
    let (dir, out) = (home.join("in"), home.join("out"));
    let order = ["c.png", "b.png", "a.png"].map(|n| dir.join(n));
    bridgecraft_core::arranged::save(&dir, &order).unwrap();
    pick(&mut b, &["b.png"]);
    b.act(Act::MoveFiles(out.clone(), false));
    until(&mut b, "it moved", |b| !b.moving.is_busy());
    fs::rename(out.join("b.png"), home.join("aside")).unwrap();
    b.act(Act::UndoRename);
    until(&mut b, "it tried", |b| !b.moving.is_busy());
    assert!(b.message.starts_with("Couldn't move") && Command::Undo.enabled(&b), "{}", b.message);
    fs::rename(home.join("aside"), out.join("b.png")).unwrap();
    b.act(Act::UndoRename);
    until(&mut b, "it came back", |b| !b.moving.is_busy());
    assert_eq!(bridgecraft_core::arranged::read(&dir).unwrap(), order);
}

/// A link isn't followed, so the names of the photos stay in the file it leads to.
#[cfg(unix)]
#[test]
fn an_order_that_cant_be_changed_is_said() {
    let (home, _s, mut b) = desk();
    let (dir, real) = (home.join("in"), home.join("order"));
    fs::create_dir(&real).unwrap();
    bridgecraft_core::arranged::save(&real, &["b.png", "a.png"].map(|n| real.join(n))).unwrap();
    std::os::unix::fs::symlink(real.join(".BridgeSort"), dir.join(".BridgeSort")).unwrap();
    pick(&mut b, &["b.png"]);
    b.act(Act::MoveFiles(home.join("out"), false));
    until(&mut b, "it moved", |b| !b.moving.is_busy());
    assert!(home.join("out/b.png").exists() && b.message.contains("Your own order couldn't be saved"), "{}", b.message);
}

/// Stands in for the computer's folder picker: open until something is put in.
fn stand_in(b: &mut Bridge) -> std::sync::Arc<std::sync::Mutex<Option<Option<PathBuf>>>> {
    let answer = std::sync::Arc::new(std::sync::Mutex::new(None));
    let its = answer.clone();
    b.moving.stand_in = Some(Box::pin(std::future::poll_fn(move |_| match its.lock().unwrap().take() { Some(a) => std::task::Poll::Ready(a), None => std::task::Poll::Pending })));
    answer
}

#[test]
fn a_folder_can_be_picked_and_the_window_goes_on_meanwhile() {
    let (home, s, mut b) = desk();
    pick(&mut b, &["b.png"]);
    b.act(Act::Ask(Dialog::MoveFiles));
    let answer = stand_in(&mut b);
    s.click_text(&mut b, "Browse…");
    // It is open. The window still draws and answers, and a second click opens no second one, which would panic here.
    s.click_text(&mut b, "Browse…");
    assert_eq!((b.forms.dialog, b.forms.move_to.as_str()), (Dialog::MoveFiles, ""));
    *answer.lock().unwrap() = Some(Some(home.join("out")));
    s.rest(&mut b);
    assert_eq!(b.forms.move_to, home.join("out").display().to_string());
    // Cancelled: what was there stays, and it can be opened again.
    let answer = stand_in(&mut b);
    s.click_text(&mut b, "Browse…");
    *answer.lock().unwrap() = Some(None);
    s.rest(&mut b);
    assert_eq!(b.forms.move_to, home.join("out").display().to_string());
    s.click_text(&mut b, "Move");
    until(&mut b, "it moved", |b| !b.moving.is_busy());
    assert_eq!(seen(&home.join("out")), ["b.png"]);
}

#[test]
fn a_picker_from_before_has_no_say_in_the_next_move() {
    let (home, s, mut b) = desk();
    pick(&mut b, &["b.png"]);
    b.act(Act::Ask(Dialog::MoveFiles));
    let late = stand_in(&mut b);
    s.click_text(&mut b, "Browse…");
    b.act(Act::Ask(Dialog::None));
    b.act(Act::Ask(Dialog::MoveFiles));
    *late.lock().unwrap() = Some(Some(home.join("out")));
    s.rest(&mut b);
    assert_eq!(b.forms.move_to, "");
}
