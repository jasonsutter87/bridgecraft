//! Taking files to another folder, with their sidecars. On the same disk they move. On another
//! one they are copied, and stay where they were. Nothing is ever replaced.
use crate::words::t;
use crate::tr;
use crate::clock::Instant;
use crate::disk as fs;
use crate::entry::Kind;
use crate::fsutil::{self, name_of, with_number};
use crate::meta::{all_in, by_sidecar, sidecar};
use crate::rename::Step;
use crate::files;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::time::Duration;

/// Files that go together, since RAW photos can share one sidecar.
#[derive(Clone, Debug)]
struct Group {
    files: Vec<Step>,
    side: Option<Side>,
    /// A name was taken, so these have a number in theirs.
    taken: bool,
}
#[derive(Clone, Debug)]
struct Side { step: Step, /** Photos that aren't going need it as well. */ stays: bool, /** The same one is there already. */ is_there: bool }

#[derive(Clone, Debug, Default)]
pub struct Plan { groups: Vec<Group>, problems: Vec<String> }

#[derive(Debug, Default)]
pub struct Done {
    pub moved: Vec<Step>,
    pub copied: usize,
    /// Their name was taken.
    pub skipped: usize,
    pub problems: Vec<String>,
    pub stopped: bool,
}

/// A sidecar, and whether files that aren't going use it too.
type Shared = (PathBuf, bool);

/// For comparing names without case: most Mac and Windows disks ignore it.
fn key(p: &Path) -> String { p.file_name().unwrap_or_default().to_string_lossy().to_lowercase() }

/// Those that aren't in the folder already. A sidecar goes along, or is copied if others need it.
pub fn plan(all: &[PathBuf], to: &Path) -> Plan {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.into());
    let (mut out, target) = (Plan::default(), real(to));
    let mut here: HashMap<&Path, bool> = HashMap::new();
    let going: Vec<&PathBuf> = all.iter().filter(|f| f.parent().is_some_and(|d| !*here.entry(d).or_insert_with(|| real(d) == target))).collect();
    let mut groups: Vec<(Vec<PathBuf>, Option<Shared>)> = vec![];
    let (sides, mut place) = (sides_of(&going), HashMap::new());
    for f in going {
        if !fs::is_file(f) { out.problems.push(tr!("{name}: it isn't there any more", name = name_of(f))); continue }
        // Most lead to a place seen from where they are.
        if fs::is_symlink(f) { out.problems.push(tr!("{name}: it is a link", name = name_of(f))); continue }
        let side = sides.get(f);
        // Moved, it would lead nowhere, and the tags would seem to be gone.
        if let Some(s) = side.filter(|s| fs::is_symlink(&s.0)) { out.problems.push(tr!("{name}: its tags are in {other}, which is a link", name = name_of(f), other = name_of(&s.0))); continue }
        match side.and_then(|s| place.get(&s.0)) {
            Some(&i) => { let g: &mut (Vec<PathBuf>, _) = &mut groups[i]; g.0.push(f.clone()) }
            None => { if let Some(s) = side { place.insert(&s.0, groups.len()); } groups.push((vec![f.clone()], side.cloned())) }
        }
    }
    let there = all_in(to);
    let mut names: HashSet<String> = there.iter().map(|p| key(p)).collect();
    let mut used: HashSet<String> = there.iter().filter(|p| Kind::of(p) != Kind::Folder).map(|p| key(&sidecar(p))).collect();
    for (files, side) in groups {
        let named = |n: usize| -> Vec<PathBuf> { files.iter().map(|f| to.join(with_number(&f.file_name().unwrap_or_default().to_string_lossy(), n))).collect() };
        // Nor may they get the tags of others, or give them theirs.
        let fits = |all: &[PathBuf]| all.iter().all(|p| { let s = key(&sidecar(p)); !names.contains(&key(p)) && !names.contains(&s) && !(side.is_some() && used.contains(&s))
            // Only the disk knows which names are the same to it: an é can be written in two ways.
            && !fsutil::is_taken(p) && !fsutil::is_taken(&sidecar(p)) });
        let Some(n) = (1..100_000).find(|n| fits(&named(*n))) else { continue };
        let new = named(n);
        let side = side.map(|(from, stays)| Side { step: Step { from, to: sidecar(&new[0]) }, stays, is_there: false });
        names.extend(new.iter().map(|p| key(p)).chain(side.iter().map(|s| key(&s.step.to))));
        used.extend(new.iter().map(|p| key(&sidecar(p))));
        out.groups.push(Group { files: files.into_iter().zip(new).map(|(from, to)| Step { from, to }).collect(), side, taken: n > 1 });
    }
    out
}

