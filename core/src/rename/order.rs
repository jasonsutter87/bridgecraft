//! Puts the parts of a rename in an order that needs almost no temporary names: each
//! file waits until the one that has its new name is gone. In a row of files that each
//! take the next one's name, that starts at the end. Only a true circle, such as a
//! swap, needs one file to step aside.
use crate::words::t;
use super::{key, How, Move};
use crate::fsutil::temp_carrying;
use crate::meta::sidecar;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// One change on the disk, to names in one folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Op { pub copy: bool, pub from: String, pub to: String }

/// What a rename does in one folder.
#[derive(Debug, Default)]
pub(super) struct Part { pub ops: Vec<Op>, /** To delete once everything worked. */ pub spare: Vec<String> }

/// A file on its way, or a copy that was made to go there.
struct Leg { from: PathBuf, to: PathBuf, is_side: bool }

/// The changes in each folder, in order.
pub(super) fn parts(moves: Vec<Move>) -> Result<BTreeMap<PathBuf, Part>, String> {
    let mut folders: BTreeMap<PathBuf, Vec<Move>> = BTreeMap::new();
    for m in moves { folders.entry(m.from.parent().unwrap_or(Path::new("")).into()).or_default().push(m) }
    folders.into_iter().map(|(dir, moves)| Ok((dir, part(moves)?))).collect()
}

fn part(moves: Vec<Move>) -> Result<Part, String> {
    let (mut part, mut legs) = (Part::default(), vec![]);
    for m in moves {
        let is_side = super::is_sidecar(&m.from);
        match m.how {
            How::Move => legs.push(Leg { from: m.from, to: m.to, is_side }),
            // Copies first, while what they are made from is still there.
            How::Copy => { let made = temp_carrying(&m.from); part.ops.push(op(true, &m.from, &made)?); legs.push(Leg { from: made, to: m.to, is_side }) }
            How::Drop => { let away = temp_carrying(&m.from); part.spare.push(name(&away)?); legs.push(Leg { from: m.from, to: away, is_side }) }
        }
    }
    for (from, to) in Walk::new(&legs).all() { part.ops.push(op(false, &from, &to)?) }
    Ok(part)
}

fn name(p: &Path) -> Result<String, String> { p.file_name().and_then(|n| n.to_str()).map(str::to_owned).ok_or_else(|| t("a file name is not readable text").into()) }
fn op(copy: bool, from: &Path, to: &Path) -> Result<Op, String> {
    Ok(Op { copy, from: name(from)?, to: name(to)? })
}

struct Walk<'a> {
    legs: &'a [Leg],
    /// Who has a name now: as it is written, and for disks that ignore case.
    has: HashMap<&'a Path, usize>,
    has_loosely: HashMap<String, usize>,
    /// The sidecars that belong at each name.
    sides: HashMap<String, Vec<usize>>,
    /// Which row each was placed in, or 0.
    row_of: Vec<usize>,
    out: Vec<(PathBuf, PathBuf)>,
}

impl<'a> Walk<'a> {
    fn new(legs: &'a [Leg]) -> Self {
        let mut sides: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, l) in legs.iter().enumerate().filter(|l| l.1.is_side) { sides.entry(key(&l.to)).or_default().push(i) }
        Walk {
            has: legs.iter().enumerate().map(|(i, l)| (&*l.from, i)).collect(),
            has_loosely: legs.iter().enumerate().map(|(i, l)| (key(&l.from), i)).collect(),
            legs, sides, row_of: vec![0; legs.len()], out: vec![],
        }
    }

    fn all(mut self) -> Vec<(PathBuf, PathBuf)> {
        for i in 0..self.legs.len() { self.row(i) }
        self.out
    }

    /// Places a file, after all those it waits for. Each is followed by its sidecar, so
    /// that the two are apart as briefly as can be.
    fn row(&mut self, first: usize) {
        let (this, mut row, mut next) = (first + 1, vec![], Some(first));
        while let Some(i) = next.filter(|&i| self.row_of[i] == 0) {
            self.row_of[i] = this;
            row.push(i);
            let to = &self.legs[i].to;
            next = self.has.get(&**to).copied().or_else(|| self.has_loosely.get(&key(to)).copied());
        }
        // The last one waits for one in this very row: a circle.
        let mut aside = next.filter(|&n| !row.is_empty() && self.row_of[n] == this).map(|n| (n, temp_carrying(&self.legs[n].from)));
        if let Some((n, tmp)) = &aside { self.out.push((self.legs[*n].from.clone(), tmp.clone())) }
        for i in row.into_iter().rev() {
            let from = aside.take_if(|a| a.0 == i).map_or_else(|| self.legs[i].from.clone(), |a| a.1);
            self.out.push((from, self.legs[i].to.clone()));
            if self.legs[i].is_side { continue }
            for side in self.sides.remove(&key(&sidecar(&self.legs[i].to))).unwrap_or_default() { self.row(side) }
        }
    }
}
