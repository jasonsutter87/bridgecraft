//! Naming things. Batch rename: preview first, then all or nothing. Sidecars move with their file.
mod back;
mod hidden;
mod notes;
mod order;
mod plan_back;
mod seen;

use crate::words::{t, tn};
use crate::tr;
use crate::drives::is_drive;
use crate::entry::ext_of;
use crate::{disk as fs, files};
use crate::fsutil::{is_taken, is_temporary, name_of};
use crate::meta::{all_in, by_sidecar_of, sidecar};
pub use back::{cut_off, in_the_way, keep, put_back, CutOff};
pub use hidden::QUIET;
use notes::{Look, Noted, Notes, Page};
use order::Part;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step { pub from: PathBuf, pub to: PathBuf }

/// Refuses names that would be hidden, land in another folder, or not work here.
fn check_name(name: &str) -> Result<(), String> {
    let windows_only = cfg!(windows) && (name.contains(['<', '>', '"', '|', '?', '*']) || name.ends_with([' ', '.']) || is_device(name));
    if name.trim().is_empty() || name.contains(char::is_control) || name.starts_with('.') || name.contains(['/', '\\', ':', '\0']) || windows_only {
        return Err(tr!("\"{name}\" can't be used as a name", name));
    }
    Ok(())
}

/// Names Windows keeps for devices, with or without something after a dot.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    let numbered = |s: &str| ["COM", "LPT"].iter().any(|d| s.strip_prefix(d).is_some_and(|n| n.chars().count() == 1 && n.contains(|c: char| c.is_ascii_digit() || "¹²³".contains(c))));
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered(&stem)
}

pub fn new_folder(parent: &Path, name: &str) -> Result<PathBuf, String> {
    check_name(name)?;
    let p = parent.join(name);
    fs::create_dir(&p).map_err(|e| if is_taken(&p) { tr!("\"{name}\" already exists", name) } else { e.to_string() })?;
    Ok(p)
}

/// Pattern tokens: `{name}` is the old name, `{n}` a counter, `{n:4}` a padded one.
/// Also `{seq}`/`{seq:4}` (same as `{n}`), `{folder}` the folder the file is in, `{ext}` its
/// extension, `{num}` the number at the end of its name, `{date}`/`{date:%Y%m%d}` its capture
/// time, and `{camera}` `{lens}` `{iso}` `{rating}` `{title}` `{creator}` from its metadata.
/// A blank pattern keeps the original names. The extension is always kept.
pub fn plan(files: &[PathBuf], pattern: &str, start: usize) -> Result<Vec<Step>, String> { plan_with(files, pattern, start, all_in) }

/// What one file brings to the pattern: its place, and what it says about itself.
pub struct Context {
    pub folder: String,
    pub ext: String,
    pub num: String,
    pub taken: Option<String>,
    pub camera: String,
    pub lens: String,
    pub iso: String,
    pub title: String,
    pub creator: String,
    pub rating: i8,
}

impl Context {
    /// The place is cheap and always read; metadata only when the pattern asks for it.
    fn of(from: &Path, meta: bool) -> Context {
        let mut c = Context {
            folder: from.parent().and_then(|p| p.file_name()).map_or(String::new(), |n| n.to_string_lossy().into_owned()),
            ext: from.extension().map_or(String::new(), |e| e.to_string_lossy().into_owned()),
            num: from.file_stem().and_then(|s| s.to_str()).map_or(String::new(), |stem| {
                stem.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<String>().chars().rev().collect()
            }),
            taken: None, camera: String::new(), lens: String::new(), iso: String::new(),
            title: String::new(), creator: String::new(), rating: 0,
        };
        if meta {
            let f = crate::facts::read(from);
            c.taken = f.taken;
            c.camera = crate::facts::named(&f.camera, "Camera").map_or(String::new(), str::to_owned);
            c.lens = crate::facts::named(&f.camera, "Lens").map_or(String::new(), str::to_owned);
            c.iso = crate::facts::named(&f.camera, "ISO").map_or(String::new(), str::to_owned);
            c.title = crate::facts::named(&f.credits, "Title").map_or(String::new(), str::to_owned);
            c.creator = crate::facts::named(&f.credits, "Creator").map_or(String::new(), str::to_owned);
            c.rating = crate::meta::read(from).map_or(0, |tags| tags.rating);
        }
        c
    }
}

/// XMP dates arrive as runs of digits: year month day [hour minute second].
fn date_parts(s: &str) -> Option<[usize; 6]> {
    let runs: Vec<usize> = s.split(|c: char| !c.is_ascii_digit()).filter_map(|r| r.parse().ok()).collect();
    if runs.len() < 3 { return None }
    let mut p = [0usize; 6];
    for (slot, v) in p.iter_mut().zip(runs.iter().take(6)) { *slot = *v }
    Some(p)
}

