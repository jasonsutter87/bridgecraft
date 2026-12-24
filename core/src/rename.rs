//! Naming things. Batch rename: preview first, then all or nothing. Sidecars move with their file.
use crate::{fsutil::temp_beside, meta::sidecar};
use std::collections::HashSet;
use std::fs;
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
    // Compare without case: most Mac and Windows disks ignore it.
    let key = |p: &PathBuf| p.to_string_lossy().to_lowercase();
    let sources: HashSet<_> = moves(&steps).iter().map(|s| key(&s.from)).collect();
    let mut seen = HashSet::new();
    for s in moves(&steps) {
        if !seen.insert(key(&s.to)) { return Err(format!("two files would be named {}", s.to.display())) }
        if s.to.exists() && !sources.contains(&key(&s.to)) { return Err(format!("{} already exists", s.to.display())) }
    }
    Ok(steps)
}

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

fn moves(steps: &[Step]) -> Vec<Step> {
    let mut all = Vec::new();
    let mut taken = HashSet::new();
    for s in steps {
        all.push(s.clone());
        let side = sidecar(&s.from);
        if side.exists() && taken.insert(side.clone()) { all.push(Step { from: side, to: sidecar(&s.to) }) }
    }
    all.retain(|s| s.from != s.to);
    all
}

/// Goes through temporary names, so swaps work. Any failure puts everything back.
/// Passing the steps reversed (`to` and `from` swapped) is undo.
pub fn apply(steps: &[Step]) -> Result<(), String> {
    let all: Vec<(Step, PathBuf)> = moves(steps).into_iter().map(|s| { let t = temp_beside(&s.from); (s, t) }).collect();
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    let result = (|| {
        for (s, t) in &all {
            fs::rename(&s.from, t).map_err(|e| format!("{}: {e}", s.from.display()))?;
            done.push((s.from.clone(), t.clone()));
        }
        for (s, t) in &all {
            if s.to.exists() { return Err(format!("{} already exists", s.to.display())) }
            fs::rename(t, &s.to).map_err(|e| format!("{}: {e}", s.to.display()))?;
            done.push((t.clone(), s.to.clone()));
        }
        Ok(())
    })();
    if let Err(e) = result {
        let stuck: Vec<String> = done.iter().rev().filter(|(a, b)| fs::rename(b, a).is_err()).map(|(_, b)| b.display().to_string()).collect();
        return Err(if stuck.is_empty() { e } else { format!("{e}; could not restore: {}", stuck.join(", ")) });
    }
    Ok(())
}
