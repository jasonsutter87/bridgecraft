//! What can be done with a folder in the sidebar.
use super::*;
use bridgecraft_core::discard;

/// Instead of the real trash.
fn away(all: &[PathBuf]) -> Result<(), String> { all.iter().try_for_each(|p| fs::remove_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))) }
fn desk() -> (Scratch, Screen, Bridge) {
    let home = scratch();
    for n in ["Pictures", "trips/rome/day 1", "trips/oslo", "work"] { fs::create_dir_all(home.join(n)).unwrap() }
    picture(&home.join("trips/rome/a.png"));
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &home.join("trips/rome"), &home);
    b.to_bin = away;
    b.look.left_top = 1;
    (home, s, b)
}
fn place(b: &Bridge) -> &Path { match &b.history.place { Place::Folder(p) => p, p => panic!("{p:?}") } }
fn menu(s: &Screen, b: &mut Bridge, row: &str) -> Vec<String> {
    let at = s.rest(b).iter().find(|t| t.text == row && t.at.max.x < 300.0).unwrap_or_else(|| panic!("{row} is not in the sidebar")).at.center();
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() };
    s.frame(b, vec![egui::Event::PointerMoved(at)]);
    s.frame(b, vec![button(true)]);
    s.frame(b, vec![button(false)]);
    s.rest(b).into_iter().map(|t| t.text).collect()
}
fn has(all: &[String], what: &str) -> bool { all.iter().any(|t| t.contains(what)) }

#[test]
fn a_folder_of_the_tree_goes_to_the_trash_after_a_question() {
    let (home, s, mut b) = desk();
    assert!(has(&menu(&s, &mut b, "work"), "Move folder to"));
    s.click_text(&mut b, &format!("Move folder to {}…", discard::NAME));
    assert!(b.forms.dialog == Dialog::BinFolder && home.join("work").exists());
    assert!(s.rest(&mut b).iter().any(|t| t.text.contains("Move the folder work and everything in it")));
    s.click_text(&mut b, "Cancel");
    settle_files(&mut b);
    b.act(Act::BinFolder);
    assert!(home.join("work").exists(), "the answer was no");
    b.act(Act::AskBinFolder(home.join("work")));
    // The window's title says the same as its button, which comes after it.
    let words = format!("Move folder to {}", discard::NAME);
    let button = s.rest(&mut b).iter().rfind(|t| t.text == words).unwrap().at.center();
    settle_files(&mut b);
    s.click(&mut b, button);
    assert!(!home.join("work").exists() && home.join("trips/rome/a.png").exists());
    assert_eq!((place(&b), b.message.as_str()), (&*home.join("trips/rome"), &*format!("Moved work to the {}", discard::NAME)), "the open folder stays open");
    assert!(!s.rest(&mut b).iter().any(|t| t.text == "work"), "and the tree knows");
}

#[test]
fn the_open_folder_or_one_around_it_leads_to_one_that_is_still_there() {
    let (home, _s, mut b) = desk();
    b.act(Act::Go(Place::Folder(home.join("trips/rome/day 1"))));
    b.act(Act::Go(Place::Folder(home.join("work"))));
    b.act(Act::Go(Place::Folder(home.join("trips/rome"))));
    b.act(Act::AskBinFolder(home.join("trips")));
    b.act(Act::BinFolder);
    assert_eq!(place(&b), &**home);
    assert!(names(&b).contains(&"work") && !names(&b).contains(&"trips"));
    b.act(Act::Back);
    assert_eq!(place(&b), &*home.join("work"));
    assert!(!Command::Back.enabled(&b), "the ones that are gone aren't in the way back");
}

/// The tree shows links to folders too, and what is behind one has another name there.
#[cfg(unix)]
#[test]
fn nor_can_it_go_through_a_link() {
    let (home, _s, b) = desk();
    let up = home.join("trips/oslo/up");
    std::os::unix::fs::symlink(home.parent().unwrap(), &up).unwrap();
    let same = up.join(home.file_name().unwrap());
    for p in [same.clone(), same.join("Pictures"), same.join("config"), up] { assert!(!b.can_bin_folder(&p), "{}", p.display()) }
    assert!(b.can_bin_folder(&same.join("work")), "others still can");
    assert!(!b.can_bin_folder(&home.join("gone")));
    // On disks that ignore case, this is the same folder.
    assert!(!b.can_bin_folder(&home.join("pictures")));
}