fn date_fmt(parts: &[usize; 6], fmt: &str) -> String {
    let mut out = String::new();
    let mut rest = fmt;
    while let Some(pct) = rest.find('%') {
        out += &rest[..pct];
        let rep = match rest[pct + 1..].chars().next() {
            Some('Y') => Some(format!("{:04}", parts[0])),
            Some('y') => Some(format!("{:02}", parts[0] % 100)),
            Some('m') => Some(format!("{:02}", parts[1])),
            Some('d') => Some(format!("{:02}", parts[2])),
            Some('H') => Some(format!("{:02}", parts[3])),
            Some('M') => Some(format!("{:02}", parts[4])),
            Some('S') => Some(format!("{:02}", parts[5])),
            _ => None,
        };
        match rep {
            Some(s) => { out += &s; rest = &rest[pct + 2..]; }
            None => { out += "%"; rest = &rest[pct + 1..]; }
        }
    }
    out + rest
}

fn plan_with(files: &[PathBuf], pattern: &str, start: usize, read: impl FnMut(&Path) -> Vec<PathBuf>) -> Result<Vec<Step>, String> {
    let meta = pattern.contains("{date") || pattern.contains("{camera}") || pattern.contains("{lens}")
        || pattern.contains("{iso}") || pattern.contains("{rating}") || pattern.contains("{title}") || pattern.contains("{creator}");
    let mut steps = Vec::new();
    for (i, from) in files.iter().enumerate() {
        let stem = from.file_stem().and_then(|s| s.to_str()).ok_or(t("a file name is not readable text"))?;
        let mut name = if pattern.trim().is_empty() { stem.to_string() } else { expand(pattern, stem, start + i, &Context::of(from, meta))? };
        check_name(&name)?;
        if let Some(e) = from.extension() { name = format!("{name}.{}", e.to_string_lossy()) }
        steps.push(Step { from: from.clone(), to: from.with_file_name(name) });
    }
    no_drives(&steps)?;
    check(&steps, &folders(&steps, read))?;
    Ok(steps)
}

/// Everything in each folder of a rename. Each is read once.
type Folders = BTreeMap<PathBuf, Vec<PathBuf>>;
fn folders(steps: &[Step], mut read: impl FnMut(&Path) -> Vec<PathBuf>) -> Folders {
    steps.iter().filter_map(|s| s.from.parent()).collect::<BTreeSet<_>>().into_iter().map(|d| (d.into(), read(d))).collect()
}

fn no_drives(steps: &[Step]) -> Result<(), String> {
    steps.iter().find(|s| is_drive(&s.from)).map_or(Ok(()), |s| Err(tr!("{name} is a drive and can't be renamed here", name = name_of(&s.from))))
}

/// Refuses a rename that would replace something, join two files, or hand a
/// file someone else's tags.
fn check(steps: &[Step], folders: &Folders) -> Result<(), String> {
    let moves = moves(steps, folders);
    let leaving: HashSet<_> = moves.iter().filter(|m| m.how != How::Copy).map(|m| key(&m.from)).collect();
    let mut seen = HashSet::new();
    for m in moves.iter().filter(|m| m.how != How::Drop) {
        if !seen.insert(key(&m.to)) { return Err(tr!("two files would be named {name}", name = name_of(&m.to))) }
        if is_taken(&m.to) && !leaving.contains(&key(&m.to)) { return Err(tr!("{name} already exists", name = name_of(&m.to))) }
    }
    for s in steps {
        let there = sidecar(&s.to);
        if is_taken(&there) && !is_taken(&sidecar(&s.from)) && !leaving.contains(&key(&there)) { return Err(tr!("{other} already exists and would give {name} its tags", other = name_of(&there), name = name_of(&s.to))) }
    }
    check_sharing(steps, &moves, folders)
}