/// The sidecar of each file that has one.
fn sides_of(going: &[&PathBuf]) -> HashMap<PathBuf, Shared> {
    let leaving: HashSet<&PathBuf> = going.iter().copied().collect();
    let folders: HashSet<&Path> = going.iter().filter_map(|f| f.parent()).collect();
    folders.into_iter().flat_map(by_sidecar).flat_map(|(side, users)| {
        let stays = users.iter().any(|u| !leaving.contains(u));
        users.into_iter().map(move |u| (u, (side.clone(), stays)))
    }).collect()
}

/// The way back for files that moved: exactly to where they were.
pub fn plan_back(steps: &[Step]) -> Plan {
    let mut out = Plan::default();
    let from: Vec<&PathBuf> = steps.iter().map(|s| &s.from).collect();
    let (sides, mut place) = (sides_of(&from), HashMap::new());
    for s in steps {
        let old = sidecar(&s.to);
        let side = sides.get(&s.from);
        let same = |a: &Path| files::read(a, files::LARGEST).is_ok_and(|a| files::read(&old, files::LARGEST).is_ok_and(|b| a == b));
        let is_there = fsutil::is_taken(&old);
        if let Some(x) = side.filter(|x| fs::is_symlink(&x.0)) { out.problems.push(tr!("{name}: its tags are in {other}, which is a link", name = name_of(&s.from), other = name_of(&x.0))); continue }
        // It stayed for others when these went. If it says something else by now, neither may be lost.
        if is_there && !side.is_some_and(|x| same(&x.0)) { out.problems.push(tr!("{name}: {other} is there and has other tags", name = name_of(&s.to), other = name_of(&old))); continue }
        let one = Step { from: s.from.clone(), to: s.to.clone() };
        match side.and_then(|x| place.get(&x.0)) {
            Some(&i) => { let g: &mut Group = &mut out.groups[i]; g.files.push(one) }
            None => {
                if let Some(x) = side { place.insert(&x.0, out.groups.len()); }
                out.groups.push(Group { files: vec![one], side: side.map(|x| Side { step: Step { from: x.0.clone(), to: old }, stays: x.1, is_there }), taken: false });
            }
        }
    }
    out
}

impl Plan {
    pub fn files(&self) -> usize { self.groups.iter().map(|g| g.files.len()).sum() }
    /// Files whose name is taken there, with the name they would get.
    pub fn taken(&self) -> Vec<Step> { self.groups.iter().filter(|g| g.taken).flat_map(|g| g.files.clone()).collect() }
}

/// Carries it out. What fails stays where it was, with its sidecar, and the rest goes on.
pub fn carry_out(plan: Plan, copy: bool, skip_taken: bool, count: &AtomicUsize, stop: &AtomicBool) -> Done {
    let mut done = Done { problems: plan.problems, ..Default::default() };
    let mut groups = plan.groups;
    let mut others = Others::default();
    for i in 0..groups.len() {
        if groups[i].side.is_some() { others.look_again(&groups) }
        let g = &mut groups[i];
        if let Some(s) = &mut g.side { s.stays |= others.needed.contains(&s.step.from) }
        if stop.load(SeqCst) { done.stopped = true; break }
        if skip_taken && g.taken { done.skipped += g.files.len(); continue }
        let mut copying = copy;
        match one(g, &mut copying, count) {
            Ok(()) if copying => done.copied += g.files.len(),
            Ok(()) => done.moved.append(&mut g.files),
            Err(e) => done.problems.push(e),
        }
    }
    done
}

