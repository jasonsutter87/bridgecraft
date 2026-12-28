//! What the Filter panel counts, and which files it lets through.
use crate::entry::{day, natural, Entry, Kind};
use crate::facts::{named, Facts};
use crate::xmp::Tags;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

/// Among the types, all RAW photos together, whichever camera they are from.
pub const ALL_RAW: &str = "RAW photos";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Facet { Label, Rating, Type, Keyword, Copyright, Created, Modified, Orientation, Aspect, Mode }

impl Facet {
    /// In the order the panel lists them.
    pub const ALL: [Facet; 10] = [Facet::Label, Facet::Rating, Facet::Type, Facet::Mode, Facet::Keyword, Facet::Copyright,
        Facet::Created, Facet::Modified, Facet::Orientation, Facet::Aspect];

    /// Ratings are numbers and dates are days, both as text. An empty label means none,
    /// and an empty colour mode that a picture doesn't say, or hasn't been read.
    fn values(self, e: &Entry, t: &Tags, x: &Facts) -> Vec<String> {
        if e.kind == Kind::Folder && matches!(self, Facet::Label | Facet::Rating | Facet::Keyword) { return vec![] }
        // Its tags are not "none" but unknown.
        if (e.online_only || e.sidecar_online_only) && !e.offline && *t == Tags::default() && matches!(self, Facet::Label | Facet::Rating) { return vec![] }
        match self {
            Facet::Label => vec![t.label.clone()],
            Facet::Rating => vec![t.rating.to_string()],
            Facet::Type if e.kind == Kind::Raw => vec![e.type_name.clone(), ALL_RAW.into()],
            Facet::Type => vec![e.type_name.clone()],
            Facet::Keyword => counted(t).to_vec(),
            Facet::Copyright => named(&x.credits, "Copyright").map(str::to_owned).into_iter().collect(),
            Facet::Orientation => x.orientation().map(str::to_owned).into_iter().collect(),
            Facet::Aspect => x.aspect().map(str::to_owned).into_iter().collect(),
            Facet::Mode if matches!(e.kind, Kind::Image | Kind::Raw | Kind::Layered) => vec![x.mode.unwrap_or_default().to_owned()],
            Facet::Mode => vec![],
            Facet::Created => e.created.and_then(day).into_iter().collect(),
            Facet::Modified => e.modified.and_then(day).into_iter().collect(),
        }
    }
}

/// The keywords of a file that the filter knows. One can be made with hundreds of thousands,
/// which would hold up the window each time.
fn counted(t: &Tags) -> &[String] {
    const MOST: usize = 5000;
    &t.keywords[..t.keywords.len().min(MOST)]
}

pub type Counts = BTreeMap<Facet, Vec<(String, usize)>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    pub text: String,
    /// Files need every checked keyword, not just one of them.
    pub all_keywords: bool,
    picked: BTreeMap<Facet, BTreeSet<String>>,
}

impl Filter {
    pub fn has(&self, f: Facet, value: &str) -> bool { self.picked.get(&f).is_some_and(|p| p.contains(value)) }
    pub fn is_empty(&self) -> bool { self.text.trim().is_empty() && self.picked.is_empty() }

    /// One of a person is short. Every file is compared with it, so a huge one would hold up the window for minutes.
    pub fn is_reasonable(&self) -> bool {
        const TEXT: usize = 500;
        const PICKED: usize = 50_000;
        self.text.len() <= TEXT && self.picked.values().flatten().map(|v| v.len() + 1).sum::<usize>() <= PICKED
    }

    /// Unchecks everything. How keywords combine is a preference, so it stays.
    pub fn clear(&mut self) { self.text.clear(); self.picked.clear() }

    pub fn toggle(&mut self, f: Facet, value: &str) {
        let p = self.picked.entry(f).or_default();
        if !p.remove(value) { p.insert(value.into()); }
        if p.is_empty() { self.picked.remove(&f); }
    }