/// RAW photos with one name share a sidecar. A rename may keep such a group
/// together, but must not give a photo's tags to one that didn't have them.
fn check_sharing(steps: &[Step], moves: &[Move], folders: &Folders) -> Result<(), String> {
    let side_key = |p: &Path| key(&sidecar(p));
    let going: HashSet<&PathBuf> = steps.iter().map(|s| &s.from).collect();
    // Which files will use each sidecar: those that stay, and those that get a new name.
    let mut users: HashMap<String, Vec<&PathBuf>> = HashMap::new();
    for p in folders.values().flatten().filter(|p| !going.contains(p) && !is_sidecar(p)) { users.entry(side_key(p)).or_default().push(p) }
    for s in steps { users.entry(side_key(&s.to)).or_default().push(&s.from) }
    for m in moves.iter().filter(|m| m.how != How::Drop && is_sidecar(&m.to)) {
        if let Some(other) = users.get(&key(&m.to)).into_iter().flatten().find(|p| side_key(p) != key(&m.from)) {
            return Err(tr!("{name} would share its tags with {other}: RAW photos with the same name use one tag file", name = name_of(&m.to.with_extension("")), other = name_of(other)));
        }
    }
    Ok(())
}

/// For comparing names without case: most Mac and Windows disks ignore it.
fn key(p: &Path) -> String { p.to_string_lossy().to_lowercase() }

fn expand(pattern: &str, stem: &str, n: usize, c: &Context) -> Result<String, String> {
    let (mut out, mut rest) = (String::new(), pattern);
    while let Some(open) = rest.find('{') {
        out += &rest[..open];
        let close = rest[open..].find('}').ok_or(t("an opening brace has no closing one"))? + open;
        let token = &rest[open + 1..close];
        let taken = c.taken.as_deref().unwrap_or("");
        match token {
            "name" => out += stem,
            "n" | "seq" => out += &n.to_string(),
            "folder" | "folders" => out += &c.folder,
            "ext" => out += &c.ext,
            "num" => out += &c.num,
            "camera" => out += &c.camera,
            "lens" => out += &c.lens,
            "iso" => out += &c.iso,
            "title" => out += &c.title,
            "creator" => out += &c.creator,
            "rating" => out += &c.rating.to_string(),
            "date" => out += &date_parts(taken).map_or(String::new(), |p| format!("{:04}{:02}{:02}", p[0], p[1], p[2])),
            token => {
                if let Some(fmt) = token.strip_prefix("date:") {
                    out += &date_parts(taken).map_or(String::new(), |p| date_fmt(&p, fmt));
                } else {
                    let width = token.strip_prefix("n:").or_else(|| token.strip_prefix("seq:")).and_then(|w| w.parse::<usize>().ok()).filter(|w| *w <= 12);
                    let width = width.ok_or_else(|| tr!("unknown token {token}", token = format_args!("{{{token}}}")))?;
                    out += &format!("{n:0width$}");
                }
            }
        }
        rest = &rest[close + 1..];
    }
    Ok(out + rest)
}

pub fn undo(steps: &[Step]) -> Vec<Step> { steps.iter().map(|s| Step { from: s.to.clone(), to: s.from.clone() }).collect() }

#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    Move,
    /// A sidecar that other files still need where it is.
    Copy,
    /// A sidecar that is the same as the one already at its new name.
    Drop,
}

#[derive(Debug)]
struct Move { from: PathBuf, to: PathBuf, how: How }

/// Everything a rename does on disk: the files, then the sidecars that go along.
fn moves(steps: &[Step], folders: &Folders) -> Vec<Move> {
    let mut all: Vec<Move> = steps.iter().filter(|s| s.from != s.to).map(|s| Move { from: s.from.clone(), to: s.to.clone(), how: How::Move }).collect();
    let step_of: HashMap<&PathBuf, &Step> = steps.iter().map(|s| (&s.from, s)).collect();
    let mut sides = vec![];
    for all in folders.values() {
        let mut users: Vec<_> = by_sidecar_of(all).into_iter().collect();
        users.sort();
        for (side, files) in users {
            let going: Vec<&Step> = files.iter().filter_map(|f| step_of.get(f).copied()).collect();
            let targets: BTreeSet<PathBuf> = going.iter().map(|s| sidecar(&s.to)).collect();
            // Photos that shared it may part ways: then each new name gets one.
            let mut stays = going.len() < files.len() || targets.contains(&side);
            for to in targets.into_iter().filter(|t| *t != side) {
                sides.push(Move { from: side.clone(), to, how: if stays { How::Copy } else { How::Move } });
                stays = true;
            }
        }
    }
    drop_doubles(&all, &mut sides);
    all.extend(sides);
    all
}

/// Photos that got a sidecar each may come together again, as undo does. If
/// their sidecars are still the same, one is enough.
fn drop_doubles(files: &[Move], sides: &mut Vec<Move>) {
    let leaving: HashSet<_> = files.iter().chain(sides.iter().filter(|m| m.how == How::Move)).map(|m| key(&m.from)).collect();
    let mut arriving: HashMap<String, PathBuf> = HashMap::new();
    sides.retain_mut(|m| {
        let there = if is_taken(&m.to) && !leaving.contains(&key(&m.to)) { Some(&m.to) } else { arriving.get(&key(&m.to)) };
        let same = there.is_some_and(|t| files::read(t, files::LARGEST).is_ok_and(|a| files::read(&m.from, files::LARGEST).is_ok_and(|b| a == b)));
        if !same { arriving.insert(key(&m.to), m.from.clone()); return true }
        let keep = m.how == How::Move;
        m.how = How::Drop;
        keep
    });
}

