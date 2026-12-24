//! The list of drives, with made-up ones that are slow, empty, or come and go.
use bridgecraft_core::drives::{About, Drives, Source, State};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Made {
    /// Each with its volume's name, or none if it isn't ready.
    drives: Mutex<Vec<(PathBuf, Option<&'static str>)>>,
    stuck: Mutex<HashSet<PathBuf>>,
    freed: Condvar,
    asked: Mutex<HashMap<PathBuf, usize>>,
}
impl Source for Made {
    fn roots(&self) -> Vec<PathBuf> { self.drives.lock().unwrap().iter().map(|d| d.0.clone()).collect() }
    fn about(&self, root: &Path) -> Option<About> {
        *self.asked.lock().unwrap().entry(root.into()).or_default() += 1;
        let mut stuck = self.stuck.lock().unwrap();
        while stuck.contains(root) { stuck = self.freed.wait(stuck).unwrap() }
        drop(stuck);
        let name = self.drives.lock().unwrap().iter().find(|d| d.0 == root)?.1?;
        Some(About { name: name.into(), kind: "Drive" })
    }
}

fn until(d: &Drives, what: &str, ok: impl Fn(&Drives) -> bool) {
    let start = Instant::now();
    while !ok(d) { assert!(start.elapsed() < Duration::from_secs(20), "never happened: {what}: {:?}", d.list()); std::thread::sleep(Duration::from_millis(5)) }
}
fn root(l: char) -> PathBuf { format!("{l}:\\").into() }
fn state(d: &Drives, l: char) -> Option<State> { d.get(&root(l)).map(|d| d.state) }

#[test]
fn a_slow_or_empty_drive_holds_up_none_of_26() {
    let made = Arc::new(Made::default());
    *made.drives.lock().unwrap() = ('A'..='Z').map(|l| (root(l), match l { 'E' => None, 'F' => Some(""), _ => Some("Work Drive") })).collect();
    made.stuck.lock().unwrap().extend([root('G'), root('H')]);
    let start = Instant::now();
    let mut d = Drives::new(made.clone(), Duration::from_millis(300), || ());
    assert!(d.list().len() == 26 && start.elapsed() < Duration::from_secs(2), "the letters are there at once");
    std::thread::sleep(Duration::from_millis(100));
    assert!(made.asked.lock().unwrap().is_empty(), "and nothing is asked until someone looks");
    d.watch(true);
    until(&d, "all but the slow ones", |d| ('A'..='Z').all(|l| match l { 'E' => state(d, l) == Some(State::NotReady), 'G' | 'H' => state(d, l) == Some(State::Slow), _ => state(d, l) == Some(State::Ready) }));
    let labels: Vec<_> = d.list().iter().map(|d| (d.label(), d.says())).collect();
    assert_eq!(labels[3..8], [("Work Drive (D:)", "Drive"), ("Drive (E:)", "Not ready"), ("Drive (F:)", "Drive"), ("Drive (G:)", "Not answering"), ("Drive (H:)", "Not answering")].map(|(a, b)| (a.to_owned(), b)));
    // Looking away and back doesn't pile up threads behind a stuck drive.
    for _ in 0..5 { d.watch(false); d.watch(true); std::thread::sleep(Duration::from_millis(20)) }
    assert_eq!(made.asked.lock().unwrap()[&root('G')], 1);
    made.stuck.lock().unwrap().clear();
    made.freed.notify_all();
    until(&d, "the slow ones answer", |d| state(d, 'G') == Some(State::Ready) && state(d, 'H') == Some(State::Ready));
}

#[test]
fn drives_come_and_go() {
    let made = Arc::new(Made::default());
    *made.drives.lock().unwrap() = vec![(root('C'), Some("System")), (root('E'), None)];
    let d = Drives::new(made.clone(), Duration::from_secs(20), || ());
    let before = d.version();
    made.drives.lock().unwrap().push((root('K'), Some("Card")));
    until(&d, "a new one, though nobody looks", |d| d.list().len() == 3 && d.version() > before);
    assert_eq!((d.root_of(Path::new("K:\\")), d.root_of(Path::new("Q:\\")), d.is_root(&root('K'))), (Some(root('K')), None, true));
    made.drives.lock().unwrap().remove(0);
    until(&d, "one gone", |d| state(d, 'C').is_none() && d.list().len() == 2);
    let mut d = d;
    d.watch(true);
    until(&d, "its name", |d| state(d, 'K') == Some(State::Ready) && state(d, 'E') == Some(State::NotReady));
    made.drives.lock().unwrap()[0].1 = Some("Card");
    until(&d, "a card was put in", |d| state(d, 'E') == Some(State::Ready));
}
