//! Every keyboard shortcut, and when it must do nothing.
use super::*;
use egui::{Key, KeyboardShortcut, Modifiers};

const fn plain(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::NONE, k) }

/// a.png, b.png and a folder `sub` with c.png, in a window.
fn desk() -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    fs::create_dir(d.join("sub")).unwrap();
    for n in ["a.png", "b.png", "sub/c.png"] { picture(&d.join(n)) }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle_files(&mut b);
    s.rest(&mut b);
    (d, home, s, b)
}

#[test]
fn keys_move_around_folders() {
    let (d, _home, s, mut b) = desk();
    s.press(&mut b, plain(Key::ArrowRight));
    assert_eq!(current(&b), "sub");
    s.press(&mut b, shortcut::OPEN);
    assert_eq!((names(&b), &b.history.place), (vec!["c.png"], &Place::Folder(d.join("sub"))));
    s.press(&mut b, shortcut::BACK);
    assert_eq!(b.history.place, Place::Folder(d.to_path_buf()));
    s.press(&mut b, shortcut::FORWARD);
    assert_eq!(b.history.place, Place::Folder(d.join("sub")));
    s.press(&mut b, shortcut::UP);
    assert_eq!(b.history.place, Place::Folder(d.to_path_buf()));
    picture(&d.join("new.png"));
    s.press(&mut b, shortcut::REFRESH);
    assert!(names(&b).contains(&"new.png"));
}

#[test]
fn keys_select() {
    let (_d, _home, s, mut b) = desk();
    b.look.columns = 2;
    for (k, now) in [(Key::ArrowDown, "sub"), (Key::ArrowRight, "a.png"), (Key::ArrowLeft, "sub"), (Key::ArrowUp, "sub")] {
        s.press(&mut b, plain(k));
        assert_eq!(current(&b), now, "{k:?}");
    }
    s.press(&mut b, shortcut::SELECT_ALL);
    assert_eq!(picked(&b).len(), 3);
}

#[test]
fn number_keys_rate_and_label() {
    let (d, _home, s, mut b) = desk();
    let p = d.join("a.png");
    b.act(Act::Pick(1));
    for n in [1, 2, 3, 4, 5, 0] {
        s.press(&mut b, shortcut::DIGITS[n]);
        settle_files(&mut b);
        assert_eq!(b.files.tags_of(&p).rating, n as i8);
    }
    for (n, label) in [(6, "Red"), (7, "Yellow"), (8, "Green"), (9, "Blue")] {
        s.press(&mut b, shortcut::DIGITS[n]);
        settle_files(&mut b);
        assert_eq!(b.files.tags_of(&p).label, label);
    }
    s.press(&mut b, plain(Key::Num3));
    settle_files(&mut b);
    assert_eq!(b.files.tags_of(&p).rating, 0, "outside review a number alone does nothing");
    assert_eq!(b.files.tags_of(&d.join("b.png")).rating, 0);
}

#[test]
fn keys_open_dialogs_and_undo() {
    let (d, _home, s, mut b) = desk();
    b.act(Act::Pick(1));
    for (key, dialog) in [(shortcut::RENAME, Dialog::Rename), (shortcut::BIN, Dialog::Bin), (shortcut::NEW_FOLDER, Dialog::NewFolder)] {
        s.press(&mut b, key);
        assert_eq!(b.forms.dialog, dialog);
        // An open dialog keeps the keys to itself.
        s.press(&mut b, shortcut::SELECT_ALL);
        assert_eq!(picked(&b), ["a.png"]);
        s.press(&mut b, plain(Key::Escape));
        assert_eq!(b.forms.dialog, Dialog::None);
        s.rest(&mut b); // its text box lets go of the keyboard
    }
    b.forms.rename.pattern = "z".into();
    b.act(Act::Rename);
    assert!(d.join("z.png").exists());
    s.press(&mut b, shortcut::UNDO);
    assert!(d.join("a.png").exists() && !d.join("z.png").exists());
}

#[test]
fn keys_do_nothing_when_there_is_nothing_to_do() {
    let (d, _home, s, mut b) = desk();
    for key in [shortcut::RENAME, shortcut::BIN, shortcut::OPEN, shortcut::REVIEW, shortcut::UNDO, shortcut::BACK, shortcut::FORWARD] {
        s.press(&mut b, key);
        assert!(b.forms.dialog == Dialog::None && !b.review && b.history.place == Place::Folder(d.to_path_buf()), "{key:?}");
    }
    b.act(Act::Pick(1));
    b.act(Act::NewCollection("Some".into()));
    b.act(Act::Go(Place::Collection("Some".into())));
    for key in [shortcut::NEW_FOLDER, shortcut::UP] {
        s.press(&mut b, key);
        assert!(b.forms.dialog == Dialog::None && matches!(b.history.place, Place::Collection(_)), "{key:?} needs a folder");
    }
}

#[test]
fn typing_is_not_a_shortcut() {
    let (_d, _home, s, mut b) = desk();
    b.act(Act::Pick(1));
    s.press(&mut b, shortcut::FIND);
    s.rest(&mut b);
    s.frame(&mut b, vec![egui::Event::Text("b".into())]);
    assert_eq!((b.files.filter.text.as_str(), names(&b)), ("b", vec!["sub", "b.png"]));
    for key in [shortcut::RENAME, shortcut::REVIEW, plain(Key::ArrowRight), plain(Key::Num4)] { s.press(&mut b, key) }
    settle_files(&mut b);
    assert!(b.forms.dialog == Dialog::None && !b.review && b.files.tags.values().all(|t| t.rating == 0));
}
