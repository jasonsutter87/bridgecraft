//! Renames that stop halfway, and how the names come back.
use super::notes::Notes;
use super::order::Op;
use super::*;
use crate::fsutil::{self, carried};
use crate::meta;
use std::cell::{Cell, RefCell};
use std::sync::atomic::Ordering::Relaxed;

type Meanwhile = Box<dyn FnMut(&Op)>;
thread_local! {
    /// What happens on the disk right before a file gets its new name.
    pub static MEANWHILE: RefCell<Meanwhile> = RefCell::new(Box::new(|_| ()));
    /// How many names were tried for hidden files.
    pub static TRIES: Cell<usize> = const { Cell::new(0) };
}
fn meanwhile(f: impl FnMut(&Op) + 'static) { MEANWHILE.set(Box::new(f)) }

type Files = BTreeMap<String, String>;
/// A folder of photos, and BridgeCraft's own folder.
pub struct Place { keep: tempfile::TempDir }
impl Place {
    /// Each file holds its own name, and no two are as long.
    pub fn new(names: &[&str]) -> Place {
        let p = Place { keep: tempfile::tempdir().unwrap() };
        fs::create_dir(p.dir()).unwrap();
        for (i, n) in names.iter().enumerate() { p.write(n, &format!("{n}{}", "*".repeat(i))) }
        p
    }
    pub fn dir(&self) -> PathBuf { self.keep.path().join("photos") }
    pub fn home(&self) -> PathBuf { self.keep.path().join("home") }
    fn write(&self, name: &str, text: &str) { fs::write(self.dir().join(name), text).unwrap() }
    fn remove(&self, name: &str) { fs::remove_file(self.dir().join(name)).unwrap() }
    fn files(&self) -> Files { read_all(&self.dir()) }
    fn ours(&self) -> Vec<String> { self.files().into_keys().filter(|n| is_temporary(n)).collect() }
    fn steps(&self, pairs: &[(&str, &str)]) -> Vec<Step> { pairs.iter().map(|(a, b)| Step { from: self.dir().join(a), to: self.dir().join(b) }).collect() }
    fn apply(&self, pairs: &[(&str, &str)]) -> Result<(), String> { apply(&self.steps(pairs), &self.home()) }
    pub fn begin(&self, pairs: &[(&str, &str)]) -> Running {
        let steps = self.steps(pairs);
        let (dir, part) = order::parts(moves(&steps, &folders(&steps, all_in))).unwrap().pop_first().unwrap();
        Running::start(dir, part, &self.home()).unwrap()
    }
    /// Stops a rename after so many parts, as if the computer went off right there. False if it has fewer.
    fn stop(&self, pairs: &[(&str, &str)], parts: usize) -> bool {
        let r = self.begin(pairs);
        r.page.ops.iter().take(parts).for_each(|op| back::one(&self.dir(), op).unwrap());
        parts <= r.page.ops.len()
    }
    /// All of the notes there are.
    fn notes(&self) -> Vec<PathBuf> { fs::read_dir(self.home().join("renames")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_none()).collect() }

    /// Looking changes nothing, not even the notes.
    fn look(&self) -> Option<CutOff> {
        QUIET.store(0, Relaxed);
        let all = || (self.files(), read_all(&self.home().join("renames")));
        let before = all();
        let found = cut_off(&self.dir(), &self.ours(), &self.home());
        assert_eq!(all(), before);
        found
    }
    /// Puts the names back, if there is anything to put back. What changes is just what was shown.
    fn back(&self) -> Result<(), String> {
        let Some(found) = self.look() else { return Ok(()) };
        let mut expected = self.files();
        let moved: Vec<_> = found.changes.iter().map(|(now, then)| (then.clone(), expected.remove(now).unwrap())).collect();
        for (then, text) in moved { if let Some(n) = then { assert!(expected.insert(n, text).is_none()) } }
        let done = put_back(&found, &self.home());
        assert_eq!(self.files(), expected, "{found:?}");
        done
    }
}
/// Windows lets nobody read notes that are in use.
fn read_all(d: &Path) -> Files { fs::read_dir(d).into_iter().flatten().map(|e| e.unwrap()).map(|e| (e.file_name().into_string().unwrap(), fs::read_to_string(e.path()).unwrap_or_else(|_| "in use".into()))).collect() }

pub type Case = (&'static [&'static str], &'static [(&'static str, &'static str)]);
const SWAP: Case = (&["1.png", "1.png.xmp", "2.png", "2.png.xmp", "other.png"], &[("1.png", "2.png"), ("2.png", "1.png")]);
pub const CHAIN: Case = (&["1.cr3", "1.xmp", "2.cr3", "2.xmp", "3.cr3", "3.xmp"], &[("1.cr3", "2.cr3"), ("2.cr3", "3.cr3"), ("3.cr3", "4.cr3")]);
/// Two photos that share a sidecar and part ways, one of them to the name of a third.
const PARTING: Case = (&["1.cr3", "1.dng", "1.xmp", "2.dng", "2.xmp"], &[("1.dng", "2.dng"), ("2.dng", "3.dng")]);
const TWO_CIRCLES: Case = (&["a.png", "b.png", "c.png", "d.png"], &[("a.png", "b.png"), ("b.png", "a.png"), ("c.png", "d.png"), ("d.png", "c.png")]);
/// The RAW photos of two shots, each to a name of its own.
const PAIRS: Case = (&["a.cr3", "a.dng", "a.xmp", "b.cr3", "b.dng", "b.xmp"], &[("a.cr3", "1.cr3"), ("a.dng", "2.dng"), ("b.cr3", "3.cr3"), ("b.dng", "4.dng")]);
const CAPITALS: Case = (&["a.png", "b.png"], &[("a.png", "A.png"), ("b.png", "x.png")]);

/// Stops a rename after every part.
fn stop_everywhere((names, pairs): Case, check: impl Fn(&Place, usize, &Files)) {
    for parts in 0.. {
        let p = Place::new(names);
        let before = p.files();
        if !p.stop(pairs, parts) { return }
        check(&p, parts, &before);
    }
}
/// Every photo has the tags it had: both hold the name the photo had at first.
fn assert_own_tags(p: &Place, before: &Files) {
    let after = p.files();
    for (n, text) in after.iter().filter(|(_, t)| *t != "new" && !t.contains("xmp")) {
        let (old, tags) = (sidecar(Path::new(text.trim_end_matches('*'))), sidecar(Path::new(n)));
        if before.contains_key(old.to_str().unwrap()) { assert!(after.get(tags.to_str().unwrap()).is_some_and(|t| t.starts_with(old.to_str().unwrap())), "{n} has its own tags: {before:?} {after:?}") }
    }
}

#[test]
fn a_rename_that_stops_anywhere_can_be_put_back() {
    for case in [SWAP, CHAIN, PARTING, TWO_CIRCLES, CAPITALS] {
        stop_everywhere(case, |p, parts, before| {
            let changed = p.files() != *before;
            assert!(p.ours().iter().all(|n| carried(n).is_some()), "nothing but photos and tags is beside the photos");
            // Once all of it is done there is nothing to put back.
            if p.look().is_none() { assert!(!changed || p.ours().is_empty()); return }
            assert!(changed, "{:?} after {parts}", case.1);
            assert_eq!(p.back(), Ok(()));
            assert_eq!(p.files(), *before, "{:?} after {parts}", case.1);
            assert_eq!((p.look(), p.notes()), (None, vec![]));
        });
    }
}

#[test]
fn a_stop_while_putting_back_is_no_harm_either() {
    for case in [SWAP, CHAIN, PARTING, TWO_CIRCLES] {
        stop_everywhere(case, |p, parts, before| {
            for back in 0.. {
                let Some(found) = p.look() else { return };
                if back > found.page.ops.len() { return }
                let Ok(Some((mut n, _))) = Notes::hold(found.notes.as_ref().unwrap()) else { panic!() };
                n.add(&found.page).unwrap();
                for op in &found.page.ops[..back] { back::one(&p.dir(), op).unwrap() }
                drop(n);
                assert_eq!(p.back(), Ok(()));
                assert_eq!(p.files(), *before, "{:?} after {parts} and {back}", case.1);
            }
        });
    }
}

#[test]
fn putting_names_back_replaces_nothing() {
    for case in [SWAP, CHAIN, PARTING, TWO_CIRCLES] {
        stop_everywhere(case, |p, _, before| {
            if p.look().is_none() { return }
            // Another program saved a file under each name that was free.
            let new: Vec<&str> = case.0.iter().copied().filter(|n| !p.files().contains_key(*n)).collect();
            for n in &new { p.write(n, "new") }
            assert_eq!(p.back(), Ok(()));
            let after = p.files();
            assert!(p.ours().is_empty(), "{after:?}");
            for n in new { assert_eq!(after[n], "new") }
            let contents = |f: &Files| f.values().filter(|c| *c != "new").cloned().collect::<BTreeSet<_>>();
            assert_eq!(contents(&after), contents(before), "every file is there");
            assert_own_tags(p, before);
        });
    }
}

/// What an unplugged disk looks like: no folder at all, or an empty one where it was.
#[test]
fn a_folder_that_goes_away_during_a_rename_can_be_put_back_later() {
    for parts in 0_usize..6 {
        for empty in [false, true] {
            let p = Place::new(CHAIN.0);
            let (before, dir, away) = (p.files(), p.dir(), p.dir().with_extension("away"));
            let (from, to, mut left) = (dir.clone(), away.clone(), parts);
            meanwhile(move |_| { if left == 0 { fs::rename(&from, &to).unwrap(); if empty { fs::create_dir(&from).unwrap() } } left = left.wrapping_sub(1); });
            let said = p.apply(CHAIN.1).unwrap_err();
            meanwhile(|_| ());
            assert!(said.contains("may have a new name") && !said.contains("Nothing was renamed"), "{said}");
            assert_eq!((p.look(), p.notes().len()), (None, 1));
            if empty { fs::remove_dir(&dir).unwrap() }
            fs::rename(&away, &dir).unwrap();
            assert_eq!(p.look().is_some(), parts > 0);
            assert_eq!((p.back(), p.files()), (Ok(()), before));
        }
    }
}

/// Two cards from cameras often have the same names, and turn up at the same path.
#[test]
fn a_rename_on_another_disk_at_the_same_path_leaves_the_notes_of_the_first() {
    let p = Place::new(CHAIN.0);
    let (before, away) = (p.files(), p.dir().with_extension("away"));
    p.stop(CHAIN.1, 3);
    fs::rename(p.dir(), &away).unwrap();
    fs::create_dir(p.dir()).unwrap();
    for n in CHAIN.0 { p.write(n, &format!("a photo of the other card, {n}")) }
    assert_eq!((p.look(), p.apply(CHAIN.1)), (None, Ok(())));
    assert!(p.files()["4.cr3"].ends_with("3.cr3"));
    fs::rename(p.dir(), p.dir().with_extension("other")).unwrap();
    fs::rename(&away, p.dir()).unwrap();
    assert!(p.look().is_some());
    assert_eq!((p.back(), p.files(), p.notes()), (Ok(()), before, vec![]));
}

/// Whichever of the names are on the other card, the notes don't speak of its photos.
#[test]
fn notes_say_nothing_about_other_photos_with_the_same_names() {
    const NAMES: [&str; 4] = ["1.cr3", "2.cr3", "3.cr3", "4.cr3"];
    // With and without a tag file that seems to be apart from one of them.
    for (parts, tags) in (1..6).flat_map(|n| [(n, None), (n, Some("3.xmp"))]) {
        for some in 1..16_usize {
            let p = Place::new(CHAIN.0);
            let (before, away) = (p.files(), p.dir().with_extension("away"));
            p.stop(CHAIN.1, parts);
            fs::rename(p.dir(), &away).unwrap();
            fs::create_dir(p.dir()).unwrap();
            let there: Vec<&str> = (0..4).filter(|i| some >> i & 1 == 1).map(|i| NAMES[i]).collect();
            for n in there.iter().copied().chain(tags) { p.write(n, "another photo, by the same name") }
            assert_eq!((p.look(), p.apply(&[(there[0], "trip.cr3")]), p.look()), (None, Ok(()), None), "{there:?} after {parts}");
            fs::remove_dir_all(p.dir()).unwrap();
            fs::rename(&away, p.dir()).unwrap();
            assert_eq!((p.look().is_some(), p.back(), p.files()), (true, Ok(()), before));
        }
    }
}

#[test]
fn a_folder_that_was_moved_or_restored_is_known_by_what_is_in_it() {
    stop_everywhere(CHAIN, |p, _, before| {
        if p.look().is_none() { return }
        let (dir, away) = (p.dir(), p.dir().with_extension("away"));
        fs::rename(&dir, &away).unwrap();
        // Some systems don't know when a folder was made, and then a moved one can't be found.
        let itself = fs::metadata(&away).unwrap();
        if itself.created().is_ok() {
            let found = cut_off(&away, &[], &p.home()).unwrap();
            assert!(in_the_way(&[Step { from: away.join("1.cr3"), to: away.join("x.cr3") }], &p.home()).is_err());
            assert_eq!((put_back(&found, &p.home()), read_all(&away)), (Ok(()), before.clone()));
            return;
        }
        fs::rename(&away, &dir).unwrap();
    });
    // From a backup: other files to the disk, with the sizes and dates of those that were noted.
    stop_everywhere(CHAIN, |p, _, before| {
        if p.look().is_none() { return }
        let (dir, away) = (p.dir(), p.dir().with_extension("away"));
        fs::rename(&dir, &away).unwrap();
        fs::create_dir(&dir).unwrap();
        for n in read_all(&away).keys() {
            fs::write(dir.join(n), fs::read(away.join(n)).unwrap()).unwrap();
            fs::OpenOptions::new().write(true).open(dir.join(n)).unwrap().set_modified(fs::metadata(away.join(n)).unwrap().modified().unwrap()).unwrap();
        }
        assert_eq!((p.back(), p.files()), (Ok(()), before.clone()));
    });
}

/// Two RAW photos of one shot share a tag file. Another app saves some photos as new files after the stop.
#[test]
fn a_photo_that_was_replaced_is_not_parted_from_its_tags() {
    const PAIRS: Case = (&["a.cr2", "a.dng", "a.xmp", "b.cr2", "b.dng", "b.xmp"], &[("a.cr2", "b.cr2"), ("a.dng", "b.dng"), ("b.cr2", "c.cr2"), ("b.dng", "c.dng")]);
    // Here the photo that stays would share the name of the tags that come back.
    const ONE_EACH: Case = (&["a.dng", "a.xmp", "b.cr2", "b.xmp"], &[("a.dng", "b.dng"), ("b.cr2", "c.cr2")]);
    // The photos by what is in them, each with its name and whose tags are beside it.
    let tags = |p: &Place| {
        let all = p.files();
        let of = |n: &str| all.get(sidecar(Path::new(n)).to_str().unwrap()).map(|t| t[..1].to_owned());
        all.iter().filter(|(n, _)| !n.ends_with(".xmp") && !is_temporary(n)).map(|(n, text)| (text[..5].to_owned(), (n.clone(), of(n)))).collect::<BTreeMap<_, _>>()
    };
    let parted = Cell::new(0);
    for (case, replaced) in [PAIRS, ONE_EACH].into_iter().flat_map(|c| (1..64_usize).filter(|r| r.count_ones() < 3).map(move |r| (c, r))) {
        stop_everywhere(case, |p, parts, _| {
            for (i, n) in ["a.cr2", "a.dng", "b.cr2", "b.dng", "c.cr2", "c.dng"].iter().enumerate().filter(|(i, n)| replaced >> i & 1 == 1 && p.dir().join(n).exists()) {
                let text = p.files()[*n].clone() + " edited" + &"+".repeat(i);
                p.write("new", &text);
                fs::rename(p.dir().join("new"), p.dir().join(n)).unwrap();
            }
            let (at_stop, Some(found)) = (tags(p), p.look()) else { return };
            assert_eq!(p.back(), Ok(()));
            assert_eq!((p.ours(), p.look()), (vec![], None));
            let now = tags(p);
            for (photo, (name, whose)) in &now {
                let own = Some(photo[..1].to_owned());
                if at_stop.get(photo).is_some_and(|t| t.1 == own) { assert_eq!(*whose, own, "{photo} is {name} after {parts}: {:?}", p.files()) }
                assert!(*whose == own || whose.is_none() || at_stop.get(photo).is_some_and(|t| t.1 == *whose), "{photo} is {name} after {parts}: {:?}", p.files());
                assert_eq!(found.parted.contains(name), *whose != own, "{photo} is {name} after {parts}: {found:?} {:?}", p.files());
            }
            parted.set(parted.get() + found.parted.len());
        });
    }
    assert!(parted.get() > 0);
}

/// Whatever happens to a file after a rename was cut off, the names are put back, that comes to an end, and then renaming goes on.
#[test]
fn putting_back_comes_to_an_end_whatever_happened_to_a_file() {
    type Way = (&'static str, fn(&Place, &str));
    let ways: [Way; 3] = [("deleted", |p, n| p.remove(n)), ("replaced", |p, n| { p.remove(n); p.write(n, "new") }), ("rewritten", |p, n| p.write(n, "new"))];
    for ((names, pairs), (way, change)) in [PAIRS, PARTING, CHAIN, SWAP].into_iter().flat_map(|c| ways.map(|w| (c, w))) {
        // Each file in turn, and up to two hidden copies.
        for file in 0..names.len() + 2 { stop_everywhere((names, pairs), |p, parts, _| {
            let Some(name) = p.files().into_keys().nth(file) else { return };
            change(p, &name);
            let case = format!("{name} was {way} after {parts} parts of {pairs:?}");
            while let Some(found) = p.look() {
                assert_eq!(p.back(), Ok(()), "{case}");
                let next = p.look();
                assert!(next.as_ref().is_none_or(|n| !n.changes.is_empty() && *n != found), "{case}: {found:?} and then {next:?}");
            }
            assert_eq!(p.ours(), [""; 0], "{case}");
            let any = p.files().into_keys().find(|n| !n.ends_with(".xmp")).unwrap();
            assert_eq!(p.apply(&[(&any, &format!("next {any}"))]), Ok(()), "{case}");
        }) }
    }
}

/// In a ring, only the looks of the tag files tell whether they have moved. Once all are new ones, nothing does.
#[test]
fn tags_that_changed_during_a_ring_are_never_mixed_up_without_a_word() {
    const RING: Case = (&["a.cr2", "b.cr2"], &[("a.cr2", "b.cr2"), ("b.cr2", "a.cr2")]);
    const PAIRS: Case = (&["a.cr2", "a.dng", "b.cr2", "b.dng"], &[("a.cr2", "b.cr2"), ("a.dng", "b.dng"), ("b.cr2", "a.cr2"), ("b.dng", "a.dng")]);
    let keyword = |at: &Path, k: &str| meta::edit(at, &[meta::Edit::AddKeyword(k.into())]).unwrap();
    for (names, pairs) in [RING, PAIRS] {
        for by_us in [false, true] {
            for parts in 0.. {
                let p = Place::new(names);
                for n in ["a", "b"] { keyword(&p.dir().join(n).with_extension("cr2"), n); }
                if !p.stop(pairs, parts) { break }
                for n in p.files().keys().filter(|n| !is_temporary(n)) {
                    let at = p.dir().join(n);
                    // Either tagged here, which keeps what it can of the file, or saved by another program.
                    if by_us { if !n.ends_with(".xmp") { keyword(&at, "since"); } }
                    else if n.ends_with(".xmp") { fs::write(p.dir().join("new"), fs::read(&at).unwrap()).unwrap(); fs::rename(p.dir().join("new"), &at).unwrap() }
                }
                let found = p.look();
                if let Some(c) = &found { put_back(c, &p.home()).unwrap() }
                assert_eq!(p.look(), None, "{names:?} by us {by_us}, after {parts}: once is enough");
                let has_own = |(n, text): (&String, &String)| meta::read(&p.dir().join(n)).unwrap().keywords.iter().any(|k| *k == text[..1]);
                let is_right = p.files().iter().filter(|(n, _)| !n.ends_with(".xmp")).all(has_own);
                assert!(is_right || found.as_ref().is_some_and(|c| c.left > 0 || !c.parted.is_empty()), "{names:?} by us {by_us}, after {parts}: {found:?}");
            }
        }
    }
}

#[test]
fn a_rename_that_is_refused_says_just_what_is_true() {
    for taken_back in [true, false] {
        let p = Place::new(CHAIN.0);
        let (before, dir) = (p.files(), p.dir());
        meanwhile(move |op| {
            if op.to == "2.cr3" && op.from == "1.cr3" { fs::write(dir.join("2.cr3"), "new").unwrap() }
            if op.to == "3.cr3" && op.from == "4.cr3" && !taken_back { fs::write(dir.join("3.cr3"), "new").unwrap() }
        });
        let said = p.apply(CHAIN.1).unwrap_err();
        meanwhile(|_| ());
        let after = p.files();
        assert_own_tags(&p, &before);
        assert!(said.starts_with("The rename stopped halfway: 2.cr3 already exists") && said.contains("another name than before"), "{said}: {after:?}");
        assert!(after["1.cr3"] == before["1.cr3"] && after["2 2.cr3"] == before["2.cr3"], "{after:?}");
        // What the way back couldn't do either is offered.
        assert_eq!(p.look().is_none(), taken_back);
        assert_eq!((p.back(), p.look(), p.notes()), (Ok(()), None, vec![]));
    }
    let p = Place::new(CHAIN.0);
    let (before, dir) = (p.files(), p.dir());
    meanwhile(move |op| if op.to == "4.cr3" { fs::write(dir.join("4.cr3"), "new").unwrap() });
    assert_eq!(p.apply(CHAIN.1), Err("Nothing was renamed: 4.cr3 already exists".into()));
    meanwhile(|_| ());
    p.remove("4.cr3");
    assert_eq!((p.files(), p.notes()), (before.clone(), vec![]));
    assert_eq!(p.apply(&[("1.cr3", "8.cr3"), ("gone.cr3", "9.cr3")]), Err("Nothing was renamed: gone.cr3 isn't there any more".into()));
    assert_eq!(p.files(), before);
}

#[test]
fn another_photo_that_has_the_name_now_is_left_alone() {
    let p = Place::new(CHAIN.0);
    p.stop(CHAIN.1, 4);
    // What was 3.cr3 is thrown away, and a new photo came from the camera.
    for n in ["4.cr3", "4.xmp"] { p.remove(n) }
    // Some disks count time in steps of a few milliseconds.
    crate::background::pause(std::time::Duration::from_millis(30));
    p.write("4.cr3", "another photo");
    let found = p.look().unwrap();
    assert_eq!(found.changes, [("3.cr3".into(), Some("2.cr3".into())), ("3.xmp".into(), Some("2.xmp".into()))]);
    assert_eq!(p.back(), Ok(()));
    assert_eq!((&*p.files()["4.cr3"], p.look()), ("another photo", None));
}

#[test]
fn a_number_is_free_and_nobody_elses_old_name() {
    let p = Place::new(&["a.png", "a 2.png", "z.png"]);
    let before = p.files();
    p.stop(&[("a.png", "x.png"), ("a 2.png", "y.png"), ("z.png", "w.png")], 2);
    // The second one was replaced, so it stays.
    p.remove("y.png");
    crate::background::pause(std::time::Duration::from_millis(30));
    for n in ["y.png", "a.png", "a 3.png"] { p.write(n, "new") }
    assert_eq!(p.look().unwrap().changes, [("x.png".into(), Some("a 4.png".into()))]);
    assert_eq!((p.back(), &p.files()["a 4.png"]), (Ok(()), &before["a.png"]));
}

#[test]
fn tags_that_changed_since_go_along() {
    for new in [false, true] {
        let p = Place::new(if new { &["1.cr3", "2.cr3", "9.cr3"] } else { &["1.cr3", "1.xmp", "2.cr3", "2.xmp", "9.cr3"] });
        p.stop(&[("1.cr3", "2.cr3"), ("2.cr3", "3.cr3"), ("9.cr3", "8.cr3")], if new { 2 } else { 4 });
        for (n, text) in [("2.xmp", "tags of the first"), ("3.xmp", "tags of the second")] { p.write(n, text) }
        assert_eq!(p.back(), Ok(()));
        let after = p.files();
        assert_eq!((after.len(), &*after["1.xmp"], &*after["2.xmp"]), (5, "tags of the first", "tags of the second"));
    }
}

#[test]
fn nothing_else_is_renamed_until_the_names_are_back_or_kept() {
    for keeps in [false, true] {
        let p = Place::new(CHAIN.0);
        let r = p.begin(CHAIN.1);
        for op in &r.page.ops[..2] { back::one(&p.dir(), op).unwrap() }
        // Still going on: nobody else may touch it.
        assert_eq!(p.look(), None);
        let other = [("1.cr3", "x.cr3")];
        assert!(p.apply(&other).unwrap_err().contains("still going on"));
        drop(r);
        let steps = p.steps(&other);
        for refused in [in_the_way(&steps, &p.home()), apply(&steps, &p.home())] { assert!(refused.unwrap_err().contains("cut off")) }
        if keeps {
            let before = p.files();
            keep(&p.look().unwrap(), &p.home()).unwrap();
            assert_eq!(p.files(), before);
        } else { p.back().unwrap() }
        assert_eq!((in_the_way(&steps, &p.home()), p.apply(&other), p.look()), (Ok(()), Ok(()), None));
    }
}

#[test]
fn names_can_stay_only_if_each_photo_has_its_tags() {
    let can = Cell::new([0, 0]);
    for case in [SWAP, CHAIN, PARTING, (&["a.cr2", "a.xmp", "b.cr2", "b.xmp"], &[("a.cr2", "b.cr2"), ("b.cr2", "a.cr2")])] {
        stop_everywhere(case, |p, _, before| {
            let Some(found) = p.look() else { return };
            let (done, now) = (keep(&found, &p.home()), p.files());
            assert_eq!(done.is_ok(), found.can_keep);
            let mut n = can.get();
            n[usize::from(found.can_keep)] += 1;
            can.set(n);
            if found.can_keep { assert_own_tags(p, before); assert!(p.ours().is_empty() && p.look().is_none()) }
            assert_eq!(p.files(), now);
        });
    }
    assert!(can.get().iter().all(|n| *n > 0), "{can:?}");
}

#[test]
fn what_was_shown_is_done_or_nothing_is() {
    let p = Place::new(SWAP.0);
    p.stop(SWAP.1, 2);
    let shown = p.look().unwrap();
    let missing = SWAP.0.iter().find(|n| !p.files().contains_key(**n)).unwrap();
    p.write(missing, "new");
    let before = p.files();
    assert!(put_back(&shown, &p.home()).unwrap_err().contains("changed meanwhile"));
    assert_eq!(p.files(), before);
}

#[test]
fn a_file_that_is_refused_doesnt_hold_up_the_others() {
    let p = Place::new(&["1.cr3", "2.cr3", "3.cr3", "y.cr3", "z.cr3"]);
    let before = p.files();
    p.stop(&[("1.cr3", "2.cr3"), ("2.cr3", "3.cr3"), ("3.cr3", "4.cr3"), ("z.cr3", "5.cr3"), ("y.cr3", "6.cr3")], 4);
    // The disk refuses just one of them, as long as something else has its name.
    let (dir, shown) = (p.dir(), p.look().unwrap());
    let other = dir.join("z.cr3");
    meanwhile(move |op| if op.to == "z.cr3" { fs::write(&other, "new").unwrap() });
    let said = put_back(&shown, &p.home()).unwrap_err();
    meanwhile(|_| ());
    assert!(said.contains("Not all names are back yet"), "{said}");
    for n in ["1.cr3", "2.cr3", "3.cr3", "y.cr3"] { assert_eq!(p.files()[n], before[n]) }
    p.remove("z.cr3");
    assert_eq!((p.back(), p.files()), (Ok(()), before));
}

/// As on disks that know only size and date: every file of the rename has the same date.
fn stop_with_few_facts(p: &Place, pairs: &[(&str, &str)], parts: usize) -> bool {
    const THEN: u64 = 1_000_000_000;
    for n in p.files().keys() { fs::OpenOptions::new().write(true).open(p.dir().join(n)).unwrap().set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(THEN)).unwrap() }
    let mut r = p.begin(pairs);
    for f in &mut r.page.files { f.look = Some(serde_json::from_value(serde_json::json!({ "size": fs::metadata(p.dir().join(&f.was)).unwrap().len(), "modified": THEN * 1_000_000_000 })).unwrap()) }
    r.notes.add(&r.page).unwrap();
    r.page.ops.iter().take(parts).for_each(|op| back::one(&p.dir(), op).unwrap());
    parts <= r.page.ops.len()
}

#[test]
fn files_that_cant_be_told_apart_are_left_alone() {
    let p = Place::new(TWO_CIRCLES.0);
    for n in ["a.png", "b.png"] { p.write(n, "same") }
    // The first two swapped names, or didn't. The other two didn't yet.
    stop_with_few_facts(&p, TWO_CIRCLES.1, 3);
    let found = p.look().unwrap();
    assert_eq!((found.left, found.changes.len(), found.can_keep), (2, 0, true));
    keep(&found, &p.home()).unwrap();
    // What came after them tells that they did.
    stop_with_few_facts(&p, TWO_CIRCLES.1, 4);
    assert_eq!((p.look().unwrap().left, p.look().unwrap().changes.len(), p.back()), (0, 3, Ok(())));
    // Others can still go back.
    stop_with_few_facts(&p, &[("c.png", "x.png"), ("a.png", "b.png"), ("b.png", "a.png")], 1);
    let found = p.look().unwrap();
    assert_eq!((found.left, &*found.changes), (2, &[("x.png".into(), Some("c.png".into()))][..]));
    assert_eq!((p.back(), p.look()), (Ok(()), None));
}

#[test]
fn a_photo_never_stays_hidden_because_of_its_tags() {
    for parts in 0.. {
        let p = Place::new(&[]);
        for n in ["a.cr2", "b.cr2", "a.dng", "b.dng", "a.xmp", "b.xmp"] { p.write(n, "same") }
        if !stop_with_few_facts(&p, &[("a.cr2", "b.cr2"), ("b.cr2", "a.cr2"), ("a.dng", "b.dng"), ("b.dng", "a.dng")], parts) { return }
        assert_eq!((p.back(), p.ours(), p.files().len()), (Ok(()), vec![], 6), "after {parts}");
    }
}

#[test]
fn a_rename_that_came_to_its_end_is_never_called_cut_off() {
    let p = Place::new(SWAP.0);
    assert!(p.stop(SWAP.1, 6) && p.files()["1.png"].starts_with("2.png"));
    // The program ended before it could remove its notes.
    assert_eq!((p.notes().len(), p.look(), p.back()), (1, None, Ok(())));
    p.write("1.png.xmp", "tagged since");
    p.apply(&[("other.png", "x.png")]).unwrap();
    assert_eq!(p.notes(), Vec::<PathBuf>::new());
}

#[test]
fn a_spare_tag_file_goes_away_even_if_the_program_stops_right_then() {
    let p = Place::new(&["1.cr3", "1.dng", "2.dng", "2.xmp"]);
    p.write("1.xmp", "same");
    p.write("2.xmp", "same");
    // Both photos come to share one tag file.
    let r = p.begin(&[("1.cr3", "9.cr3"), ("1.dng", "8.dng"), ("2.dng", "9.dng")]);
    for op in &r.page.ops { back::one(&p.dir(), op).unwrap() }
    assert_eq!(r.page.spare.len(), 1);
    drop(r);
    assert_eq!((p.look(), p.ours().len()), (None, 1));
    p.apply(&[("8.dng", "7.dng")]).unwrap();
    assert!(p.ours().is_empty() && !p.files().contains_key("2.xmp"), "{:?}", p.files());
}

#[test]
fn a_hidden_file_without_notes_gets_a_name_that_can_be_seen() {
    let long = format!("{}.jpg", "é".repeat(120));
    let p = Place::new(&["1.jpg", &long, "taken.jpg"]);
    for n in ["1.jpg", &long] { let at = p.dir().join(n); fs::rename(&at, fsutil::temp_carrying(&at)).unwrap() }
    // These come with the folder, whoever made it.
    let odd = [("taken.jpg", "taken 2.jpg"), (".bashrc", "Found file"), (".jpg", "Found file 2"), ("a\u{202e}gpj.exe", "Found file.exe"), ("..", "Found file 3"), ("a\u{200b}.jpg", "Found file.jpg")];
    for (i, (n, _)) in odd.iter().enumerate() { p.write(&format!(".bridgecraft-7-{i}.{n}.tmp"), n) }
    let found = p.look().unwrap();
    assert!(!found.is_known && in_the_way(&p.steps(&[("taken.jpg", "x.jpg")]), &p.home()).is_ok(), "no reason to refuse a rename");
    assert_eq!(p.back(), Ok(()));
    let after = p.files();
    assert!(p.ours().is_empty() && after["1.jpg"].starts_with("1.jpg") && after["taken.jpg"].starts_with("taken.jpg*"), "{after:?}");
    assert!(after.iter().any(|(n, c)| c.starts_with(&long) && n.starts_with('é') && n.ends_with(".jpg")), "a very long name is shortened");
    let given: BTreeSet<&str> = after.keys().map(|n| &**n).collect();
    for (_, n) in odd { assert!(given.contains(n), "{n}: {after:?}") }
}

/// The list and what happens are one, which `back` checks.
#[test]
fn a_hidden_photo_finds_its_tags_again() {
    for (there, hidden, then) in [
        (&["p.xmp"][..], &["p.cr2"][..], &["p.cr2", "p.xmp"][..]),
        (&[], &["p.cr2", "p.xmp"], &["p.cr2", "p.xmp"]),
        // This photo is another one, so the hidden tags aren't for it.
        (&["p.cr2"], &["p.xmp"], &["p 2.xmp", "p.cr2"]),
    ] {
        let p = Place::new(there);
        for (i, n) in hidden.iter().enumerate() { p.write(&format!(".bridgecraft-7-{i}.{n}.tmp"), n) }
        assert_eq!(p.back(), Ok(()));
        assert_eq!(p.files().into_keys().collect::<Vec<_>>(), then);
    }
}

#[test]
fn many_hidden_files_of_one_name_are_numbered_in_one_go() {
    const MANY: usize = 300;
    let p = Place::new(&[]);
    for i in 0..MANY { p.write(&format!(".bridgecraft-7-{i}.a.jpg.tmp"), "") }
    TRIES.set(0);
    assert_eq!((p.look().unwrap().changes.len(), TRIES.get()), (MANY, MANY));
}

#[test]
fn damaged_notes_say_nothing() {
    let p = Place::new(SWAP.0);
    p.stop(SWAP.1, 2);
    let (before, notes) = (p.files(), p.notes().remove(0));
    let good = fs::read_to_string(&notes).unwrap();
    for text in ["", "\n", "nonsense\n+++", "\n{}\n", "\n{\"files\":[\n", &good.replace("1.png\"", "../1.png\"")] {
        fs::write(&notes, text).unwrap();
        assert!(p.look().is_none_or(|c| !c.is_known) && p.files() == before, "{text}");
    }
    // A page that wasn't written to its end leaves the one before it.
    fs::write(&notes, good + "\n{\"files\":[").unwrap();
    assert!(p.look().unwrap().is_known);
}

#[cfg(unix)]
#[test]
fn the_notes_are_nobody_elses_business() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new(SWAP.0);
    let _r = p.begin(SWAP.1);
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!([mode(&p.home()), mode(&p.home().join("renames")), mode(&p.notes()[0])], [0o700, 0o700, 0o600]);
}

#[test]
fn a_file_keeps_its_number_when_it_gets_another_name() {
    let p = Place::new(&["a.png", "b.png"]);
    let number = |n: &str| { let at = p.dir().join(n); crate::attributes::number_of(&at, &fs::symlink_metadata(&at).unwrap()) };
    let (a, b) = (number("a.png"), number("b.png"));
    p.apply(&[("a.png", "b.png"), ("b.png", "a.png")]).unwrap();
    assert!(a.is_some() && a != b);
    assert_eq!((number("b.png"), number("a.png")), (a, b));
}
