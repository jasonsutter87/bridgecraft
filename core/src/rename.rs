//! Naming things. Batch rename: preview first, then all or nothing. Sidecars move with their file.
mod notes;
mod order;

use crate::drives::is_drive;
use crate::entry::ext_of;
use crate::{disk as fs, files};
use crate::fsutil::{carried, is_taken, name_of};
use crate::meta::{all_in, by_sidecar_of, sidecar};
use notes::{carry_out, Notes};
pub use notes::{cut_off, put_back, CutOff, Left};
use order::Part;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step { pub from: PathBuf, pub to: PathBuf }

/// Refuses names that would be hidden, land in another folder, or not work here.
fn check_name(name: &str) -> Result<(), String> {
    let windows_only = cfg!(windows) && (name.contains(['<', '>', '"', '|', '?', '*']) || name.ends_with([' ', '.']) || is_device(name));
    if name.trim().is_empty() || name.contains(char::is_control) || name.starts_with('.') || name.contains(['/', '\\', ':', '\0']) || windows_only {
        return Err(format!("\"{name}\" can't be used as a name"));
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
    fs::create_dir(&p).map_err(|e| if is_taken(&p) { format!("\"{name}\" already exists") } else { e.to_string() })?;
    Ok(p)
}

/// Pattern tokens: `{name}` is the old name, `{n}` a counter, `{n:4}` a padded one.
/// The extension is always kept.
pub fn plan(files: &[PathBuf], pattern: &str, start: usize) -> Result<Vec<Step>, String> { plan_with(files, pattern, start, all_in) }

fn plan_with(files: &[PathBuf], pattern: &str, start: usize, read: impl FnMut(&Path) -> Vec<PathBuf>) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (i, from) in files.iter().enumerate() {
        let stem = from.file_stem().and_then(|s| s.to_str()).ok_or("a file name is not readable text")?;
        let mut name = expand(pattern, stem, start + i)?;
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
    steps.iter().find(|s| is_drive(&s.from)).map_or(Ok(()), |s| Err(format!("{} is a drive and can't be renamed here", name_of(&s.from))))
}

/// Refuses a rename that would replace something, join two files, or hand a
/// file someone else's tags.
fn check(steps: &[Step], folders: &Folders) -> Result<(), String> {
    let moves = moves(steps, folders);
    let leaving: HashSet<_> = moves.iter().filter(|m| m.how != How::Copy).map(|m| key(&m.from)).collect();
    let mut seen = HashSet::new();
    for m in moves.iter().filter(|m| m.how != How::Drop) {
        if !seen.insert(key(&m.to)) { return Err(format!("two files would be named {}", name_of(&m.to))) }
        if is_taken(&m.to) && !leaving.contains(&key(&m.to)) { return Err(format!("{} already exists", name_of(&m.to))) }
    }
    for s in steps {
        let there = sidecar(&s.to);
        if is_taken(&there) && !is_taken(&sidecar(&s.from)) && !leaving.contains(&key(&there)) { return Err(format!("{} already exists and would give {} its tags", name_of(&there), name_of(&s.to))) }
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
            return Err(format!("{} would share its tags with {}: RAW photos with the same name use one tag file", name_of(&m.to.with_extension("")), name_of(other)));
        }
    }
    Ok(())
}

/// For comparing names without case: most Mac and Windows disks ignore it.
fn key(p: &Path) -> String { p.to_string_lossy().to_lowercase() }

