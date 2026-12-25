//! What was previewed, kept until it is done. A plan works once, for a short
//! while, and only if every file is still as it was when the plan was made.
use bridgecraft_core::rename::Step;
use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const LASTS: Duration = Duration::from_secs(10 * 60);
const MOST: usize = 20;
pub const CHANGED: &str = "files changed since the preview, so nothing was done. Make a new one";

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Rename { files: Vec<PathBuf>, pattern: String, start: usize, steps: Vec<Step> },
    /// Each file and the sidecar that goes along with it.
    Trash(Vec<(PathBuf, Option<PathBuf>)>),
}

impl What {
    fn paths(&self) -> Vec<PathBuf> {
        use bridgecraft_core::meta::sidecar;
        match self {
            What::Rename { steps, .. } => steps.iter().flat_map(|s| [s.from.clone(), sidecar(&s.from), s.to.clone(), sidecar(&s.to)]).collect(),
            What::Trash(files) => files.iter().flat_map(|(f, side)| [Some(f.clone()), side.clone()]).flatten().collect(),
        }
    }
}

/// Enough to notice that a file was changed or swapped for another.
#[derive(Debug, PartialEq)]
struct Look { size: u64, modified: Option<SystemTime>, created: Option<SystemTime>, id: u64, is_link: bool }

fn look(p: &Path) -> Option<Look> {
    let m = fs::symlink_metadata(p).ok()?;
    #[cfg(unix)]
    let id = std::os::unix::fs::MetadataExt::ino(&m);
    #[cfg(not(unix))]
    let id = 0;
    Some(Look { size: m.len(), modified: m.modified().ok(), created: m.created().ok(), id, is_link: m.is_symlink() })
}

struct Plan { id: String, made: Instant, what: What, looks: Vec<(PathBuf, Option<Look>)> }

#[derive(Default)]
pub struct Plans(Vec<Plan>);

impl Plans {
    /// Keeps a plan and returns the word that carries it out.
    pub fn keep(&mut self, what: What) -> String {
        let id = format!("{:016x}{:016x}", RandomState::new().hash_one(0), RandomState::new().hash_one(1));
        if self.0.len() >= MOST { self.0.remove(0); }
        let looks = what.paths().into_iter().map(|p| { let l = look(&p); (p, l) }).collect();
        self.0.push(Plan { id: id.clone(), made: Instant::now(), what, looks });
        id
    }

    pub fn get(&self, id: &str) -> Option<&What> { self.0.iter().find(|p| p.id == id).map(|p| &p.what) }

    /// Gives up a plan, whether or not it then turns out to be usable.
    pub fn take(&mut self, id: &str) -> Result<What, String> { self.take_at(id, Instant::now()) }

    fn take_at(&mut self, id: &str, now: Instant) -> Result<What, String> {
        let i = self.0.iter().position(|p| p.id == id).ok_or("no such plan. Each works once: make a new preview")?;
        let p = self.0.remove(i);
        if now.duration_since(p.made) > LASTS { return Err("this plan is too old. Make a new preview".into()) }
        if p.looks.iter().any(|(path, was)| look(path) != *was) { return Err(CHANGED.into()) }
        Ok(p.what)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_plan_works_once_soon_and_on_the_same_files() {
        let d = tempfile::tempdir().unwrap();
        let (a, side) = (d.path().join("a.psd"), d.path().join("a.psd.xmp"));
        for p in [&a, &side] { fs::write(p, "one").unwrap() }
        let what = What::Trash(vec![(a.clone(), Some(side.clone()))]);
        let mut plans = Plans::default();
        let id = plans.keep(what.clone());
        assert_eq!(plans.take(&id), Ok(what.clone()));
        assert!(plans.take(&id).is_err(), "only once");
        let id = plans.keep(what.clone());
        assert!(plans.take_at(&id, Instant::now() + LASTS + Duration::from_secs(1)).unwrap_err().contains("too old"));
        for change in [&a, &side] {
            let id = plans.keep(what.clone());
            fs::write(change, "another").unwrap();
            assert!(plans.take(&id).unwrap_err().contains("changed"));
            assert!(plans.take(&id).is_err(), "a failed try uses it up");
        }
        let first = plans.keep(what.clone());
        let ids: Vec<_> = (0..MOST).map(|_| plans.keep(what.clone())).collect();
        assert!(plans.take(&first).is_err() && plans.take(&ids[0]).is_ok(), "old ones make room");
    }
}
