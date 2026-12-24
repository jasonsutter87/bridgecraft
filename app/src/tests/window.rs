//! Clicking and typing, the way a person does.
use super::*;

#[test]
fn stars_checkboxes_and_shortcuts_work_from_the_window() {
    let d = scratch();
    let home = scratch();
    for n in ["a.png", "b.jpg"] { picture(&d.join(n)) }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);

    s.click_text(&mut b, "a.png");
    assert_eq!(b.files.current().unwrap().name, "a.png");
    // The row above the name is: clear or reject, then five stars.
    let names = s.rest(&mut b).into_iter().filter(|t| t.text == "a.png").map(|t| t.at);
    let name = names.min_by(|a, b| a.min.x.total_cmp(&b.min.x)).expect("the name under the thumbnail");
    s.click(&mut b, pos2(name.min.x + 10.0 + 4.0 * 20.0, name.min.y - 11.0));
    settle(&mut b);
    assert_eq!(b.files.tags_of(&d.join("a.png")).rating, 4);
    assert_eq!(b.files.tags_of(&d.join("b.jpg")).rating, 0);
    assert_eq!(image::open(d.join("a.png")).unwrap().width(), 360, "a tagged picture still opens");

    s.click_text(&mut b, "JPEG image");
    assert_eq!(b.files.shown.len(), 1);
    s.click_text(&mut b, "JPEG image");
    assert_eq!(b.files.shown.len(), 2);

    for (menu, inside) in [("File", "New folder…"), ("Edit", "Select none"), ("View", "Refresh"), ("Label", "3 stars"), ("Tools", "Batch rename…"), ("Window", "Minimize"), ("Help", "Keyboard shortcuts")] {
        s.click_text(&mut b, menu);
        assert!(s.rest(&mut b).iter().any(|t| t.text == inside), "{menu} has no {inside}");
        s.click_text(&mut b, menu);
    }

    s.press(&mut b, keys_of(Command::SelectAll));
    assert_eq!(b.files.selected.len(), 2);
    s.press(&mut b, keys_of(Command::Bin));
    assert_eq!(b.forms.dialog, Dialog::Bin, "asks before moving anything");
    s.rest(&mut b);
    s.click_text(&mut b, "Cancel");
    assert!(b.forms.dialog == Dialog::None && d.join("a.png").exists());

    for v in [View::Details, View::List, View::Thumbnails] {
        b.act(Act::View(v));
        assert!(s.rest(&mut b).iter().any(|t| t.text == "a.png"), "{v:?}");
    }
    b.act(Act::NewFolder("Picks".into()));
    assert!(d.join("Picks").is_dir() && b.files.current().unwrap().name == "Picks");
    b.act(Act::NewFolder("Picks".into()));
    assert!(b.message.contains("already exists"));
}
