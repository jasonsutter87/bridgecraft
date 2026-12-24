//! What the Filter panel counts, and which files it lets through.
use crate::entry::{day, natural, Entry, Kind};
use crate::xmp::Tags;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Facet { Label, Rating, Type, Keyword, Created, Modified }

impl Facet {
    /// In the order the panel lists them.
    pub const ALL: [Facet; 6] = [Facet::Label, Facet::Rating, Facet::Type, Facet::Keyword, Facet::Created, Facet::Modified];

    /// Ratings are numbers and dates are days, both as text. An empty label means none.
    fn values(self, e: &Entry, t: &Tags) -> Vec<String> {
        if e.kind == Kind::Folder && matches!(self, Facet::Label | Facet::Rating | Facet::Keyword) { return vec![] }
        match self {
            Facet::Label => vec![t.label.clone()],
            Facet::Rating => vec![t.rating.to_string()],
            Facet::Type => vec![e.type_name.clone()],
            Facet::Keyword => t.keywords.clone(),
            Facet::Created => e.created.and_then(day).into_iter().collect(),
            Facet::Modified => e.modified.and_then(day).into_iter().collect(),
        }
    }
}

pub type Counts = BTreeMap<Facet, Vec<(String, usize)>>;

#[derive(Default)]
pub struct Filter {
    pub text: String,
    picked: BTreeMap<Facet, BTreeSet<String>>,
}

impl Filter {
    pub fn has(&self, f: Facet, value: &str) -> bool { self.picked.get(&f).is_some_and(|p| p.contains(value)) }
    pub fn is_empty(&self) -> bool { self.text.trim().is_empty() && self.picked.is_empty() }

    pub fn toggle(&mut self, f: Facet, value: &str) {
        let p = self.picked.entry(f).or_default();
        if !p.remove(value) { p.insert(value.into()); }
        if p.is_empty() { self.picked.remove(&f); }
    }

    /// Any checked value in a group will do, but every group with a check must agree.
    pub fn allows(&self, e: &Entry, t: &Tags) -> bool {
        let text = self.text.trim().to_lowercase();
        (text.is_empty() || e.name.to_lowercase().contains(&text) || t.keywords.iter().any(|k| k.to_lowercase().contains(&text)))
            && self.picked.iter().all(|(f, p)| f.values(e, t).iter().any(|v| p.contains(v)))
    }

    /// Every value in the folder and how many files have it. Checked values stay
    /// listed at zero, so they can always be unchecked.
    pub fn count(&self, entries: &[Entry], tags: &HashMap<PathBuf, Tags>) -> Counts {
        let none = Tags::default();
        Facet::ALL.into_iter().map(|f| {
            let mut n: BTreeMap<String, usize> = self.picked.get(&f).into_iter().flatten().map(|v| (v.clone(), 0)).collect();
            for e in entries {
                for v in f.values(e, tags.get(&e.path).unwrap_or(&none)) { *n.entry(v).or_default() += 1 }
            }
            let mut n: Vec<_> = n.into_iter().collect();
            match f {
                Facet::Rating => n.sort_by_key(|(v, _)| std::cmp::Reverse(v.parse::<i8>().unwrap_or(0))),
                Facet::Created | Facet::Modified => n.reverse(),
                _ => n.sort_by(|a, b| natural(&a.0, &b.0)),
            }
            (f, n)
        }).collect()
    }
}