/// What files that stay need. The plan can be minutes old and moving can take as long, and a camera
/// may still be copying: a photo that needs the same tags can come at any time.
#[derive(Default)]
struct Others { needed: HashSet<PathBuf>, /** When we looked, and how long that took. */ last: Option<(Instant, Duration)> }
impl Others {
    /// Before nearly every group. In a folder of many thousands, looking is a tenth of the work at most.
    fn look_again(&mut self, groups: &[Group]) {
        const REST: u32 = 10;
        if self.last.is_some_and(|(at, took)| at.elapsed() < took * REST) { return }
        let start = Instant::now();
        self.needed = needed_by_others(groups);
        self.last = Some((Instant::now(), start.elapsed()));
    }
}

/// The sidecars that belong to files which stay, as it is now.
fn needed_by_others(groups: &[Group]) -> HashSet<PathBuf> {
    let leaving: HashSet<&PathBuf> = groups.iter().flat_map(|g| &g.files).map(|s| &s.from).collect();
    let folders: HashSet<&Path> = groups.iter().filter_map(|g| g.side.as_ref()?.step.from.parent()).collect();
    folders.into_iter().flat_map(by_sidecar).filter(|(_, users)| users.iter().any(|u| !leaving.contains(u))).map(|(side, _)| side).collect()
}

fn one(g: &Group, copying: &mut bool, count: &AtomicUsize) -> Result<(), String> {
    // What was done, and whether that was a copy.
    let mut log: Vec<(&Step, bool)> = vec![];
    let result = (|| {
        // The tags are there first and leave last, so the photo has them however this ends.
        if let Some(side) = g.side.as_ref().filter(|s| !s.is_there) {
            copy_new(&side.step).map_err(|e| format!("{}: {}", name_of(&side.step.from), plainly(e)))?;
            log.push((&side.step, true));
        }
        for s in &g.files {
            carry(s, copying).map_err(|e| format!("{}: {e}", name_of(&s.from)))?;
            log.push((s, *copying));
            count.fetch_add(1, SeqCst);
        }
        let Some(side) = &g.side else { return Ok(()) };
        if side.stays || *copying { return Ok(()) }
        fs::remove_file(&side.step.from).map_err(|e| format!("{}: {e}", name_of(&side.step.from)))
    })();
    if result.is_err() {
        for (s, copied) in log.into_iter().rev() {
            let _ = if copied { fs::remove_file(&s.to) } else { fsutil::rename_new(&s.to, &s.from) };
        }
    }
    result
}

/// Moves a file, or copies it from the moment that it turns out to be another disk.
fn carry(s: &Step, copying: &mut bool) -> io::Result<()> {
    if !*copying {
        match fsutil::rename_new(&s.from, &s.to) { Err(e) if e.kind() == io::ErrorKind::CrossesDevices => *copying = true, done => return done.map_err(plainly) }
    }
    copy_new(s).map_err(plainly)
}

fn plainly(e: io::Error) -> io::Error { if e.kind() == io::ErrorKind::AlreadyExists { io::Error::new(e.kind(), t("a file with that name just appeared there")) } else { e } }

