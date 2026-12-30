//! The open place: what going elsewhere resets, and what a change in it leaves alone.
use super::*;

/// A folder with a picture and a folder in it.
fn desk() -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    fs::create_dir(d.join("sub")).unwrap();
    picture(&d.join("a.png"));
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle_files(&mut b);
    (d, home, s, b)
}

#[test]
fn going_elsewhere_leaves_review_and_what_was_said_behind() {
    let (d, _home, _s, mut b) = desk();
    b.act(Act::Pick(1));
    b.act(Act::Review(true));
    (b.message, b.look.reveal) = ("before".into(), false);
    b.act(Act::Go(Place::Folder(d.join("sub"))));
    assert_eq!((b.review, b.look.reveal, b.message.as_str()), (false, true, ""));
    // Why a folder can't be shown stays with that folder.
    b.act(Act::Go(Place::Folder(d.join("none"))));
    assert!(b.open.trouble.is_some() && b.message.starts_with("Can't open"), "{}", b.message);
    b.act(Act::Back);
    assert_eq!((b.open.trouble.as_deref(), b.message.as_str()), (None, ""));
}

/// macOS can't be made to refuse a folder in a test, so what it leads to is set here. core/src/access.rs has the rest.
#[test]
fn a_folder_that_macos_refused_leads_to_its_settings_until_another_is_opened() {
    const BUTTON: &str = "Open System Settings";
    let (d, _home, s, mut b) = desk();
    b.act(Act::Go(Place::Folder(d.join("none"))));
    let has = |b: &mut Bridge| s.rest(b).iter().any(|t| t.text == BUTTON);
    assert!(b.open.settings.is_none() && !has(&mut b), "it isn't there, which no setting changes");
    b.open.settings = Some("page");
    assert!(has(&mut b));
    b.act(Act::Go(Place::Folder(d.join("sub"))));
    assert!(b.open.settings.is_none() && !has(&mut b));
}

#[test]
fn files_stay_while_their_place_is_read_again_but_not_for_another() {
    let (d, _home, _s, mut b) = desk();
    b.patience.files = Duration::ZERO;
    b.act(Act::Refresh);
    assert_eq!(names(&b), ["sub", "a.png"]);
    until(&mut b, "it is read", |b| b.open.opening.is_none());
    b.act(Act::Go(Place::Folder(d.join("sub"))));
    assert!(names(&b).is_empty());
}

#[test]
fn a_folder_that_comes_back_is_shown_without_the_complaint() {
    let (d, _home, _s, mut b) = desk();
    let later = d.join("later");
    b.act(Act::Go(Place::Folder(later.clone())));
    assert!(b.open.trouble.is_some() && !Command::NewFolder.enabled(&b));
    fs::create_dir(&later).unwrap();
    picture(&later.join("x.png"));
    until(&mut b, "it is there", |b| names(b) == ["x.png"]);
    assert!(b.open.trouble.is_none() && Command::NewFolder.enabled(&b));
}

/// Filtering a large folder takes a moment, so it isn't done for every bit of news.
#[test]
fn news_that_comes_while_filtering_rests_is_filtered_later() {
    const AGES: Duration = Duration::from_secs(3600);
    for (others, waits) in [(1000, true), (999, false)] {
        let (d, home) = (scratch(), scratch());
        picture(&d.join("a.png"));
        for n in 0..others { fs::write(d.join(format!("{n}.txt")), "").unwrap() }
        let mut b = open(&egui::Context::default(), &d, &home);
        settle(&mut b);
        b.files.filter.toggle(Facet::Rating, "0");
        b.files.refilter();
        b.act(Act::Pick(names(&b).iter().position(|n| *n == "a.png").unwrap()));
        b.filtered_just_now(AGES);
        b.act(Act::Tag(Edit::Rating(4)));
        until(&mut b, "tagged", |b| b.tagger.pending == 0);
        assert_eq!(names(&b).contains(&"a.png"), waits, "{others}");
        // What came in meanwhile isn't forgotten.
        b.filtered_just_now(Duration::ZERO);
        b.collect_tags();
        assert!(!names(&b).contains(&"a.png") && names(&b).len() == others);
    }
}
