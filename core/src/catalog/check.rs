//! Compares a picked folder with what the catalog knows. Only files that are new or changed are read.
//! A file that moved keeps everything, and so does a folder that can't be read now.
use super::{inside, is_within, short_hash, Catalog, Record, Shelves, Top};
use crate::duplicates::PACKAGES;
use crate::entry::{self, ext_of, Entry, Kind, Stamp};
use crate::{disk as fs, facts, library, meta, pictures};
use image::RgbaImage;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;

/// Saving a change of tags takes no longer. Whoever has its turn after that is comparing the folder.
const A_MOMENT: Duration = Duration::from_secs(3);
/// What was read is saved after so many files.
const SAVE_AFTER: usize = 100;
/// With fewer files than this, other files are taken for the same ones after an edit, if all names are still there.
const FEW: usize = 8;

/// How many files were read, of those that have to be.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress { pub done: usize, pub all: usize, /** Counts up each time something was saved. */ pub saved: usize }

/// A file that is somewhere else now, or that a picked folder was moved with.
#[derive(Clone, Debug, PartialEq)]
pub struct Move { pub from: PathBuf, pub to: PathBuf, pub stamp: Stamp }

#[derive(Debug, PartialEq)]
pub enum Went {
    Checked(Vec<Move>),
    Stopped,
    /// The folder isn't there, or is empty, as when its drive isn't connected.
    Away,
    /// There are files, but none that the catalog knows. It may be another drive.
    Strange,
    /// Another window is doing the same.
    Busy,
}

/// Makes the small picture of a file.
pub type Draw<'a> = &'a mut dyn FnMut(&Path) -> Option<RgbaImage>;

pub struct Check<'a> {
    pub catalog: &'a Catalog,
    pub top: &'a Top,
    pub stop: &'a AtomicBool,
    /// Someone said that these are the right files, however strange they look.
    pub sure: bool,
}

/// What is there now, and the folders that can't be read, which may still have everything.
#[derive(Default)]
struct There { folders: BTreeMap<String, Vec<Entry>>, closed: BTreeSet<String> }

/// A file that has to be read, and what was known about it before.
struct ToRead { entry: Entry, was: Option<Record> }

#[derive(Default)]
struct Compared { shelves: Shelves, moves: Vec<(String, Record, PathBuf)>, to_read: Vec<(String, ToRead)>, known: usize }