/// A whole copy or none: it only gets its name once it is complete.
fn copy_new(s: &Step) -> io::Result<()> {
    let tmp = fsutil::temp_beside(&s.to);
    let done = (|| {
        let was = fs::metadata(&s.from)?;
        let n = files::copy(&s.from, &tmp)?;
        if n != was.len() || fs::metadata(&s.from)?.len() != n { return Err(io::Error::other(t("it changed while it was copied"))) }
        // Not every system keeps it, and it sorts the files.
        if let (Ok(t), Ok(f)) = (was.modified(), fs::OpenOptions::new().append(true).open(&tmp)) { let _ = f.set_modified(t); }
        fsutil::rename_new(&tmp, &s.to)
    })();
    if done.is_err() { let _ = fs::remove_file(&tmp); }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Desk { _keep: tempfile::TempDir, a: PathBuf, b: PathBuf }
    /// Each file holds its own path, so that a mix-up would show.
    fn desk(a: &[&str], b: &[&str]) -> Desk {
        let keep = tempfile::tempdir().unwrap();
        let top = keep.path().canonicalize().unwrap();
        for (d, all) in [("a", a), ("b", b)] {
            std::fs::create_dir(top.join(d)).unwrap();
            for n in all { std::fs::write(top.join(d).join(n), format!("{d}/{n}")).unwrap() }
        }
        Desk { a: top.join("a"), b: top.join("b"), _keep: keep }
    }
    impl Desk {
        fn plan(&self, names: &[&str]) -> Plan { plan(&names.iter().map(|n| self.a.join(n)).collect::<Vec<_>>(), &self.b) }
        fn go(&self, names: &[&str], copy: bool, skip: bool) -> Done { run(self.plan(names), copy, skip) }
        fn see(&self) -> (Vec<String>, Vec<String>) { (seen(&self.a), seen(&self.b)) }
    }
    fn run(p: Plan, copy: bool, skip: bool) -> Done { carry_out(p, copy, skip, &AtomicUsize::new(0), &AtomicBool::new(false)) }
    /// Without what a Mac puts beside files on disks of other systems.
    fn seen(d: &Path) -> Vec<String> { let mut v: Vec<_> = all_in(d).iter().map(|p| p.file_name().unwrap().to_str().unwrap().to_owned()).collect(); v.sort(); v.retain(|n| !n.starts_with("._")); v }
    fn back(d: &Done) -> Done { run(plan_back(&crate::rename::undo(&d.moved)), false, false) }

    #[test]
    fn a_name_that_is_the_same_to_the_disk_gets_a_number() {
        let d = desk(&["caf\u{e9}.jpg"], &["cafe\u{301}.jpg"]);
        let one_name = d.b.join("caf\u{e9}.jpg").exists();
        let done = d.go(&["caf\u{e9}.jpg"], false, false);
        assert!(done.moved.len() == 1 && done.problems.is_empty(), "{:?}", done.problems);
        assert_eq!((d.see().1.len(), d.b.join("caf\u{e9} 2.jpg").exists()), (2, one_name));
    }

    #[cfg(unix)]
    #[test]
    fn a_sidecar_that_is_a_link_stays_with_its_photo() {
        let d = desk(&["x.jpg", "y.jpg"], &[]);
        std::fs::create_dir(d.a.join("tags")).unwrap();
        std::fs::write(d.a.join("tags/x.xmp"), "tags").unwrap();
        std::os::unix::fs::symlink("tags/x.xmp", d.a.join("x.jpg.xmp")).unwrap();
        let done = d.go(&["x.jpg", "y.jpg"], false, false);
        assert_eq!((d.see().1, done.problems.len()), (vec!["y.jpg".to_owned()], 1), "{:?}", done.problems);
        assert_eq!(std::fs::read_to_string(d.a.join("x.jpg.xmp")).unwrap(), "tags");
    }

    #[test]
    fn files_go_with_their_sidecars_and_come_back() {
        let d = desk(&["x.jpg", "x.jpg.xmp", "y.cr3", "y.xmp", "z.png"], &["other.jpg"]);
        let was = d.see();
        let done = d.go(&["x.jpg", "y.cr3"], false, false);
        assert_eq!((done.moved.len(), done.copied, done.problems.len()), (2, 0, 0));
        assert_eq!(d.see(), (vec!["z.png".into()], ["other.jpg", "x.jpg", "x.jpg.xmp", "y.cr3", "y.xmp"].map(String::from).into()));
        assert_eq!(std::fs::read_to_string(d.b.join("y.xmp")).unwrap(), "a/y.xmp");
        assert!(back(&done).problems.is_empty());
        assert_eq!(d.see(), was);
    }

    #[test]
    fn a_shared_sidecar_stays_for_those_that_need_it() {
        let d = desk(&["x.cr3", "x.nef", "x.xmp"], &[]);
        let done = d.go(&["x.cr3"], false, false);
        assert_eq!(d.see(), (vec!["x.nef".into(), "x.xmp".into()], vec!["x.cr3".into(), "x.xmp".into()]));
        assert!(back(&done).problems.is_empty());
        assert_eq!(d.see(), (["x.cr3", "x.nef", "x.xmp"].map(String::from).into(), vec![]));
        // New tags since then aren't lost.
        let done = d.go(&["x.cr3"], false, false);
        std::fs::write(d.b.join("x.xmp"), "new").unwrap();
        assert_eq!(back(&done).problems.len(), 1);
        assert_eq!(d.see().1, ["x.cr3", "x.xmp"]);
        // Both together take it along.
        let d = desk(&["x.cr3", "x.nef", "x.xmp"], &[]);
        d.go(&["x.cr3", "x.nef"], false, false);
        assert_eq!(d.see(), (vec![], ["x.cr3", "x.nef", "x.xmp"].map(String::from).into()));
    }

    #[test]
    fn a_taken_name_gets_a_number_or_is_left_and_never_replaced() {
        let d = desk(&["x.jpg", "x.jpg.xmp", "free.jpg"], &["X.JPG", "x 2.jpg"]);
        let p = d.plan(&["x.jpg", "free.jpg"]);
        assert_eq!((p.files(), p.taken()), (2, vec![Step { from: d.a.join("x.jpg"), to: d.b.join("x 3.jpg") }]));
        let done = run(p, false, true);
        assert_eq!((done.moved.len(), done.skipped), (1, 1));
        assert_eq!(d.see().0, ["x.jpg", "x.jpg.xmp"]);
        let done = d.go(&["x.jpg"], false, false);
        assert_eq!(done.moved.len(), 1);
        assert_eq!(d.see().1, ["X.JPG", "free.jpg", "x 2.jpg", "x 3.jpg", "x 3.jpg.xmp"]);
        assert_eq!(std::fs::read_to_string(d.b.join("X.JPG")).unwrap(), "b/X.JPG");
        // One that appears after the plan was made isn't replaced either.
        std::fs::write(d.a.join("late.jpg"), "mine").unwrap();
        let p = d.plan(&["late.jpg"]);
        std::fs::write(d.b.join("late.jpg"), "theirs").unwrap();
        assert!(run(p, false, false).problems[0].contains("just appeared"));
        assert_eq!((std::fs::read(d.a.join("late.jpg")).unwrap(), std::fs::read(d.b.join("late.jpg")).unwrap()), (b"mine".to_vec(), b"theirs".to_vec()));
    }

    #[test]
    fn nobody_gets_the_tags_of_another_photo() {
        // A sidecar without a photo, and a photo without a sidecar, where the other half arrives.
        for (a, b) in [(&["x.cr3"][..], &["x.xmp"][..]), (&["x.cr3", "x.xmp"], &["x.nef"])] {
            let d = desk(a, b);
            let done = d.go(&["x.cr3"], false, false);
            assert_eq!(done.moved[0].to, d.b.join("x 2.cr3"), "{a:?} {b:?}");
        }
        // Two folders can have photos of one name.
        let d = desk(&["x.jpg"], &[]);
        let c = d.a.with_file_name("c");
        std::fs::create_dir(&c).unwrap();
        std::fs::write(c.join("x.jpg"), "c").unwrap();
        assert_eq!(run(plan(&[d.a.join("x.jpg"), c.join("x.jpg")], &d.b), false, false).moved.len(), 2);
        assert_eq!(d.see().1, ["x 2.jpg", "x.jpg"]);
    }

    #[test]
    fn a_copy_leaves_the_file_and_keeps_its_date() {
        let d = desk(&["x.jpg", "x.jpg.xmp"], &[]);
        let long_ago = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        std::fs::File::options().write(true).open(d.a.join("x.jpg")).unwrap().set_modified(long_ago).unwrap();
        let done = d.go(&["x.jpg"], true, false);
        assert_eq!((done.moved.len(), done.copied), (0, 1));
        assert_eq!(d.see(), (vec!["x.jpg".into(), "x.jpg.xmp".into()], vec!["x.jpg".into(), "x.jpg.xmp".into()]));
        assert_eq!(std::fs::metadata(d.b.join("x.jpg")).unwrap().modified().unwrap(), long_ago);
    }

    /// Such as the second photo of a camera that is still copying.
    #[test]
    fn a_photo_that_comes_after_the_plan_keeps_its_tags() {
        let d = desk(&["x.cr3", "x.xmp"], &[]);
        let p = d.plan(&["x.cr3"]);
        std::fs::write(d.a.join("x.nef"), "late").unwrap();
        assert_eq!(run(p, false, false).moved.len(), 1);
        assert_eq!(d.see(), (vec!["x.nef".into(), "x.xmp".into()], vec!["x.cr3".into(), "x.xmp".into()]));
    }

    #[test]
    fn a_photo_that_comes_during_a_long_move_keeps_its_tags() {
        const MANY: usize = 3000;
        let d = desk(&["zz.cr3", "zz.xmp"], &[]);
        let mut all: Vec<_> = (0..MANY).map(|i| d.a.join(format!("p{i:04}.jpg"))).collect();
        for p in &all { std::fs::write(p, "x").unwrap() }
        all.push(d.a.join("zz.cr3"));
        let (p, count) = (plan(&all, &d.b), AtomicUsize::new(0));
        std::thread::scope(|t| {
            t.spawn(|| { while count.load(SeqCst) < 100 { std::thread::yield_now() } std::fs::write(d.a.join("zz.nef"), "late").unwrap() });
            assert_eq!(carry_out(p, false, false, &count, &AtomicBool::new(false)).moved.len(), MANY + 1);
        });
        assert_eq!(seen(&d.a), ["zz.nef", "zz.xmp"]);
        assert!(d.b.join("zz.xmp").exists());
    }

    #[test]
    fn a_failure_puts_the_photo_back_and_the_others_go_on() {
        let d = desk(&["x.cr3", "x.xmp", "y.jpg"], &[]);
        let p = d.plan(&["x.cr3", "y.jpg", "gone.jpg"]);
        std::fs::write(d.b.join("x.xmp"), "late").unwrap();
        let done = run(p, false, false);
        assert_eq!((done.problems.len(), done.moved.len()), (2, 1));
        assert_eq!(d.see(), (vec!["x.cr3".into(), "x.xmp".into()], vec!["x.xmp".into(), "y.jpg".into()]));
        // In the folder they are in, there is nothing to do.
        assert_eq!(plan(&[d.a.join("x.cr3")], &d.a).files(), 0);
        let stopped = carry_out(d.plan(&["x.cr3"]), false, false, &AtomicUsize::new(0), &AtomicBool::new(true));
        assert!(stopped.stopped && stopped.moved.is_empty() && d.a.join("x.cr3").exists());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("y.jpg", d.a.join("link.jpg")).unwrap();
            std::fs::write(d.a.join("y.jpg"), "y").unwrap();
            assert!(d.go(&["link.jpg"], false, false).problems[0].contains("link"));
        }
    }

    /// BRIDGECRAFT_OTHER_DISK=/Volumes/Stick cargo test -p bridgecraft-core --lib another_disk -- --ignored
    #[test]
    #[ignore = "needs a second disk"]
    fn another_disk_gets_a_copy() {
        let other = tempfile::tempdir_in(std::env::var_os("BRIDGECRAFT_OTHER_DISK").unwrap()).unwrap();
        let d = desk(&["x.cr3", "x.xmp", "y.jpg"], &[]);
        let done = run(plan(&["x.cr3", "y.jpg"].map(|n| d.a.join(n)), other.path()), false, false);
        assert_eq!((done.moved.len(), done.copied, done.problems), (0, 2, vec![]));
        assert_eq!((d.see().0, seen(other.path())), (["x.cr3", "x.xmp", "y.jpg"].map(String::from).into(), ["x.cr3", "x.xmp", "y.jpg"].map(String::from).into()));
    }
}
