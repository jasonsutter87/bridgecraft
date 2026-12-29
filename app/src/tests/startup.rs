//! Where the app opens, and what it remembers.
use super::*;
use std::collections::HashMap;

fn start(home: &Path, at: Option<&Path>) -> Bridge {
    let s = Screen::new(vec2(1360.0, 860.0));
    Bridge::new(&s.ctx, Setup { start: at.map(Path::to_path_buf), home: home.into(), config: home.join("config"), thumbnails: None, web: no_web(), drives: std::sync::Arc::new(NoDrives), updates: updates::none(), sight: crate::sight::Source::real() })
}
fn place(b: &Bridge) -> PathBuf { match &b.history.place { Place::Folder(p) => p.clone(), p => panic!("{p:?}") } }

#[test]
fn it_opens_in_the_last_folder() {
    let (home, a, z) = (scratch(), scratch(), scratch());
    fs::create_dir(home.join("Pictures")).unwrap();
    picture(&z.join("x.png"));
    assert_eq!(place(&start(&home, None)), home.join("Pictures"), "the first time");
    { let mut b = start(&home, Some(&a)); b.act(Act::Go(Place::Folder(z.to_path_buf()))); }
    assert_eq!(place(&start(&home, None)), *z);
    // What is asked for comes first, and a file shows its folder.
    assert_eq!(place(&start(&home, Some(&a))), *a);
    let b = start(&home, Some(&z.join("x.png")));
    assert_eq!((place(&b), picked(&b)), (z.to_path_buf(), vec!["x.png"]));
    drop(b);
    // While the folder is away, it opens as the first time, and goes back once it is there.
    let away = z.with_extension("away");
    fs::rename(&*z, &away).unwrap();
    assert_eq!(place(&start(&home, None)), home.join("Pictures"));
    fs::rename(&away, &*z).unwrap();
    assert_eq!(place(&start(&home, None)), *z);
}

#[test]
fn without_pictures_it_opens_at_home_and_a_path_that_isnt_there_asks_for_nothing() {
    let (home, a) = (scratch(), scratch());
    assert_eq!(place(&start(&home, None)), *home);
    drop(start(&home, Some(&a)));
    assert_eq!(place(&start(&home, Some(&a.join("none")))), *a);
}

/// It may hold years of work, which one bad read mustn't cost.
#[test]
fn a_library_that_cant_be_read_is_never_written_over() {
    let (home, a) = (scratch(), scratch());
    picture(&a.join("x.png"));
    let file = home.join("config/library.json");
    fs::create_dir(home.join("config")).unwrap();
    fs::write(&file, "x").unwrap();
    let mut b = start(&home, Some(&a));
    assert!(b.message.starts_with("Favorites and collections won't be saved: "), "{}", b.message);
    b.act(Act::SelectAll);
    b.act(Act::NewCollection("Here".into()));
    b.act(Act::Favorite(a.to_path_buf()));
    assert_eq!((b.library.collections.len(), &b.library.favorites, &b.library.recent), (1, &vec![a.to_path_buf()], &vec![a.to_path_buf()]), "until it closes");
    drop(b);
    assert_eq!(fs::read(&file).unwrap(), b"x");
    assert!(!home.join("config/library.lost").exists());
}

#[derive(Default)]
struct Kept(HashMap<String, String>);
impl eframe::Storage for Kept {
    fn get_string(&self, key: &str) -> Option<String> { self.0.get(key).cloned() }
    fn set_string(&mut self, key: &str, value: String) { self.0.insert(key.into(), value); }
    fn remove_string(&mut self, key: &str) { self.0.remove(key); }
    fn flush(&mut self) {}
}

#[test]
fn the_size_of_thumbnails_is_remembered() {
    let (home, mut kept) = (scratch(), Kept::default());
    let mut b = start(&home, None);
    let usual = b.look.cell;
    b.recall_look(&kept);
    assert_eq!(b.look.cell, usual);
    b.look.cell = 301.0;
    eframe::App::save(&mut b, &mut kept);
    let mut b = start(&home, None);
    b.recall_look(&kept);
    assert_eq!(b.look.cell, 301.0);
    for (odd, cell) in [("1e9", 480.0), ("-4", 100.0), ("NaN", 480.0), ("big", 480.0)] {
        for v in kept.0.values_mut() { *v = odd.into() }
        b.recall_look(&kept);
        assert_eq!(b.look.cell, if odd == "NaN" || odd == "big" { 100.0 } else { cell }, "{odd}");
    }
}

#[test]
fn the_kept_sort_order_is_read_again_in_another_language() {
    let (home, mut kept) = (scratch(), Kept::default());
    let mut b = start(&home, None);
    crate::lang::set(crate::lang::ALL.iter().find(|l| l.code == "de").unwrap());
    b.act(Act::Sort(bridgecraft_core::entry::SortBy::Size, true));
    eframe::App::save(&mut b, &mut kept);
    crate::lang::set(crate::lang::ALL.iter().find(|l| l.code == "fr").unwrap());
    let mut b = start(&home, None);
    b.recall_look(&kept);
    assert_eq!(b.files.sort, (bridgecraft_core::entry::SortBy::Size, true));
}
