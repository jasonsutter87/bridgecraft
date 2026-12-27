//! Finding copies, choosing one to keep, and asking before the rest go.
use super::*;

fn copies() -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    fs::create_dir(d.join("old")).unwrap();
    picture(&d.join("a.png"));
    for n in ["old/a.png", "old/copy of a with quite a long name.png"] { fs::copy(d.join("a.png"), d.join(n)).unwrap(); }
    image::RgbImage::new(20, 20).save(d.join("other.png")).unwrap();
    let s = Screen::new(vec2(820.0, 520.0));
    let b = open(&s.ctx, &d, &home);
    (d, home, s, b)
}

fn look(b: &mut Bridge) {
    b.act(Act::Ask(Dialog::Duplicates));
    b.act(Act::FindDuplicates);
    until(b, "the search is done", |b| b.duplicates.found.is_some());
}

#[test]
fn copies_are_shown_and_nothing_goes_without_a_yes() {
    let (d, _home, s, mut b) = copies();
    look(&mut b);
    let sets = &b.duplicates.found.as_ref().unwrap().sets;
    assert_eq!((sets.len(), sets[0].copies.len(), sets[0].copies[sets[0].kept()].entry.path.clone()), (1, 3, d.join("a.png")));
    let has = |t: &[Text], what: &str| t.iter().any(|t| t.text == what);
    let t = s.rest(&mut b);
    assert!(has(&t, "Keep") && t.iter().filter(|t| t.text == "Duplicate").count() == 2, "each says what happens to it");
    let window = Rect::from_min_size(pos2(0.0, 0.0), s.size);
    let button = format!("Move 2 duplicates to the {}…", bridgecraft_core::discard::NAME);
    assert!(t.iter().filter(|t| t.text == button).all(|t| window.contains_rect(t.at)) && has(&t, &button), "it fits the smallest window");
    // Without the question, the act alone does nothing.
    b.act(Act::ClearDuplicates);
    s.click_text(&mut b, &button);
    assert!(b.duplicates.sure && has(&s.rest(&mut b), "Yes, move"));
    // Another choice asks again.
    s.click_text(&mut b, "Duplicate");
    assert!(!b.duplicates.sure);
    let sets = &b.duplicates.found.as_ref().unwrap().sets;
    assert_ne!(sets[0].copies[sets[0].kept()].entry.path, d.join("a.png"));
    s.click_text(&mut b, "None");
    s.rest(&mut b);
    b.duplicates.sure = true;
    b.act(Act::ClearDuplicates);
    b.act(Act::Ask(Dialog::None));
    assert!(b.duplicates.found.is_none());
    for n in ["a.png", "old/a.png", "old/copy of a with quite a long name.png", "other.png"] { assert!(d.join(n).exists(), "{n}") }
}

/// As if the others had gone to the trash, which tests leave alone.
#[test]
fn collections_get_the_kept_one() {
    let (d, _home, _s, mut b) = copies();
    let (kept, gone) = (d.join("a.png"), d.join("old/a.png"));
    let both = [gone.clone(), kept.clone()];
    b.change_library(move |l| { l.add("best", &both); });
    look(&mut b);
    fs::remove_file(&gone).unwrap();
    b.after_clearing(bridgecraft_core::duplicates::Cleared { moved: vec![(gone, kept.clone())], problems: vec!["b.png: it changed since".into()] });
    assert!(b.message.starts_with("Moved 1 duplicate to the") && b.message.ends_with("One stayed: b.png: it changed since"), "{}", b.message);
    assert!(b.forms.dialog == Dialog::None && b.library.collections["best"] == [kept]);
}

#[test]
fn closing_the_window_ends_the_search() {
    let (_d, _home, _s, mut b) = copies();
    b.act(Act::Ask(Dialog::Duplicates));
    b.act(Act::FindDuplicates);
    b.act(Act::Ask(Dialog::None));
    throughout_short(&mut b);
    assert!(b.duplicates.found.is_none() && b.forms.dialog == Dialog::None);
}
fn throughout_short(b: &mut Bridge) { for _ in 0..20 { until(b, "", |_| true); std::thread::sleep(Duration::from_millis(5)) } }

#[test]
fn a_library_of_another_app_is_not_searched() {
    let (d, _home, s, mut b) = copies();
    let library = d.join("Mine.photoslibrary");
    fs::rename(d.join("old"), &library).unwrap();
    b.act(Act::Go(Place::Folder(library)));
    settle_files(&mut b);
    b.act(Act::Ask(Dialog::Duplicates));
    b.act(Act::FindDuplicates);
    let t = s.rest(&mut b);
    assert!(t.iter().any(|t| t.text.starts_with("This folder belongs to an app")) && t.iter().any(|t| t.text == "Look"), "nothing runs");
    assert!(b.duplicates.found.is_none());
}
