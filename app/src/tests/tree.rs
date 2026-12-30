//! The Folders panel: counts, looking for a folder, and opening and closing all of them.
use super::*;
use crate::tree::Count;

fn desk() -> (Scratch, Screen, Bridge) {
    let home = scratch();
    for n in ["Documents/taxes", "trips/rome/day 1", "trips/oslo", "work"] { fs::create_dir_all(home.join(n)).unwrap() }
    for n in ["trips/a.png", "trips/rome/b.png", "trips/rome/c.png", "trips/rome/day 1/d.png", "Documents/e.png"] { picture(&home.join(n)) }
    let s = Screen::new(vec2(1360.0, 1200.0));
    let mut b = open(&s.ctx, &home.join("trips"), &home);
    b.look.left_top = 1;
    (home, s, b)
}
/// The names in the left column.
fn left(s: &Screen, b: &mut Bridge) -> Vec<String> { s.rest(b).into_iter().filter(|t| t.at.max.x < 300.0).map(|t| t.text).collect() }
fn shows(all: &[String], what: &str) -> bool { all.iter().any(|t| t == what) }
fn wait(s: &Screen, b: &mut Bridge, what: &str, ok: impl Fn(&Bridge, &[String]) -> bool) {
    let start = Instant::now();
    loop {
        let all = left(s, b);
        if ok(b, &all) { return }
        assert!(start.elapsed() < WAIT, "never came: {what}. {all:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn photos_are_counted_but_not_in_folders_the_system_may_ask_about() {
    let (home, s, mut b) = desk();
    b.unfold(&home.join("trips"));
    let count = |b: &Bridge, n: &str| b.sidebar.shown.count(&home.join(n));
    wait(&s, &mut b, "the counts", |b, _| count(b, "trips") == Some(Count::Photos(1)) && count(b, "trips/rome") == Some(Count::Photos(2)) && count(b, "trips/rome/day 1") == Some(Count::Photos(1)));
    for _ in 0..10 { left(&s, &mut b); std::thread::sleep(Duration::from_millis(5)) }
    assert_eq!((count(&b, "Documents"), count(&b, "work")), (None, None), "until they are opened");
    // Another app adds one to the open folder.
    picture(&home.join("trips/new.png"));
    wait(&s, &mut b, "the new count", |b, _| count(b, "trips") == Some(Count::Photos(2)));
}

/// macOS would ask about Documents as soon as the window opens.
#[cfg(target_os = "macos")]
#[test]
fn a_favorite_in_such_a_folder_is_counted_once_the_person_goes_there() {
    let (home, s, mut b) = desk();
    let taxes = home.join("Documents/taxes");
    picture(&taxes.join("t.png"));
    b.act(Act::Favorite(taxes.clone()));
    wait(&s, &mut b, "the other count", |b, all| shows(all, "taxes") && b.sidebar.shown.count(&home.join("trips")).is_some());
    for _ in 0..10 { left(&s, &mut b); std::thread::sleep(Duration::from_millis(5)) }
    assert_eq!(b.sidebar.shown.count(&taxes), None);
    b.act(Act::Go(Place::Folder(taxes.clone())));
    wait(&s, &mut b, "its count", |b, _| b.sidebar.shown.count(&taxes) == Some(Count::Photos(1)));
}

/// A large drive would keep it busy long after the pointer went on.
#[test]
fn counting_a_folder_with_all_inside_ends_with_the_pointer() {
    let (home, s, b) = desk();
    let trips = home.join("trips");
    let b = std::cell::RefCell::new(b);
    wait(&s, &mut b.borrow_mut(), "the count", |b, _| b.sidebar.shown.count(&trips) == Some(Count::Photos(1)));
    egui::__run_test_ui(|ui| b.borrow_mut().about_folder(ui, &trips));
    let mut b = b.into_inner();
    b.sidebar.shown.set_inside(Some(4));
    for _ in 0..3 { b.count_photos() }
    assert!(b.sidebar.shown.counts_inside(), "a finished count is kept");
    egui::__run_test_ui(|ui| b.about_folder(ui, &trips));
    b.sidebar.shown.set_inside(None);
    b.count_photos();
    assert!(b.sidebar.shown.counts_inside(), "the pointer is still there");
    b.count_photos();
    assert!(!b.sidebar.shown.counts_inside(), "nobody waits for it any more");
}

#[test]
fn a_favorite_is_in_the_tree_and_says_when_it_is_gone() {
    let (home, s, mut b) = desk();
    let away = scratch();
    let far = away.join("on a drive");
    fs::create_dir(&far).unwrap();
    picture(&far.join("a.png"));
    b.act(Act::Favorite(far.clone()));
    wait(&s, &mut b, "its count", |b, all| shows(all, "on a drive") && b.sidebar.shown.count(&far) == Some(Count::Photos(1)));
    fs::rename(&far, away.join("elsewhere")).unwrap();
    b.act(Act::Refresh);
    wait(&s, &mut b, "that it is gone", |b, all| b.sidebar.shown.count(&far) == Some(Count::Gone) && shows(all, "Not ready"));
    fs::rename(away.join("elsewhere"), &far).unwrap();
    b.act(Act::Refresh);
    wait(&s, &mut b, "that it is back", |_, all| !shows(all, "Not ready"));
    b.act(Act::Favorite(far.clone()));
    assert!(!shows(&left(&s, &mut b), "on a drive") && far.join("a.png").exists() && home.exists());
}

#[test]
fn a_folder_is_found_by_its_name() {
    let (_home, s, mut b) = desk();
    assert!(!shows(&left(&s, &mut b), "day 1"));
    b.sidebar.shown.words = "DAY".into();
    wait(&s, &mut b, "the folder", |_, all| shows(all, "day 1") && shows(all, "rome") && !shows(all, "work"));
    s.click_text(&mut b, "day 1");
    settle_files(&mut b);
    assert_eq!(names(&b), ["d.png"]);
    b.sidebar.shown.words = "no such folder".into();
    wait(&s, &mut b, "that there is none", |_, all| shows(all, "No folder has this in its name"));
    b.sidebar.shown.words.clear();
    assert!(shows(&left(&s, &mut b), "work"), "the whole tree again");
}

#[test]
fn all_folders_open_and_close() {
    let (home, s, mut b) = desk();
    b.unfold(&home);
    wait(&s, &mut b, "all of them", |b, all| ["taxes", "rome", "day 1", "oslo"].iter().all(|n| shows(all, n)) && !b.sidebar.shown.is_unfolding());
    let button = s.rest(&mut b).iter().find(|t| t.text == "Find a folder").map(|t| t.at.center());
    assert!(button.is_some());
    b.sidebar.shown.close_all();
    let all = left(&s, &mut b);
    assert!(shows(&all, "trips") && !shows(&all, "rome") && !shows(&all, "taxes"), "{all:?}");
}

/// On a slow disk, the folder above it may take a while to open.
#[test]
fn unfolding_waits_for_the_folder_above() {
    let (home, s, mut b) = desk();
    let mut slow = crate::opening::Branch::default();
    slow.note = "Opening…";
    b.sidebar.tree.insert(home.to_path_buf(), slow);
    b.unfold(&home.join("trips"));
    for _ in 0..4 { left(&s, &mut b); }
    assert!(b.sidebar.shown.is_unfolding());
    b.sidebar.replant();
    wait(&s, &mut b, "all in it", |b, all| shows(all, "day 1") && !b.sidebar.shown.is_unfolding());
}

/// Hundreds of folders open a few at a time, and it stops at some point.
#[test]
fn a_very_large_tree_doesnt_hold_up_the_window() {
    let (home, s, mut b) = desk();
    for n in 0..40 { for m in 0..12 { fs::create_dir_all(home.join(format!("trips/{n:02}/{m:02}"))).unwrap() } }
    b.act(Act::Refresh);
    b.unfold(&home.join("trips"));
    let start = Instant::now();
    let (mut frames, mut before) = (0, 0);
    while b.sidebar.shown.is_unfolding() {
        s.frame(&mut b, vec![]);
        // Counted, because how long a frame takes depends on what else the computer does.
        let now = b.sidebar.shown.opened();
        assert!(now <= before + crate::tree::EACH_FRAME, "{before} and then {now}");
        (frames, before) = (frames + 1, now);
        // Reading so many folders can take GitHub's computers with Windows more than the usual wait.
        assert!(start.elapsed() < WAIT * 6, "it goes on for ever");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(frames > 30, "some in each frame, {frames}");
}