/// A rename under way in one folder.
struct Running { dir: PathBuf, page: Page, notes: Notes }

impl Running {
    fn start(dir: PathBuf, part: Part, home: &Path) -> Result<Running, String> {
        let made: HashSet<&String> = part.ops.iter().map(|op| &op.to).collect();
        // Only what is there before the rename. A temporary name is made on the way.
        let is_there = |name: &&String| !made.contains(name) || !is_temporary(name);
        let mut seen = HashSet::new();
        let files = part.ops.iter().map(|op| &op.from).filter(is_there).filter(|name| seen.insert(*name)).map(|name| {
            let look = Look::at(&dir.join(name)).ok_or_else(|| tr!("{name} isn't there any more", name))?;
            Ok(Noted { was: name.clone(), now: name.clone(), look: Some(look), copy: false })
        }).collect::<Result<_, String>>()?;
        let page = Page { files, ops: part.ops, spare: part.spare, back: false };
        let notes = back::begin(home, &dir, &page)?;
        Ok(Running { dir, page, notes })
    }
    fn go(&mut self) -> Result<(), String> {
        let (page, done) = back::carry_out(&self.dir, self.page.clone(), &mut self.notes);
        self.page = page;
        done
    }
    /// The same way back as for a rename that was cut off, once everything was done.
    fn undo(&mut self) {
        let files = seen::after(&self.page, self.page.ops.len());
        if let Some(p) = back::way_back(&self.dir, files, &HashSet::new(), &mut self.notes) { self.page = p; let _ = self.go(); }
    }
}

fn parts(steps: &[Step]) -> Result<BTreeMap<PathBuf, Part>, String> { order::parts(moves(steps, &folders(steps, all_in))) }

/// Swaps work too. If the disk refuses something, the names go back as far as they can.
/// Applying `undo` of the steps takes it back. `home` is BridgeCraft's own folder.
pub fn apply(steps: &[Step], home: &Path) -> Result<(), String> {
    let mut all = vec![];
    let ready = no_drives(steps).and_then(|_| parts(steps)).and_then(|p| p.into_iter().try_for_each(|(dir, part)| Running::start(dir, part, home).map(|r| all.push(r))));
    let old: Vec<(PathBuf, Vec<Noted>)> = all.iter().map(|r| (r.dir.clone(), r.page.files.clone())).collect();
    let mut gone = 0;
    let done = ready.and_then(|_| all.iter_mut().try_for_each(|r| { r.go()?; gone += 1; Ok(()) }));
    if done.is_err() { for r in all[..gone].iter_mut().rev() { r.undo() } }
    for r in all { back::settle(&r.dir, &r.page, r.notes, home); }
    done.map_err(|e| refused(&e, &old))
}

/// Why a rename was refused, and what is true about the names now, as far as it can be seen.
fn refused(why: &str, old: &[(PathBuf, Vec<Noted>)]) -> String {
    match old.iter().map(|(d, f)| seen::misnamed(d, f)).sum::<Option<usize>>() {
        Some(0) => tr!("Nothing was renamed: {why}", why),
        Some(n) => tr!("The rename stopped halfway: {why}. {files}. Open this folder again to see what can be put back", why, files = tn("{n} file has another name than before", "{n} files have another name than before", n)),
        None => tr!("The rename stopped halfway: {why}. Some files may have a new name. Once the folder can be opened again, BridgeCraft offers to put the old names back", why),
    }
}

/// Leaves a rename as it is when the program ends after this many parts. For the tests of other crates.
#[doc(hidden)]
pub fn stop_after(done: usize, steps: &[Step], home: &Path) -> Result<(), String> {
    parts(steps)?.into_iter().map(|(dir, part)| Running::start(dir, part, home)).collect::<Result<Vec<_>, _>>()?.iter().try_for_each(|r| r.page.ops.iter().take(done).try_for_each(|op| back::one(&r.dir, op)))
}

fn is_sidecar(p: &Path) -> bool { ext_of(p) == "xmp" }

#[cfg(test)]
mod tests;

#[cfg(test)]
mod plans {
    use super::tests::{Place, CHAIN};
    use super::*;
    use crate::fsutil;

