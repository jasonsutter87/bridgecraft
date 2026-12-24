//! Naming things. Batch rename: preview first, then all or nothing. Sidecars move with their file.
use crate::entry::ext_of;
use crate::fsutil::{self, temp_beside};
use crate::meta::{by_sidecar, sidecar};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::{fs, io};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step { pub from: PathBuf, pub to: PathBuf }

/// Refuses names that would be hidden, land in another folder, or not work here.
fn check_name(name: &str) -> Result<(), String> {
    let windows_only = cfg!(windows) && (name.contains(['<', '>', '"', '|', '?', '*']) || name.ends_with([' ', '.']));
    if name.trim().is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':', '\0']) || windows_only {
        return Err(format!("\"{name}\" can't be used as a name"));
    }
    Ok(())
}

pub fn new_folder(parent: &Path, name: &str) -> Result<PathBuf, String> {
    check_name(name)?;
    let p = parent.join(name);
    fs::create_dir(&p).map_err(|e| if p.exists() { format!("\"{name}\" already exists") } else { e.to_string() })?;
    Ok(p)
}

/// Pattern tokens: `{name}` is the old name, `{n}` a counter, `{n:4}` a padded one.
/// The extension is always kept.
pub fn plan(files: &[PathBuf], pattern: &str, start: usize) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (i, from) in files.iter().enumerate() {
        let stem = from.file_stem().and_then(|s| s.to_str()).ok_or("a file name is not readable text")?;
        let mut name = expand(pattern, stem, start + i)?;
        check_name(&name)?;
        if let Some(e) = from.extension() { name = format!("{name}.{}", e.to_string_lossy()) }
        steps.push(Step { from: from.clone(), to: from.with_file_name(name) });
    }
    check(&steps)?;
    Ok(steps)
}

/// Refuses a rename that would replace something, join two files, or hand a
/// file someone else's tags.
fn check(steps: &[Step]) -> Result<(), String> {
    let moves = moves(steps);
    let leaving: HashSet<_> = moves.iter().filter(|m| m.how != How::Copy).map(|m| key(&m.from)).collect();
    let mut seen = HashSet::new();
    for m in moves.iter().filter(|m| m.how != How::Drop) {
        if !seen.insert(key(&m.to)) { return Err(format!("two files would be named {}", m.to.display())) }
        if m.to.exists() && !leaving.contains(&key(&m.to)) { return Err(format!("{} already exists", m.to.display())) }
    }
    for s in steps {
        let there = sidecar(&s.to);
        if there.exists() && !sidecar(&s.from).exists() && !leaving.contains(&key(&there)) { return Err(format!("{} already exists and would give {} its tags", there.display(), s.to.display())) }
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
fn moves(steps: &[Step]) -> Vec<Move> {
    let mut all: Vec<Move> = steps.iter().filter(|s| s.from != s.to).map(|s| Move { from: s.from.clone(), to: s.to.clone(), how: How::Move }).collect();
    let step_of: HashMap<&PathBuf, &Step> = steps.iter().map(|s| (&s.from, s)).collect();
    let mut sides = vec![];
    for dir in steps.iter().filter_map(|s| s.from.parent()).collect::<BTreeSet<_>>() {
        let mut users: Vec<_> = by_sidecar(dir).into_iter().collect();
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
        let there = if m.to.exists() && !leaving.contains(&key(&m.to)) { Some(&m.to) } else { arriving.get(&key(&m.to)) };
        let same = there.is_some_and(|t| fs::read(t).is_ok_and(|a| fs::read(&m.from).is_ok_and(|b| a == b)));
        if !same { arriving.insert(key(&m.to), m.from.clone()); return true }
        let keep = m.how == How::Move;
        m.how = How::Drop;
        keep
    });
}

/// What `apply` has done so far, to take back if a later part fails.
enum Done { Moved(PathBuf, PathBuf), Made(PathBuf) }

/// Goes through temporary names, so swaps work. Any failure puts everything back.
/// Passing the steps reversed (`to` and `from` swapped) is undo.
pub fn apply(steps: &[Step]) -> Result<(), String> {
    let mut done = vec![];
    let Err(e) = run(moves(steps), &mut done) else { return Ok(()) };
    let stuck: Vec<String> = done.iter().rev().filter_map(|d| match d {
        Done::Moved(from, to) => fs::rename(to, from).is_err().then(|| to.display().to_string()),
        Done::Made(copy) => fs::remove_file(copy).is_err().then(|| copy.display().to_string()),
    }).collect();
    Err(if stuck.is_empty() { e } else { format!("{e}; could not restore: {}", stuck.join(", ")) })
}

fn run(mut all: Vec<Move>, done: &mut Vec<Done>) -> Result<(), String> {
    let says = |p: &Path, e: io::Error| format!("{}: {e}", p.display());
    let step = |from: &Path, to: &Path, done: &mut Vec<Done>| fs::rename(from, to).map(|_| done.push(Done::Moved(from.into(), to.into())));
    // Copies first, while the sidecar they are made from is still there.
    all.sort_by_key(|m| m.how != How::Copy);
    let mut waiting = vec![];
    for m in all {
        let tmp = temp_beside(&m.from);
        if m.how == How::Copy {
            fsutil::copy_new(&m.from, &tmp).map_err(|e| says(&m.from, e))?;
            done.push(Done::Made(tmp.clone()));
        } else { step(&m.from, &tmp, done).map_err(|e| says(&m.from, e))? }
        waiting.push((tmp, m));
    }
    let (drops, waiting): (Vec<_>, Vec<_>) = waiting.into_iter().partition(|(_, m)| m.how == How::Drop);
    for (tmp, m) in &waiting {
        if m.to.exists() {
            let what = if is_sidecar(&m.to) { "already exists with other tags" } else { "already exists" };
            return Err(format!("{} {what}", m.to.display()));
        }
        step(tmp, &m.to, done).map_err(|e| says(&m.to, e))?;
    }
    // Everything worked. An identical sidecar is in place, so these aren't needed.
    for (tmp, _) in drops { let _ = fs::remove_file(tmp); }
    Ok(())
}

fn is_sidecar(p: &Path) -> bool { ext_of(p) == "xmp" }