#[test]
fn nor_can_the_folder_of_a_cloud() {
    let (home, _s, b) = desk();
    for n in ["Dropbox", "OneDrive - Acme", "Google Drive", "Boxes", "trips/Dropbox"] {
        fs::create_dir(home.join(n)).unwrap();
        assert_eq!(b.can_bin_folder(&home.join(n)), n.contains("Boxes") || n.contains('/'), "{n}");
    }
    if !cfg!(target_os = "macos") { return }
    for n in ["Application Support", "Mobile Documents/com~apple~CloudDocs"] {
        fs::create_dir_all(home.join("Library").join(n)).unwrap();
        assert!(!b.can_bin_folder(&home.join("Library").join(n)), "{n}");
    }
    let cloud = home.join("Library/CloudStorage/Box");
    fs::create_dir_all(cloud.join("trip")).unwrap();
    assert!(!b.can_bin_folder(&cloud) && !b.can_bin_folder(cloud.parent().unwrap().parent().unwrap()) && b.can_bin_folder(&cloud.join("trip")));
}

/// Their small pictures would stay on this computer.
#[test]
fn photos_in_a_folder_that_goes_are_forgotten() {
    use bridgecraft_core::kept::{Kept, MOST};
    let (home, _s, mut b) = desk();
    let saved = home.join("saved");
    let kept = Kept::new(saved.clone(), MOST);
    let deep = home.join("trips/rome/day 1/deep.png");
    picture(&deep);
    let other = home.join("work/w.png");
    picture(&other);
    for p in [&deep, &other, &home.join("trips/rome/a.png")] { kept.put(p, crate::thumbs::THUMB, &image::RgbaImage::from_pixel(9, 9, image::Rgba([9, 9, 9, 255]))) }
    b.thumbs.kept = Some(std::sync::Arc::new(kept));
    let n = || fs::read_dir(&saved).unwrap().count();
    assert_eq!(n(), 3);
    settle_files(&mut b);
    b.act(Act::AskBinFolder(home.join("trips")));
    b.act(Act::BinFolder);
    assert_eq!((home.join("trips").exists(), n(), b.thumbs.kept.as_ref().unwrap().get(&other, crate::thumbs::THUMB).is_some()), (false, 1, true));
}

#[test]
fn what_is_needed_can_not_go() {
    let (home, s, mut b) = desk();
    for p in [home.to_path_buf(), home.join("Pictures"), home.join("config"), home.parent().unwrap().into(), "/".into()] {
        assert!(!b.can_bin_folder(&p), "{}", p.display());
        b.act(Act::AskBinFolder(p));
        assert_eq!(b.forms.dialog, Dialog::None);
    }
    #[cfg(unix)]
    assert!(!b.can_bin_folder(Path::new("/usr")));
    assert!(!has(&menu(&s, &mut b, "Pictures"), "Move folder to"));
    // It says so if the system refuses, and nothing else changes.
    b.to_bin = |_| Err("trips: it is locked".into());
    b.act(Act::AskBinFolder(home.join("trips")));
    b.act(Act::BinFolder);
    assert_eq!((place(&b), names(&b), b.message.as_str()), (&*home.join("trips/rome"), vec!["day 1", "a.png"], "Couldn't move trips: it is locked"));
}

#[test]
fn favorites_only_offer_to_take_it_off_the_list() {
    let (home, s, mut b) = desk();
    b.act(Act::Favorite(home.join("work")));
    b.look.left_top = 0;
    let all = menu(&s, &mut b, "work");
    assert!(has(&all, "Remove from Favorites") && !has(&all, "Move folder to"));
}

#[test]
fn the_keyboard_does_it_too() {
    let (home, s, mut b) = desk();
    s.rest(&mut b);
    for _ in 0..200 {
        s.press(&mut b, egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::Tab));
        s.press(&mut b, keys_of(Command::Bin));
        if b.forms.dialog != Dialog::None && b.forms.going == home.join("work") { return assert_eq!(b.forms.dialog, Dialog::BinFolder) }
        b.forms.dialog = Dialog::None;
    }
    panic!("the folder never got the keyboard");
}

/// The folder tree refuses these, and so does the list of files.
#[test]
fn a_folder_that_is_needed_stays_when_selected_among_the_files() {
    let (d, home) = (scratch(), scratch());
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    b.to_bin = |all| all.iter().try_for_each(|p| fs::remove_dir_all(p).map_err(|e| e.to_string()));
    fs::create_dir_all(home.join("config")).unwrap();
    fs::create_dir(home.join("other")).unwrap();
    b.act(Act::Go(Place::Folder(home.to_path_buf())));
    settle_files(&mut b);
    b.act(Act::SelectAll);
    b.discard();
    assert!(home.join("config").exists() && home.join("other").exists(), "nothing goes when one of them has to stay");
    assert!(b.message.starts_with("config stays"), "{}", b.message);
    let other = b.files.position(&home.join("other")).unwrap();
    b.act(Act::Pick(other));
    b.discard();
    assert!(home.join("config").exists() && !home.join("other").exists());
}
