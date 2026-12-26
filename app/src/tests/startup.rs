//! Where the app opens, and what it remembers.
use super::*;
use std::collections::HashMap;

fn start(home: &Path, at: Option<&Path>) -> Bridge {
    let s = Screen::new(vec2(1360.0, 860.0));
    Bridge::new(&s.ctx, Setup { start: at.map(Path::to_path_buf), home: home.into(), config: home.join("config"), thumbnails: None, web: no_web(), drives: std::sync::Arc::new(NoDrives), updates: updates::none() })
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