fn expand(pattern: &str, stem: &str, n: usize) -> Result<String, String> {
    let (mut out, mut rest) = (String::new(), pattern);
    while let Some(open) = rest.find('{') {
        out += &rest[..open];
        let close = rest[open..].find('}').ok_or("a { is missing its }")? + open;
        match &rest[open + 1..close] {
            "name" => out += stem,
            "n" => out += &n.to_string(),
            t => {
                let width = t.strip_prefix("n:").and_then(|w| w.parse::<usize>().ok()).filter(|w| *w <= 12);
                let width = width.ok_or_else(|| format!("unknown token {{{t}}}"))?;
                out += &format!("{n:0width$}");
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
struct Running { dir: PathBuf, part: Part, done: usize, notes: Option<Notes> }

impl Running {
    fn start(dir: PathBuf, part: Part) -> Result<Running, String> {
        if notes::find(&dir, &notes::ours(&dir)).is_some() { return Err("an earlier rename in this folder was cut off. Open the folder in BridgeCraft and put those names back first".into()) }
        // A single change happens or it doesn't.
        let notes = if part.ops.len() > 1 { Some(Notes::start(&dir, &part.ops).map_err(|e| format!("couldn't note the old names first: {e}"))?) } else { None };
        Ok(Running { dir, part, done: 0, notes })
    }
    /// One change on the disk. False when there is none left.
    fn step(&mut self) -> Result<bool, String> {
        let Some(op) = self.part.ops.get(self.done) else { return Ok(false) };
        carry_out(&self.dir, op).map_err(|e| {
            let to = Path::new(plain_name(&op.to));
            if e.kind() != io::ErrorKind::AlreadyExists { return format!("{}: {e}", name_of(to)) }
            format!("{} {}", name_of(to), if is_sidecar(to) { "already exists with other tags" } else { "already exists" })
        })?;
        self.done += 1;
        if let Some(n) = &mut self.notes { n.tick(true) }
        Ok(true)
    }
    fn finish(&mut self) { if let Some(n) = self.notes.take() { n.remove() } }
    fn take_back(self) -> Left { notes::take_back(&self.dir, &self.part.ops[..self.done], self.notes) }
}

/// Swaps work too. Any failure puts everything back.
/// Applying `undo` of the steps takes it back.
pub fn apply(steps: &[Step]) -> Result<(), String> {
    no_drives(steps)?;
    let mut all = vec![];
    let done = order::parts(moves(steps, &folders(steps, all_in)))?.into_iter().try_for_each(|(dir, part)| Running::start(dir, part).map(|r| all.push(r)))
        .and_then(|_| all.iter_mut().try_for_each(|r| { while r.step()? {} Ok(()) }));
    let Err(e) = done else { finish(all); return Ok(()) };
    let mut left = Left::default();
    for r in all.into_iter().rev() { left.add(r.take_back()) }
    Err([e, left.text()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("; "))
}

fn finish(mut all: Vec<Running>) {
    for r in &mut all { r.finish() }
    // An identical sidecar is in place, so these aren't needed. As long as there were notes, they were.
    for spare in all.iter().flat_map(|r| &r.part.spare) { let _ = fs::remove_file(spare); }
}

/// The name of a file as a person knows it, also while it is hidden halfway a rename.
fn plain_name(name: &str) -> &str { carried(name).unwrap_or(name) }

fn is_sidecar(p: &Path) -> bool { ext_of(p) == "xmp" }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsutil;

    type Files = BTreeMap<String, String>;
    fn there(d: &Path) -> Files { fs::read_dir(d).unwrap().map(|e| e.unwrap()).map(|e| (e.file_name().into_string().unwrap(), fs::read_to_string(e.path()).unwrap())).collect() }
    /// A folder where each file holds its own name.
    fn folder(names: &[&str]) -> (tempfile::TempDir, Files) {
        let d = tempfile::tempdir().unwrap();
        for n in names { fs::write(d.path().join(n), n).unwrap() }
        let files = there(d.path());
        (d, files)
    }
    fn steps(d: &Path, pairs: &[(&str, &str)]) -> Vec<Step> { pairs.iter().map(|(a, b)| Step { from: d.join(a), to: d.join(b) }).collect() }
    fn begin(d: &Path, steps: &[Step]) -> Running {
        let (dir, part) = order::parts(moves(steps, &folders(steps, all_in))).unwrap().pop_first().unwrap();
        assert_eq!(dir, d);
        Running::start(dir, part).unwrap()
    }

    /// Stops a rename after every part, as if the computer went off right there, before
    /// or after that part was ticked off. `also` happens in the folder meanwhile.
    fn stop_everywhere(names: &[&str], pairs: &[(&str, &str)], check: impl Fn(&Path, usize, &Files)) {
        for parts in 0.. {
            for ticked in [true, false] {
                let (d, before) = folder(names);
                let mut r = begin(d.path(), &steps(d.path(), pairs));
                if parts > r.part.ops.len() { return }
                for i in 0..parts { if ticked || i + 1 < parts { assert!(r.step().unwrap()) } else { carry_out(d.path(), &r.part.ops[i]).unwrap() } }
                drop(r);
                check(d.path(), parts, &before);
            }
        }
    }
    const SWAP: (&[&str], &[(&str, &str)]) = (&["1.png", "1.png.xmp", "2.png", "2.png.xmp", "other.png"], &[("1.png", "2.png"), ("2.png", "1.png")]);
    const CHAIN: (&[&str], &[(&str, &str)]) = (&["1.cr3", "1.xmp", "2.cr3", "2.xmp", "3.cr3", "3.xmp"], &[("1.cr3", "2.cr3"), ("2.cr3", "3.cr3"), ("3.cr3", "4.cr3")]);
    /// Two photos that share a sidecar and part ways, one of them to the name of a third.
    const PARTING: (&[&str], &[(&str, &str)]) = (&["1.cr3", "1.dng", "1.xmp", "2.dng", "2.xmp"], &[("1.dng", "2.dng"), ("2.dng", "3.dng")]);
    const TWO_CIRCLES: (&[&str], &[(&str, &str)]) = (&["a.png", "b.png", "c.png", "d.png"], &[("a.png", "b.png"), ("b.png", "a.png"), ("c.png", "d.png"), ("d.png", "c.png")]);

    #[test]
    fn a_rename_that_stops_anywhere_can_be_put_back() {
        for (names, pairs) in [SWAP, CHAIN, PARTING, TWO_CIRCLES, (&["a.png", "b.png"], &[("a.png", "A.png"), ("b.png", "x.png")])] {
            stop_everywhere(names, pairs, |d, parts, before| {
                let found = cut_off(d, &notes::ours(d));
                assert!(found.is_some() || parts == 0 || there(d) == *before, "{pairs:?} after {parts}");
                assert_eq!(put_back(d).text(), "");
                assert_eq!(there(d), *before, "{pairs:?} after {parts}");
                assert_eq!(cut_off(d, &notes::ours(d)), None);
            });
        }
    }

    #[test]
    fn a_stop_while_putting_back_is_no_harm_either() {
        for (names, pairs) in [SWAP, CHAIN, TWO_CIRCLES] {
            for back in 0.. {
                let (d, before) = folder(names);
                let mut r = begin(d.path(), &steps(d.path(), pairs));
                while r.step().unwrap() {}
                let Some(still) = r.done.checked_sub(back) else { break };
                for op in r.part.ops[still..].iter().rev() {
                    r.notes.as_mut().unwrap().tick(false);
                    fs::rename(d.path().join(&op.to), d.path().join(&op.from)).unwrap();
                }
                drop(r);
                put_back(d.path());
                assert_eq!(there(d.path()), before, "{pairs:?} after {back} were back");
            }
        }
    }

    #[test]
    fn putting_names_back_replaces_nothing() {
        for (names, pairs) in [SWAP, CHAIN] {
            stop_everywhere(names, pairs, |d, _, before| {
                // Another program saved a file under each name that was free.
                let new: Vec<&str> = names.iter().copied().filter(|n| !is_taken(&d.join(n))).collect();
                for n in &new { fs::write(d.join(n), "new").unwrap() }
                put_back(d);
                let after = there(d);
                assert!(after.keys().all(|n| !fsutil::is_temporary(n)), "{after:?}");
                for n in new { assert_eq!(after[n], "new") }
                let contents = |f: &Files| f.values().filter(|c| *c != "new").cloned().collect::<BTreeSet<_>>();
                assert_eq!(contents(&after), contents(before), "every file is there");
            });
        }
    }

    #[test]
    fn nothing_else_is_renamed_until_the_names_are_back() {
        let (d, before) = folder(SWAP.0);
        let mut r = begin(d.path(), &steps(d.path(), SWAP.1));
        r.step().unwrap();
        // Still going on: nobody else may touch it.
        assert!(notes::find(d.path(), &notes::ours(d.path())).is_none());
        drop(r);
        assert!(apply(&steps(d.path(), &[("other.png", "x.png")])).unwrap_err().contains("cut off"));
        put_back(d.path());
        apply(&steps(d.path(), &[("other.png", "x.png")])).unwrap();
        assert_eq!(there(d.path()).len(), before.len());
    }

    #[test]
    fn without_notes_a_file_still_carries_its_name() {
        let long = format!("{}.jpg", "é".repeat(120));
        let (d, before) = folder(&["1.jpg", &long]);
        for n in ["1.jpg", &long] { let p = d.path().join(n); fs::rename(&p, fsutil::temp_carrying(&p)).unwrap() }
        let found = cut_off(d.path(), &notes::ours(d.path())).unwrap();
        assert_eq!(found.names.len(), 2);
        put_back(d.path());
        let after = there(d.path());
        assert_eq!(after["1.jpg"], "1.jpg");
        assert!(after.len() == before.len() && after.iter().any(|(n, c)| *c == long && n.starts_with('é') && n.ends_with(".jpg")), "a very long name is shortened");
    }

    #[test]
    fn notes_that_make_no_sense_are_left_alone() {
        let op = |copy: bool, from: &str, to: &str| format!("{{\"copy\":{copy},\"from\":\"{from}\",\"to\":\"{to}\"}}");
        let hidden = ".bridgecraft-1-1.b.jpg.tmp";
        for text in ["".into(), "[".into(), "[]".into(), "nonsense\n+++".into(), format!("[{}]\n+", op(false, "../b.jpg", "b.jpg")), format!("[{}]\n+", op(false, "b.exe", "b.jpg")),
            format!("[{}]\n+", op(false, "", "b.jpg")), format!("[{}]\n+", op(true, "a.jpg", "b.jpg")), format!("[{}]\n+", op(false, hidden, "b.jpg"))] {
            let (d, _) = folder(&["b.jpg"]);
            fs::write(d.path().join(".bridgecraft-1-1.names"), &text).unwrap();
            let before = there(d.path());
            assert_eq!(cut_off(d.path(), &notes::ours(d.path())), None, "{text}");
            assert!(put_back(d.path()).text().is_empty() && there(d.path()) == before, "{text}");
        }
    }

    #[test]
    fn a_plan_reads_each_folder_once() {
        let names: Vec<String> = (0..40).flat_map(|n| [format!("{n}.cr3"), format!("{n}.xmp")]).collect();
        let (d, _) = folder(&names.iter().map(|n| &**n).collect::<Vec<_>>());
        let files: Vec<PathBuf> = (0..40).map(|n| d.path().join(format!("{n}.cr3"))).collect();
        let mut read = vec![];
        let steps = plan_with(&files, "new {n}", 1, |d| { read.push(d.to_path_buf()); all_in(d) }).unwrap();
        assert_eq!((steps.len(), read), (40, vec![d.path().into()]));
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
        let (d, _) = folder(CHAIN.0);
        let ops = begin(d.path(), &steps(d.path(), CHAIN.1)).part.ops;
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