    /// Any checked value in a group will do, but every group with a check must agree.
    pub fn allows(&self, e: &Entry, t: &Tags, x: &Facts) -> bool {
        let text = self.text.trim().to_lowercase();
        (text.is_empty() || e.name.to_lowercase().contains(&text) || counted(t).iter().any(|k| k.to_lowercase().contains(&text)))
            && self.picked.iter().all(|(f, p)| {
                if *f == Facet::Keyword && self.all_keywords { return p.iter().all(|k| counted(t).contains(k)) }
                f.values(e, t, x).iter().any(|v| p.contains(v))
            })
    }

    /// Every value in the folder and how many files have it. Checked values stay
    /// listed at zero, so they can always be unchecked.
    pub fn count(&self, entries: &[Entry], tags: &HashMap<PathBuf, Tags>, facts: &HashMap<PathBuf, Facts>) -> Counts {
        let (none, unread) = (Tags::default(), Facts::default());
        Facet::ALL.into_iter().map(|f| {
            let mut n: BTreeMap<String, usize> = self.picked.get(&f).into_iter().flatten().map(|v| (v.clone(), 0)).collect();
            for e in entries {
                for v in f.values(e, tags.get(&e.path).unwrap_or(&none), facts.get(&e.path).unwrap_or(&unread)) { *n.entry(v).or_default() += 1 }
            }
            let mut n: Vec<_> = n.into_iter().collect();
            match f {
                Facet::Rating => n.sort_by_key(|(v, _)| std::cmp::Reverse(v.parse::<i8>().unwrap_or(0))),
                Facet::Created | Facet::Modified => n.reverse(),
                Facet::Type => n.sort_by(|a, b| (a.0 != ALL_RAW).cmp(&(b.0 != ALL_RAW)).then_with(|| natural(&a.0, &b.0))),
                _ => n.sort_by(|a, b| natural(&a.0, &b.0)),
            }
            (f, n)
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_raw_photos_can_be_picked_at_once() {
        let d = tempfile::tempdir().unwrap();
        let all: Vec<Entry> = ["a.jpg", "b.cr3", "c.NEF", "d.crw", "e.txt"].map(|n| { let p = d.path().join(n); std::fs::write(&p, b"x").unwrap(); crate::entry::load(&p).unwrap() }).into();
        let mut f = Filter::default();
        let types = f.count(&all, &HashMap::new(), &HashMap::new()).remove(&Facet::Type).unwrap();
        assert!(types[0] == (ALL_RAW.into(), 3) && types.contains(&("CR3 RAW photo".into(), 1)) && types.len() == 6, "{types:?}");
        let mut left = |v: &str| { f.toggle(Facet::Type, v); all.iter().filter(|e| f.allows(e, &Tags::default(), &Facts::default())).map(|e| e.name.clone()).collect::<Vec<_>>() };
        assert_eq!(left(ALL_RAW), ["b.cr3", "c.NEF", "d.crw"]);
        assert_eq!(left("TXT file").len() + left("Text file").len(), 3 + 4);
    }
    #[test]
    fn a_file_with_endless_keywords_does_not_hold_up_the_filter() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.jpg");
        std::fs::write(&p, b"x").unwrap();
        let e = crate::entry::load(&p).unwrap();
        let tags = HashMap::from([(p, Tags { keywords: (0..400_000).map(|n| format!("k{n}")).collect(), ..Tags::default() })]);
        let counts = Filter::default().count(&[e], &tags, &HashMap::new());
        assert_eq!(counts[&Facet::Keyword].len(), 5000);
    }

    #[test]
    fn a_huge_filter_is_told_from_an_ordinary_one() {
        let mut f = Filter { text: "sea ".repeat(20), ..Filter::default() };
        for n in 0..500 { f.toggle(Facet::Keyword, &format!("a keyword that is rather long {n}")) }
        assert!(f.is_reasonable());
        assert!(!Filter { text: "x".repeat(900_000), ..Filter::default() }.is_reasonable());
        f.toggle(Facet::Label, &"x".repeat(100_000));
        assert!(!f.is_reasonable());
    }
}
