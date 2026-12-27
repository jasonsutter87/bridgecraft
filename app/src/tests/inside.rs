//! View > Show files of subfolders.
use super::*;

fn desk() -> (Scratch, Screen, Bridge) {
    let home = scratch();
    fs::create_dir_all(home.join("in/trip/day 1")).unwrap();
    fs::create_dir(home.join("out")).unwrap();
    for n in ["in/a.png", "in/trip/a.png", "in/trip/day 1/b.png"] { picture(&home.join(n)) }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &home.join("in"), &home);
    b.look.left_top = 1;
    settle_files(&mut b);
    (home, s, b)
}
fn has(t: &[Text], what: &str) -> bool { t.iter().any(|t| t.text == what) }

#[test]
fn one_view_has_the_files_of_all_folders_and_says_where_they_are() {
    let (home, s, mut b) = desk();
    assert_eq!(names(&b), ["trip", "a.png"]);
    b.act(Act::Inside(true));
    settle_files(&mut b);
    assert_eq!(names(&b), ["a.png", "a.png", "b.png"]);
    for v in [View::Thumbnails, View::Details, View::List] {
        b.act(Act::View(v));
        let t = s.rest(&mut b);
        assert!(has(&t, "With subfolders") && t.iter().any(|t| t.text.starts_with("trip") && t.at.min.x > 250.0), "{v:?}: {:?}", t.iter().map(|t| &t.text).collect::<Vec<_>>());
    }
    // An order belongs to one folder, but files can still be tagged, moved and renamed where they are.
    b.act(Act::SelectAll);
    assert!(!b.can_arrange() && b.can_drag() && !Command::NewFolder.enabled(&b));
    b.act(Act::Tag(Edit::Rating(3)));
    until(&mut b, "tagged", |b| b.tagger.pending == 0);
    assert_eq!(meta::read(&home.join("in/trip/day 1/b.png")).unwrap().rating, 3);
    // What others add deep inside shows up by itself.
    picture(&home.join("in/trip/day 1/c.png"));
    until(&mut b, "the new one", |b| names(b).contains(&"c.png"));
    let i = names(&b).iter().position(|n| *n == "b.png").unwrap();
    b.act(Act::Pick(i));
    b.act(Act::MoveFiles(home.join("out"), false));
    until(&mut b, "it moved", |b| !b.moving.is_busy());
    assert!(home.join("out/b.png").exists() && b.open.inside && !names(&b).contains(&"b.png"));
    s.click_text(&mut b, "With subfolders");
    settle_files(&mut b);
    assert_eq!((names(&b), b.open.inside), (vec!["trip", "a.png"], false));
}

#[test]
fn going_elsewhere_ends_it_and_a_stop_keeps_what_was_found() {
    let (home, _s, mut b) = desk();
    b.act(Act::Inside(true));
    b.act(Act::Go(Place::Folder(home.join("out"))));
    assert!(!b.open.inside && names(&b).is_empty());
    for n in 0..300 { fs::create_dir_all(home.join(format!("many/{n}/x"))).unwrap(); fs::write(home.join(format!("many/{n}/x/{n}.txt")), "x").unwrap() }
    b.act(Act::Go(Place::Folder(home.join("many"))));
    b.patience.files = Duration::ZERO;
    b.act(Act::Inside(true));
    b.act(Act::StopReading);
    until(&mut b, "it ended", |b| b.open.walked().is_none());
    let found = names(&b).len();
    throughout(&mut b, "the rest stays away", |b| names(b).len() == found);
    b.act(Act::Refresh);
    until(&mut b, "all are there", |b| b.open.walked().is_none() && names(b).len() == 300);
}