    #[test]
    fn tokens_come_from_the_place_and_the_name() {
        let names = ["IMG_0042.NEF", "IMG_0043.NEF"];
        let p = Place::new(&names);
        let files: Vec<PathBuf> = names.iter().map(|n| p.dir().join(n)).collect();
        let folder = p.dir().file_name().unwrap().to_string_lossy().into_owned();
        let steps = plan(&files, "{folder}_{num}_{name}_{ext}", 1).unwrap();
        assert_eq!(steps[0].to.file_name().unwrap().to_string_lossy(), format!("{folder}_0042_IMG_0042_NEF.NEF"));
        assert_eq!(steps[1].to.file_name().unwrap().to_string_lossy(), format!("{folder}_0043_IMG_0043_NEF.NEF"));
        // A blank pattern keeps the original names.
        let steps = plan(&files, "", 1).unwrap();
        assert_eq!(steps[0].to, steps[0].from);
        // {seq} is {n}, and {seq:3} is {n:3}.
        let steps = plan(&files, "{seq:3}_{seq}", 1).unwrap();
        assert_eq!(steps[0].to.file_name().unwrap().to_string_lossy(), "001_1.NEF");
        // Metadata the file does not have comes out empty, not an error.
        let steps = plan(&files, "{num}_{camera}{iso}{rating}", 1).unwrap();
        assert_eq!(steps[0].to.file_name().unwrap().to_string_lossy(), "0042_0.NEF");
    }

    #[test]
    fn dates_come_in_two_shapes() {
        let c = Context { taken: Some("2026:12:28 09:05:07".into()), ..Context::of(Path::new("a/b.NEF"), false) };
        assert_eq!(expand("{date}", "a", 1, &c).unwrap(), "20261228");
        assert_eq!(expand("{date:%y%m%d_%H%M%S}", "a", 1, &c).unwrap(), "261228_090507");
        let none = Context::of(Path::new("a/b.NEF"), false);
        assert_eq!(expand("{date}", "a", 1, &none).unwrap(), "");
    }

    #[test]
    fn a_plan_reads_each_folder_once() {
        let names: Vec<String> = (0..40).flat_map(|n| [format!("{n}.cr3"), format!("{n}.xmp")]).collect();
        let p = Place::new(&names.iter().map(|n| &**n).collect::<Vec<_>>());
        let files: Vec<PathBuf> = (0..40).map(|n| p.dir().join(format!("{n}.cr3"))).collect();
        let mut read = vec![];
        let steps = plan_with(&files, "new {n}", 1, |d| { read.push(d.to_path_buf()); all_in(d) }).unwrap();
        assert_eq!((steps.len(), read), (40, vec![p.dir()]));
    }

    #[test]
    fn only_a_circle_needs_a_temporary_name() {
        let temporary = |pairs: &[(&str, &str)]| {
            let parts = order::parts(pairs.iter().map(|(a, b)| Move { from: a.into(), to: b.into(), how: How::Move }).collect()).unwrap();
            parts.into_values().flat_map(|p| p.ops).filter(|op| fsutil::is_temporary(&op.to)).count()
        };
        assert_eq!(temporary(&[("a", "x"), ("b", "y")]), 0);
        assert_eq!(temporary(&[("a", "b"), ("b", "c"), ("c", "d")]), 0);
        assert_eq!(temporary(&[("a", "b"), ("b", "c"), ("c", "a"), ("d", "a2")]), 1);
        assert_eq!(temporary(&[("a", "A")]), 1, "some disks see one name");
    }

    #[test]
    fn a_file_and_its_sidecar_move_one_after_the_other() {
        let ops = Place::new(CHAIN.0).begin(CHAIN.1).page.ops;
        assert_eq!(ops.iter().map(|o| (o.from.as_str(), o.to.as_str())).collect::<Vec<_>>(),
            [("3.cr3", "4.cr3"), ("3.xmp", "4.xmp"), ("2.cr3", "3.cr3"), ("2.xmp", "3.xmp"), ("1.cr3", "2.cr3"), ("1.xmp", "2.xmp")]);
    }

    #[test]
    fn names_that_mean_something_else_are_refused() {
        for no in ["con", "NUL.jpg", "com1", "LPT9.x.y", "Aux .txt"] { assert!(is_device(no), "{no}") }
        for yes in ["console", "com", "com10", "nullify.jpg", "x.con"] { assert!(!is_device(yes), "{yes}") }
        for no in ["", " ", ".x", "a/b", "a\\b", "a:b", "a\nb", "a\0"] { assert!(check_name(no).is_err(), "{no:?}") }
    }
}
