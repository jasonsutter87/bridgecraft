//! Hidden files and folders: left out until the person asks for them.
use super::*;

/// A picture, a folder with one inside, and a hidden one of each.
fn desk() -> (Scratch, Scratch) {
    let (d, home) = (scratch(), scratch());
    picture(&d.join("a.jpg"));
    picture(&d.join(".b.jpg"));
    for n in ["sub", ".cache"] { fs::create_dir(d.join(n)).unwrap(); picture(&d.join(n).join("in.jpg")); }
    (d, home)
}

#[test]
fn hidden_files_show_when_asked_for_and_that_is_remembered() {
    let (d, home) = desk();
    let s = Screen::new(vec2(1360.0, 860.0));
    // The tree starts at home, where the app's settings are too.
    drop(home);
    let mut b = open(&s.ctx, &d, &d);
    settle_files(&mut b);
    b.look.left_top = 1;
    let on_screen = |s: &Screen, b: &mut Bridge, what: &str| s.rest(b).iter().filter(|t| t.text == what).count();
    assert_eq!((on_screen(&s, &mut b, "sub"), on_screen(&s, &mut b, ".cache"), names(&b)), (2, 0, vec!["config", "sub", "a.jpg"]));
    s.click_text(&mut b, "View");
    s.click_text(&mut b, "Show hidden files");
    assert_eq!(names(&b), [".cache", "config", "sub", ".b.jpg", "a.jpg"]);
    s.press(&mut b, egui::KeyboardShortcut::new(Default::default(), egui::Key::Escape));
    assert_eq!(on_screen(&s, &mut b, ".cache"), 2, "in the files and in the tree");
    settle_files(&mut b);
    let mut again = open(&egui::Context::default(), &d, &d);
    assert_eq!(names(&again), [".cache", "config", "sub", ".b.jpg", "a.jpg"], "remembered");
    again.act(Act::Hidden(false));
    assert_eq!(names(&again), ["config", "sub", "a.jpg"]);
    assert_eq!(names(&open(&egui::Context::default(), &d, &d)), ["config", "sub", "a.jpg"]);
}

#[test]
fn switching_is_no_news_and_the_rest_carries_on() {
    let (d, home) = desk();
    let mut b = open(&egui::Context::default(), &d, &home);
    settle_files(&mut b);
    b.act(Act::Pick(1));
    for on in [true, false, true] {
        b.act(Act::Hidden(on));
        let wanted = if on { vec![".cache", "sub", ".b.jpg", "a.jpg"] } else { vec!["sub", "a.jpg"] };
        settle_files(&mut b);
        throughout(&mut b, "nothing comes or goes by itself", |b| names(b) == wanted && picked(b) == ["a.jpg"] && b.message.is_empty());
    }
    // What we write for a moment while saving stays out even now, and new files still show up.
    fs::write(d.join(".bridgecraft-1-2.tmp"), "").unwrap();
    picture(&d.join(".c.jpg"));
    until(&mut b, "a new hidden file", |b| names(b) == [".cache", "sub", ".b.jpg", ".c.jpg", "a.jpg"]);
    b.act(Act::Hidden(false));
    fs::remove_file(d.join(".c.jpg")).unwrap();
    throughout(&mut b, "a hidden file is gone", |b| names(b) == ["sub", "a.jpg"]);
}

#[test]
fn a_hidden_folder_opens_by_its_path() {
    let (d, home) = desk();
    let b = open(&egui::Context::default(), &d.join(".cache"), &home);
    assert_eq!((names(&b), &b.history.place), (vec!["in.jpg"], &Place::Folder(d.join(".cache"))));
}
