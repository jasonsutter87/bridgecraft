//! Renames that stop halfway, and how the names come back.
use super::back::{self, carry_out};
use super::notes::{self, Notes};
use super::*;
use crate::fsutil;
use std::collections::BTreeSet;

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
    /// The one page of notes there is.
    fn notes(&self) -> PathBuf { fs::read_dir(self.home().join("renames")).unwrap().map(|e| e.unwrap().path()).find(|p| p.extension().is_none()).unwrap() }

    fn has_no_ticks(&self) -> bool { !fs::read_to_string(self.notes()).unwrap().contains('+') }

    /// Looking changes nothing, not even the notes.
    fn look(&self) -> Option<CutOff> {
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
const CAPITALS: Case = (&["a.png", "b.png"], &[("a.png", "A.png"), ("b.png", "x.png")]);

/// Stops a rename after every part, as if the computer went off right there: before or
/// after that part was ticked off, or with no tick on the disk yet.
fn stop_everywhere((names, pairs): Case, check: impl Fn(&Place, usize, &Files)) {
    for parts in 0.. {
        for ticks in ["all", "one behind", "lost"] {
            let p = Place::new(names);
            let before = p.files();
            let mut r = p.begin(pairs);
            if parts > r.page.ops.len() { return }
            for i in 0..parts { if ticks != "one behind" || i + 1 < parts { assert!(r.step().unwrap()) } else { carry_out(&p.dir(), &r.page.ops[i]).unwrap() } }
            drop(r);
            if ticks == "lost" {
                let text = fs::read_to_string(p.notes()).unwrap();
                fs::write(p.notes(), text.trim_end_matches('+')).unwrap();
            }
            check(&p, parts, &before);
        }
    }
}

#[test]
fn a_rename_that_stops_anywhere_can_be_put_back() {
    for case in [SWAP, CHAIN, PARTING, TWO_CIRCLES, CAPITALS] {
        stop_everywhere(case, |p, parts, before| {
            // Where a disk sees one name in "a" and "A", only the ticks tell those apart.
            if case.1 == CAPITALS.1 && p.has_no_ticks() { return }
            let changed = p.files() != *before;
            assert!(p.ours().iter().all(|n| carried(n).is_some()), "nothing but photos and tags is beside the photos");
            assert_eq!(p.look().is_some(), changed, "{:?} after {parts}", case.1);
            assert_eq!(p.back(), Ok(()));
            assert_eq!(p.files(), *before, "{:?} after {parts}", case.1);
            assert_eq!(p.look(), None);
        });
    }
}

#[test]
fn a_stop_while_putting_back_is_no_harm_either() {
    for case in [SWAP, CHAIN, PARTING, TWO_CIRCLES] {
        stop_everywhere(case, |p, parts, before| {
            for back in 0.. {
                let Some((mut n, text)) = Notes::hold(&p.home(), &p.dir()).ok().flatten() else { return };
                let Ok(page) = back::find(&p.dir(), &text, &p.ours()).page(&p.dir(), Some(&mut n)) else { panic!() };
                if back > page.ops.len() { return }
                for op in &page.ops[..back] { carry_out(&p.dir(), op).unwrap() }
                drop(n);
                assert_eq!(p.back(), Ok(()));
                assert_eq!(p.files(), *before, "{:?} after {parts} and {back}", case.1);
            }
        });
    }
}

#[test]
fn putting_names_back_replaces_nothing() {
    for case in [SWAP, CHAIN, TWO_CIRCLES] {
        stop_everywhere(case, |p, _, before| {
            // Another program saved a file under each name that was free.
            let new: Vec<&str> = case.0.iter().copied().filter(|n| !p.files().contains_key(*n)).collect();
            for n in &new { p.write(n, "new") }
            let staying = p.look().map_or(0, |c| c.staying);
            let said = p.back();
            assert!(staying == 0 || said.is_err() || p.files().len() == before.len() + new.len());
            let after = p.files();
            assert!(p.ours().is_empty(), "{after:?}");
            for n in new { assert_eq!(after[n], "new") }
            let contents = |f: &Files| f.values().filter(|c| *c != "new").cloned().collect::<BTreeSet<_>>();
            assert_eq!(contents(&after), contents(before), "every file is there");
            for (n, text) in after.iter().filter(|(_, t)| *t != "new" && !t.contains("xmp")) {
                let (old, tags) = (sidecar(Path::new(text.trim_end_matches('*'))), sidecar(Path::new(n)));
                if before.contains_key(old.to_str().unwrap()) { assert!(after.get(tags.to_str().unwrap()).unwrap_or_else(|| panic!("{n}: {before:?} {after:?}")).starts_with(old.to_str().unwrap()), "{n} has its own tags: {after:?}") }
            }
        });
    }
}

#[test]
fn another_photo_that_has_the_name_now_is_left_alone() {
    let p = Place::new(CHAIN.0);
    let mut r = p.begin(CHAIN.1);
    for _ in 0..4 { r.step().unwrap(); }
    drop(r);
    // What was 3.cr3 is thrown away, and a new photo came from the camera.
    for n in ["4.cr3", "4.xmp"] { p.remove(n) }
    // Some disks count time in steps of a few milliseconds.
    crate::background::pause(std::time::Duration::from_millis(30));
    p.write("4.cr3", "another photo");
    assert_eq!(p.look().unwrap().changes, [("3.cr3".into(), Some("2.cr3".into())), ("3.xmp".into(), Some("2.xmp".into()))]);
    assert_eq!(p.back(), Ok(()));
    assert_eq!(p.files()["4.cr3"], "another photo");
}

#[test]
fn tags_that_changed_since_go_along() {
    for new in [false, true] {
        let p = Place::new(if new { &["1.cr3", "2.cr3"] } else { &["1.cr3", "1.xmp", "2.cr3", "2.xmp"] });
        let mut r = p.begin(&[("1.cr3", "2.cr3"), ("2.cr3", "3.cr3")]);
        while r.step().unwrap() {}
        drop(r);
        for (n, text) in [("2.xmp", "tags of the first"), ("3.xmp", "tags of the second")] { p.write(n, text) }
        assert_eq!(p.back(), Ok(()));
        let after = p.files();
        assert_eq!((after.len(), &*after["1.xmp"], &*after["2.xmp"]), (4, "tags of the first", "tags of the second"));
    }
}

#[test]
fn nothing_else_is_renamed_until_the_names_are_back_or_kept() {
    for keeps in [false, true] {
        let p = Place::new(SWAP.0);
        let mut r = p.begin(SWAP.1);
        while !p.files().contains_key("2.png.xmp") || r.done < 3 { r.step().unwrap(); }
        // Still going on: nobody else may touch it.
        assert_eq!(p.look(), None);
        assert!(p.apply(&[("other.png", "x.png")]).unwrap_err().contains("still going on") && keep(&p.dir(), &p.home()).is_err());
        drop(r);
        let other = p.steps(&[("other.png", "x.png")]);
        for refused in [in_the_way(&other, &p.home()), apply(&other, &p.home())] { assert!(refused.unwrap_err().contains("cut off")) }
        if keeps {
            let before = p.files();
            keep(&p.dir(), &p.home()).unwrap();
            assert_eq!(p.files(), before);
        } else { p.back().unwrap() }
        assert_eq!(in_the_way(&other, &p.home()), Ok(()));
        apply(&other, &p.home()).unwrap();
        p.back().unwrap();
        assert!(p.files().len() == SWAP.0.len() && p.ours().is_empty());
    }
}

#[test]
fn what_was_shown_is_done_or_nothing_is() {
    let p = Place::new(SWAP.0);
    let mut r = p.begin(SWAP.1);
    for _ in 0..2 { r.step().unwrap(); }
    drop(r);
    let shown = p.look().unwrap();
    let missing = SWAP.0.iter().find(|n| !p.files().contains_key(**n)).unwrap();
    p.write(missing, "new");
    let before = p.files();
    assert!(put_back(&shown, &p.home()).unwrap_err().contains("changed meanwhile"));
    assert_eq!(p.files(), before);
}

/// A name that this disk can't have stands in for any reason to refuse.
#[test]
fn a_file_that_is_refused_doesnt_hold_up_the_others() {
    let p = Place::new(&["1.cr3", "2.cr3", "3.cr3", "z.cr3"]);
    let mut r = p.begin(&[("1.cr3", "2.cr3"), ("2.cr3", "3.cr3"), ("3.cr3", "4.cr3"), ("z.cr3", "5.cr3")]);
    while r.step().unwrap() {}
    drop(r);
    let impossible = "x".repeat(300) + ".cr3";
    let text = fs::read_to_string(p.notes()).unwrap().replacen("\"was\":\"2.cr3\"", &format!("\"was\":\"{impossible}\""), 1);
    fs::write(p.notes(), text).unwrap();
    let said = put_back(&p.look().unwrap(), &p.home()).unwrap_err();
    assert!(said.contains("not all old names are back"), "{said}");
    let after = p.files();
    assert!(after["1.cr3"].starts_with("1.cr3") && after["3.cr3"].starts_with("2.cr3") && after["4.cr3"].starts_with("3.cr3") && after["z.cr3"].starts_with("z.cr3"), "{after:?}");
    keep(&p.dir(), &p.home()).unwrap();
    p.apply(&[("1.cr3", "6.cr3")]).unwrap();
}

#[test]
fn a_rename_that_came_to_its_end_is_never_called_cut_off() {
    let p = Place::new(SWAP.0);
    let mut r = p.begin(SWAP.1);
    while r.step().unwrap() {}
    // Another copy of BridgeCraft has the turn, so the notes have to stay for now.
    let turn = notes::turn(&p.home()).unwrap();
    r.finish(&p.home());
    assert!(p.notes().exists());
    assert_eq!((p.look(), p.back()), (None, Ok(())));
    drop(turn);
    p.apply(&[("other.png", "x.png")]).unwrap();
    assert!(fs::read_dir(p.home().join("renames")).unwrap().all(|e| e.unwrap().path().extension().is_some_and(|e| e == "lock")), "no old notes are left");
}

#[test]
fn a_spare_tag_file_goes_away_even_if_the_program_stops_right_then() {
    for looks in [true, false] {
        let p = Place::new(&["1.cr3", "1.dng", "2.dng", "2.xmp"]);
        p.write("1.xmp", "same");
        p.write("2.xmp", "same");
        // Both photos come to share one tag file.
        let mut r = p.begin(&[("1.cr3", "9.cr3"), ("1.dng", "8.dng"), ("2.dng", "9.dng")]);
        while r.step().unwrap() {}
        let spare = r.page.spare.clone();
        assert_eq!(spare.len(), 1);
        r.notes.as_mut().unwrap().end();
        drop(r);
        assert_eq!(p.look(), None);
        if !looks {
            p.apply(&[("8.dng", "7.dng")]).unwrap();
            assert!(p.ours().is_empty());
            continue;
        }
        // Another hidden file is found here at the same time.
        p.write(".bridgecraft-7-1.lost.jpg.tmp", "lost");
        let found = p.look().unwrap();
        assert_eq!(found.changes, [(".bridgecraft-7-1.lost.jpg.tmp".into(), Some("lost.jpg".into()))]);
        put_back(&found, &p.home()).unwrap();
        assert!(p.ours().is_empty() && !p.files().contains_key("2.xmp"), "{:?}", p.files());
    }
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

#[test]
fn damaged_notes_say_nothing() {
    let p = Place::new(SWAP.0);
    let r = p.begin(SWAP.1);
    let (before, notes) = (p.files(), p.notes());
    drop(r);
    for text in ["", "\n", "nonsense\n+++", "\n{}\n+++", "\n{\"files\":[\n"] {
        fs::write(&notes, text).unwrap();
        assert_eq!((p.look(), p.files()), (None, before.clone()), "{text}");
    }
    p.apply(SWAP.1).unwrap();
}

#[cfg(unix)]
#[test]
fn the_notes_are_nobody_elses_business() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new(SWAP.0);
    let _r = p.begin(SWAP.1);
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!([mode(&p.home()), mode(&p.home().join("renames")), mode(&p.notes())], [0o700, 0o700, 0o600]);
}