impl Check<'_> {
    pub fn run(&self, draw: Draw, told: &mut dyn FnMut(Progress)) -> io::Result<Went> {
        // Held until the end, and by one window only.
        let turn = library::turn(&self.catalog.home(&self.top.id).join("check.json"), A_MOMENT);
        let Ok(_turn) = turn else { return Ok(Went::Busy) };
        let Ok(there) = self.look_around() else { return Ok(Went::Away) };
        if self.stop.load(SeqCst) { return Ok(Went::Stopped) }
        let before = self.catalog.shelves(&self.top.id);
        let had = before.values().map(Vec::len).sum::<usize>();
        if had > 0 && there.folders.values().all(Vec::is_empty) && there.closed.is_empty() { return Ok(Went::Away) }
        let mut now = self.compare(&before, there);
        let edited = had < FEW && now.to_read.iter().filter(|(_, r)| r.was.is_some()).count() == had;
        if had > 0 && now.known == 0 && !edited && !self.sure { return Ok(Went::Strange) }
        self.save_changes(&before, &now.shelves)?;
        let moves = now.moves.iter().map(|(from, r, to)| Move { from: super::place(&self.top.path, from).join(&r.name), to: to.clone(), stamp: r.stamp() }).collect();
        if !self.read_new(&mut now, draw, told)? { return Ok(Went::Stopped) }
        self.catalog.tidy(&self.top.id, &now.shelves);
        Ok(Went::Checked(moves))
    }

    /// Lists all folders. Links aren't followed, and hidden files are left out.
    fn look_around(&self) -> io::Result<There> {
        let mut out = There::default();
        let mut next = vec![self.top.path.clone()];
        while let Some(dir) = next.pop() {
            if self.stop.load(SeqCst) { break }
            let Some(name) = inside(&self.top.path, &dir) else { continue };
            match entry::list(&dir, false) {
                Err(e) if name.is_empty() => return Err(e),
                // Even if it says that it isn't there: it was a moment ago, so the drive may have just been unplugged.
                Err(_) => { out.closed.insert(name); }
                Ok(all) => {
                    let (folders, files): (Vec<_>, Vec<_>) = all.into_iter().partition(|e| e.kind == Kind::Folder);
                    next.extend(folders.into_iter().map(|e| e.path).filter(|p| !fs::is_symlink(p) && !PACKAGES.contains(&ext_of(p).as_str())));
                    out.folders.insert(name, files);
                }
            }
        }
        Ok(out)
    }

    /// Sorts what is there into what is known, what moved, and what has to be read.
    fn compare(&self, before: &Shelves, there: There) -> Compared {
        let mut out = Compared::default();
        for (folder, all) in before { if there.closed.iter().any(|c| is_within(folder, c)) { out.known += all.len(); out.shelves.insert(folder.clone(), all.clone()); } }
        let known: HashMap<(&str, &str), &Record> = before.iter().flat_map(|(f, all)| all.iter().map(move |r| ((f.as_str(), r.name.as_str()), r))).collect();
        let mut new = vec![];
        for (folder, all) in &there.folders {
            for e in all {
                let Some(r) = Record::new(e) else { continue };
                match known.get(&(folder.as_str(), r.name.as_str())) {
                    Some(was) if was.is_current(e) => { out.known += 1; out.shelves.entry(folder.clone()).or_default().push((*was).clone()) }
                    Some(was) => {
                        out.known += was.is_same_file(e) as usize;
                        // What was known stays until the file has been read again.
                        out.shelves.entry(folder.clone()).or_default().push((*was).clone());
                        out.to_read.push((folder.clone(), ToRead { entry: e.clone(), was: Some((*was).clone()) }));
                    }
                    None => new.push((folder.clone(), e.clone(), r)),
                }
            }
        }
        self.find_moved(before, &there, new, &mut out);
        // In the order they are saved in, so that nothing is written again only because a disk lists it differently.
        for all in out.shelves.values_mut() { all.sort_by(|a, b| a.name.cmp(&b.name)) }
        out
    }

    /// Of files that are new here, those that were elsewhere before.
    fn find_moved(&self, before: &Shelves, there: &There, new: Vec<(String, Entry, Record)>, out: &mut Compared) {
        let closed = |folder: &str| there.closed.iter().any(|c| is_within(folder, c));
        let mut gone: HashMap<_, Vec<(&str, &Record)>> = HashMap::new();
        for (folder, all) in before.iter().filter(|(f, _)| !closed(f)) {
            let names: HashSet<&OsStr> = there.folders.get(folder).into_iter().flatten().filter_map(|e| e.path.file_name()).collect();
            for r in all.iter().filter(|r| !names.contains(OsStr::new(&r.name))) { gone.entry(r.likeness()).or_default().push((folder, r)) }
        }
        let mut alike: HashMap<_, usize> = HashMap::new();
        for (_, _, r) in &new { *alike.entry(r.likeness()).or_default() += 1 }
        for (folder, e, r) in new {
            let was = gone.get_mut(&r.likeness()).and_then(|all| {
                // With several that could be it, only one of the same name is.
                let at = if all.len() == 1 && alike[&r.likeness()] == 1 { Some(0) } else { all.iter().position(|(_, w)| w.name == r.name) };
                at.map(|i| all.swap_remove(i))
            });
            let Some((from, was)) = was else { out.to_read.push((folder, ToRead { entry: e, was: None })); continue };
            out.known += 1;
            let current = was.is_current(&e);
            let moved = if current { r.like(was) } else { was.named(r.name) };
            if !current { out.to_read.push((folder.clone(), ToRead { entry: e.clone(), was: Some(moved.clone()) })) }
            out.shelves.entry(folder).or_default().push(moved);
            out.moves.push((from.into(), was.clone(), e.path));
        }
    }

    /// Where files went comes first: whenever this stops, no file is in none of the two places.
    fn save_changes(&self, before: &Shelves, now: &Shelves) -> io::Result<()> {
        for (folder, all) in now { if before.get(folder) != Some(all) && all.len() >= before.get(folder).map_or(0, Vec::len) { self.catalog.save(&self.top.id, folder, all)? } }
        for (folder, all) in before {
            let left = now.get(folder).map_or(&[][..], Vec::as_slice);
            if left.len() < all.len() { self.catalog.save(&self.top.id, folder, left)? }
        }
        Ok(())
    }

    /// False if it was stopped.
    fn read_new(&self, now: &mut Compared, draw: Draw, told: &mut dyn FnMut(Progress)) -> io::Result<bool> {
        // Folder by folder, in the order of their names.
        now.to_read.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| entry::natural(&a.1.entry.name, &b.1.entry.name)));
        let mut p = Progress { all: now.to_read.len(), ..Progress::default() };
        told(p);
        let to_read = std::mem::take(&mut now.to_read);
        let mut unsaved = 0;
        for (i, (folder, one)) in to_read.iter().enumerate() {
            let stopped = self.stop.load(SeqCst);
            if !stopped {
                if let Some(r) = self.read(folder, one, draw)? {
                    let shelf = now.shelves.entry(folder.clone()).or_default();
                    match shelf.iter_mut().find(|w| w.name == r.name) { Some(w) => *w = r, None => shelf.push(r) }
                }
                (unsaved, p.done) = (unsaved + 1, i + 1);
            }
            let last = to_read.get(i + 1).is_none_or(|n| n.0 != *folder);
            if unsaved > 0 && (last || stopped || unsaved >= SAVE_AFTER) {
                self.catalog.save(&self.top.id, folder, now.shelves.get(folder).map_or(&[][..], Vec::as_slice))?;
                (unsaved, p.saved) = (0, p.saved + 1);
            }
            if stopped { return Ok(false) }
            told(p);
        }
        Ok(true)
    }

    fn read(&self, folder: &str, ToRead { entry: e, was }: &ToRead, draw: Draw) -> io::Result<Option<Record>> {
        let Some(mut r) = Record::new(e) else { return Ok(None) };
        // One that went to the cloud keeps what was known. Reading it would download it.
        if e.online_only || e.sidecar_online_only && was.is_some() { return Ok(Some(match was.as_ref().filter(|w| w.is_same_file(e)) { Some(w) => r.like(w), None => r })) }
        // One strange file must not cost the rest theirs.
        let known = catch_unwind(|| (meta::read(&e.path).unwrap_or_default(), facts::read(&e.path))).unwrap_or_default();
        r.know(known.0, &known.1);
        let shows = pictures::has_thumbnail(&e.path, e.kind);
        r.picture = match was.as_ref().filter(|w| w.is_same_file(e) && w.turn() == r.turn()) {
            _ if !shows => None,
            Some(w) if w.picture.is_some() => w.picture.clone(),
            _ => self.draw(folder, &r, &e.path, draw)?,
        };
        // If its drive was unplugged meanwhile, or it changed, what was read of it means nothing. The next check reads it.
        Ok(entry::load(&e.path).is_some_and(|now| now.stamp() == e.stamp()).then_some(r))
    }

    fn draw(&self, folder: &str, r: &Record, path: &Path, draw: Draw) -> io::Result<Option<String>> {
        let Some(img) = catch_unwind(AssertUnwindSafe(|| draw(path))).ok().flatten() else { return Ok(None) };
        let name = short_hash(&format!("{folder}/{} {:?} {}", r.name, r.likeness().0, r.turn()));
        self.catalog.keep_picture(&self.top.id, &name, img)?;
        Ok(Some(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::Edit;
    use std::sync::atomic::AtomicUsize;

    struct Desk { _keep: tempfile::TempDir, photos: PathBuf, catalog: Catalog, top: Top, drawn: AtomicUsize }

    fn photo(p: &Path, shade: u8) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        // Of different sizes, as real ones are.
        image::RgbImage::from_fn(30 + shade as u32, 20, |x, _| image::Rgb([shade, x as u8, 0])).save(p).unwrap();
    }

    /// Ten photos in two folders, one of them with stars.
    fn desk() -> Desk {
        let keep = tempfile::tempdir().unwrap();
        let photos = keep.path().join("drive/photos");
        for n in 0..10 { photo(&photos.join(if n < 5 { format!("a/{n}.png") } else { format!("a/deep/{n}.png") }), n) }
        crate::meta::edit(&photos.join("a/1.png"), &[Edit::Rating(4), Edit::AddKeyword("sea".into())]).unwrap();
        let catalog = Catalog::new(keep.path().join("catalog"));
        let top = catalog.add(&photos).unwrap();
        Desk { photos, catalog, top, drawn: AtomicUsize::new(0), _keep: keep }
    }

    impl Desk {
        fn check_as(&self, sure: bool, stop_after: usize) -> Went {
            let stop = AtomicBool::new(false);
            let top = self.catalog.tops().unwrap().remove(0);
            let check = Check { catalog: &self.catalog, top: &top, stop: &stop, sure };
            check.run(&mut |p| { self.drawn.fetch_add(1, SeqCst); image::open(p).ok().map(|i| i.into_rgba8()) }, &mut |p| if p.done >= stop_after { stop.store(true, SeqCst) }).unwrap()
        }
        fn check(&self) -> Went { self.check_as(false, usize::MAX) }
        /// How many pictures the last check made.
        fn drawn(&self) -> usize { self.drawn.swap(0, SeqCst) }
        fn names(&self) -> Vec<String> { self.catalog.shelves(&self.top.id).iter().flat_map(|(f, all)| all.iter().map(move |r| format!("{f}/{}", r.name))).collect::<BTreeSet<_>>().into_iter().collect() }
        fn record(&self, folder: &str, name: &str) -> Record { self.catalog.shelves(&self.top.id)[folder].iter().find(|r| r.name == name).unwrap().clone() }
        fn pictures(&self) -> usize { self.catalog.all_pictures(&self.top.id).count() }
    }

    #[test]
    fn everything_is_known_once_and_read_once() {
        let d = desk();
        assert_eq!((d.check(), d.names().len(), d.drawn(), d.pictures()), (Went::Checked(vec![]), 10, 10, 10));
        let r = d.record("a", "1.png");
        assert_eq!((r.tags().rating, r.tags().keywords, r.facts().size), (4, vec!["sea".to_string()], Some([31, 20])));
        assert!(d.catalog.picture(&d.top.id, &r).unwrap().is_file());
        assert_eq!((d.check(), d.drawn()), (Went::Checked(vec![]), 0), "nothing changed");
        // As if BridgeCraft were started again.
        assert_eq!(Catalog::new(d.catalog.dir.clone()).shelves(&d.top.id).len(), 2);
        let e = r.entry(&d.photos.join("a"), true);
        assert!(e.offline && e.online_only && e.path == d.photos.join("a/1.png"));
        assert_eq!(Entry { offline: false, online_only: false, ..e }, entry::load(&d.photos.join("a/1.png")).unwrap());
    }

    #[test]
    fn a_drive_that_is_away_loses_nothing() {
        let d = desk();
        d.check();
        let before = d.catalog.shelves(&d.top.id);
        let away = d.photos.with_file_name("elsewhere");
        std::fs::rename(&d.photos, &away).unwrap();
        assert_eq!(d.check(), Went::Away);
        // On Linux the folder that it was mounted on may stay, and be empty.
        std::fs::create_dir(&d.photos).unwrap();
        assert_eq!(d.check(), Went::Away);
        // Another drive has the same letter.
        for n in 0..12 { photo(&d.photos.join(format!("a/{n}.png")), 100 + n) }
        assert_eq!(d.check(), Went::Strange);
        assert_eq!((d.catalog.shelves(&d.top.id), d.pictures()), (before.clone(), 10));
        // The drive has another place now.
        d.drawn();
        d.catalog.relink(&d.top.id, &away).unwrap();
        assert_eq!((d.check(), d.drawn(), d.catalog.shelves(&d.top.id)), (Went::Checked(vec![]), 0, before));
        // It is another drive after all, and the person says so.
        d.catalog.relink(&d.top.id, &d.photos).unwrap();
        assert!(matches!(d.check_as(true, usize::MAX), Went::Checked(_)));
        assert_eq!((d.names().len(), d.pictures()), (12, 12));
    }

    #[test]
    fn a_wrong_folder_costs_nothing_however_few_files_there_are() {
        let d = desk();
        for n in 1..10 { std::fs::remove_file(d.photos.join(if n < 5 { format!("a/{n}.png") } else { format!("a/deep/{n}.png") })).unwrap() }
        d.check();
        photo(&d.photos.with_file_name("wrong").join("x.png"), 99);
        d.catalog.relink(&d.top.id, &d.photos.with_file_name("wrong")).unwrap();
        assert_eq!((d.check(), d.names()), (Went::Strange, vec!["a/0.png".to_string()]));
        // The only file was edited, which is nothing strange.
        d.catalog.relink(&d.top.id, &d.photos).unwrap();
        photo(&d.photos.join("a/0.png"), 9);
        assert_eq!((d.check(), d.record("a", "0.png").facts().size), (Went::Checked(vec![]), Some([39, 20])));
    }

    /// Cameras give the same names again and again.
    #[test]
    fn another_card_with_one_name_in_common_costs_nothing() {
        let d = desk();
        std::fs::remove_dir_all(d.photos.join("a/deep")).unwrap();
        d.check();
        let was = d.names();
        std::fs::remove_dir_all(&d.photos).unwrap();
        for (n, shade) in [("1", 150), ("9", 151)] { photo(&d.photos.join(format!("a/{n}.png")), shade) }
        assert_eq!((d.check(), d.names(), d.record("a", "1.png").tags().rating), (Went::Strange, was, 4));
    }

    #[test]
    fn what_is_saved_cant_lead_out_of_the_folder() {
        let d = desk();
        d.check();
        let write = |at: &str, folder: &str, name: &str| {
            let mut s: serde_json::Value = serde_json::from_slice(&std::fs::read(d.catalog.shelf(&d.top.id, "a/deep")).unwrap()).unwrap();
            (s["folder"], s["files"][0]["name"]) = (folder.into(), name.into());
            std::fs::write(d.catalog.shelf(&d.top.id, at), serde_json::to_vec(&s).unwrap()).unwrap();
        };
        for name in ["/etc/hosts", "../x.png", "..", ".", "", "x/y.png", "x.png/", "x/."] {
            write("a", "a", name);
            assert_eq!(d.names().len(), 9, "{name:?} is left out, and the others stay");
        }
        // Not in its own file, or not in the picked folder at all.
        for (at, folder) in [("a", "b"), ("..", ".."), ("a/../..", "a/../.."), ("/etc", "/etc"), ("a//b", "a//b"), ("a/", "a/")] {
            std::fs::remove_file(d.catalog.shelf(&d.top.id, "a")).ok();
            write(at, folder, "x.png");
            assert_eq!(d.names().len(), 5, "{folder:?}");
            std::fs::remove_file(d.catalog.shelf(&d.top.id, at)).ok();
        }
    }

    #[test]
    fn what_moves_or_is_renamed_keeps_everything() {
        let d = desk();
        d.check();
        let was = d.record("a", "1.png");
        d.drawn();
        std::fs::rename(d.photos.join("a/1.png"), d.photos.join("one.png")).unwrap();
        std::fs::rename(d.photos.join("a/deep"), d.photos.join("b")).unwrap();
        let Went::Checked(moves) = d.check() else { panic!() };
        assert_eq!((moves.len(), d.drawn(), d.names().len(), d.pictures()), (6, 0, 10, 10));
        assert!(moves.contains(&Move { from: d.photos.join("a/1.png"), to: d.photos.join("one.png"), stamp: was.stamp() }));
        assert_eq!((d.record("", "one.png").picture, d.record("", "one.png").tags()), (was.picture.clone(), was.tags()));
        assert!(!d.catalog.shelves(&d.top.id).contains_key("a/deep"));
    }

    #[test]
    fn what_changes_is_read_again_and_what_goes_is_forgotten() {
        let d = desk();
        d.check();
        d.drawn();
        photo(&d.photos.join("a/2.png"), 200);
        std::fs::remove_file(d.photos.join("a/3.png")).unwrap();
        photo(&d.photos.join("a/new.png"), 77);
        assert_eq!((d.check(), d.drawn(), d.names().len(), d.pictures()), (Went::Checked(vec![]), 2, 10, 10));
        assert_eq!(d.record("a", "2.png").facts().size, Some([230, 20]));
        // Only its sidecar changed: the picture is the same.
        let raw = d.photos.join("a/r.dng");
        std::fs::write(&raw, "not really one").unwrap();
        d.check();
        d.drawn();
        crate::meta::edit(&raw, &[Edit::Rating(2)]).unwrap();
        d.check();
        assert_eq!((d.record("a", "r.dng").tags().rating, d.names().len()), (2, 11));
    }

    #[test]
    fn it_can_be_stopped_and_goes_on_where_it_was() {
        let d = desk();
        assert_eq!((d.check_as(false, 3), d.names().len(), d.drawn()), (Went::Stopped, 3, 3));
        assert_eq!((d.check(), d.names().len(), d.drawn()), (Went::Checked(vec![]), 10, 7));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cant_be_read_keeps_what_is_known() {
        use std::os::unix::fs::PermissionsExt;
        let d = desk();
        d.check();
        let deep = d.photos.join("a/deep");
        std::fs::set_permissions(&deep, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root can read everything.
        if std::fs::read_dir(&deep).is_err() { assert_eq!((d.check(), d.names().len(), d.pictures()), (Went::Checked(vec![]), 10, 10)) }
        std::fs::set_permissions(&deep, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn a_drive_that_is_unplugged_meanwhile_loses_nothing() {
        let d = desk();
        for (known, left) in [(0, 2), (10, 10)] {
            let away = d.photos.with_file_name("elsewhere");
            // Those that are known already have to be read again.
            if known > 0 { for n in 0..5 { photo(&d.photos.join(format!("a/{n}.png")), 50 + n) } }
            let stop = AtomicBool::new(false);
            let check = Check { catalog: &d.catalog, top: &d.top, stop: &stop, sure: false };
            let mut n = 0;
            let went = check.run(&mut |p| { n += 1; let img = image::open(p).ok().map(|i| i.into_rgba8()); if n == 3 { std::fs::rename(&d.photos, &away).unwrap() } img }, &mut |_| {}).unwrap();
            assert_eq!((went, d.names().len()), (Went::Checked(vec![]), left));
            assert!(d.catalog.shelves(&d.top.id).values().flatten().all(|r| r.picture.is_some() && r.facts().size.is_some()));
            std::fs::rename(&away, &d.photos).unwrap();
            d.check();
            assert_eq!(d.names().len(), 10, "the rest is read when it is back");
        }
    }

    #[test]
    fn two_windows_dont_check_at_once() {
        let d = desk();
        let held = library::turn(&d.catalog.home(&d.top.id).join("check.json"), Duration::ZERO).unwrap();
        assert_eq!(d.check(), Went::Busy);
        drop(held);
        assert_eq!(d.check(), Went::Checked(vec![]));
    }

    #[test]
    fn a_damaged_file_costs_only_its_own_folder() {
        let d = desk();
        d.check();
        std::fs::write(d.catalog.shelf(&d.top.id, "a"), "{").unwrap();
        assert_eq!(d.names().len(), 5);
        d.check();
        assert_eq!(d.names().len(), 10);
    }

    #[test]
    fn folders_are_picked_once_and_taken_out_again() {
        let d = desk();
        d.check();
        let add = |p: &Path| d.catalog.add(p).unwrap_err();
        assert!(add(&d.photos).contains("already") && add(&d.photos.join("a")).contains("already") && add(d.photos.parent().unwrap()).contains("Take that out first"));
        let other = d.catalog.add(&d.photos.with_file_name("photos 2")).unwrap();
        assert!(d.catalog.relink(&other.id, &d.photos.join("a")).is_err());
        d.catalog.remove(&d.top.id).unwrap();
        assert_eq!((d.catalog.tops().unwrap(), d.catalog.home(&d.top.id).exists(), d.photos.join("a/1.png").is_file()), (vec![other], false, true));
        std::fs::write(d.catalog.list(), r#"[{"id":"../../photos","path":"/x"}]"#).unwrap();
        assert!(d.catalog.tops().unwrap().is_empty(), "only names that were made here");
    }

    #[cfg(unix)]
    #[test]
    fn only_this_person_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let d = desk();
        d.check();
        let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
        let r = d.record("a", "1.png");
        assert_eq!((mode(&d.catalog.dir), mode(&d.catalog.home(&d.top.id)), mode(&d.catalog.list()), mode(&d.catalog.shelf(&d.top.id, "a")), mode(&d.catalog.picture(&d.top.id, &r).unwrap())), (0o700, 0o700, 0o600, 0o600, 0o600));
    }
}
