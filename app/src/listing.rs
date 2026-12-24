//! What is in the open place, which of it the filter lets through, and what is
//! selected. Nothing here draws or touches a file.
use crate::tagger::Ticket;
use bridgecraft_core::entry::{self, Entry, Kind, SortBy};
use bridgecraft_core::facts::Facts;
use bridgecraft_core::filter::{Counts, Filter};
use bridgecraft_core::rename::Step;
use bridgecraft_core::xmp::Tags;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// Indexes into `entries` that pass the filter, in order.
    pub shown: Vec<usize>,
    pub tags: HashMap<PathBuf, Tags>,
    pub facts: HashMap<PathBuf, Facts>,
    /// These count up when other files are shown, and when more is known about them.
    pub version: u64,
    pub facts_version: u64,
    /// Why a file's tags can't be read.
    pub problems: HashMap<PathBuf, String>,
    /// How new the tags and facts shown for each file are.
    newest_tags: HashMap<PathBuf, Ticket>,
    newest_facts: HashMap<PathBuf, Ticket>,
    pub selected: HashSet<PathBuf>,
    /// What is selected, or was last, was chosen on the map, which an assistant may not
    /// be told. It stays so until something else is chosen or another place is opened.
    /// If it went with the selection, a filter could be used to find out what that was.
    pub from_map: bool,
    /// The files may still be scrolled to a choice made on the map before this one.
    pub map_trace: bool,
    /// The file that Preview, Metadata and the arrow keys are about, as an index into `shown`.
    pub cursor: usize,
    /// Where a Shift-click selects from.
    anchor: usize,
    pub sort: (SortBy, bool),
    pub filter: Filter,
    pub counts: Counts,
    /// Keeps the filter when the folder changes.
    pub keep_filter: bool,
}

impl Listing {
    pub fn tags_of(&self, p: &Path) -> Tags { self.tags.get(p).cloned().unwrap_or_default() }
    /// The entry at a place in the view.
    pub fn at(&self, i: usize) -> Option<&Entry> { self.shown.get(i).map(|&e| &self.entries[e]) }
    pub fn current(&self) -> Option<&Entry> { self.at(self.cursor).filter(|e| self.selected.contains(&e.path)) }
    pub fn selection(&self) -> impl Iterator<Item = &Entry> {
        self.shown.iter().map(|&i| &self.entries[i]).filter(|e| self.selected.contains(&e.path))
    }
    /// Selected files, without folders, in the order they are shown.
    pub fn selected_files(&self) -> Vec<PathBuf> { self.selection().filter(|e| e.kind != Kind::Folder).map(|e| e.path.clone()).collect() }
    /// Whether any file is selected, not just folders.
    pub fn has_files(&self) -> bool { self.selection().any(|e| e.kind != Kind::Folder) }

    pub fn pick(&mut self, i: usize) {
        let Some(e) = self.at(i) else { return };
        self.selected = HashSet::from([e.path.clone()]);
        (self.cursor, self.anchor) = (i, i);
    }
    /// Selects these, and makes one of them the current file.
    pub fn pick_all(&mut self, all: &[usize], current: usize) {
        self.selected = all.iter().filter_map(|&i| self.at(i)).map(|e| e.path.clone()).collect();
        if all.contains(&current) { (self.cursor, self.anchor) = (current, current) }
    }
    /// Selects only these, with nothing left of the choice before.
    pub fn choose(&mut self, all: &[usize]) {
        self.selected.clear();
        (self.cursor, self.anchor, self.from_map, self.map_trace) = (0, 0, false, false);
        for &i in all { self.toggle(i) }
    }
    /// Selects a file as well, or takes it out of the selection.
    pub fn toggle(&mut self, i: usize) {
        let Some(p) = self.at(i).map(|e| e.path.clone()) else { return };
        if !self.selected.remove(&p) { self.selected.insert(p); }
        (self.cursor, self.anchor) = (i, i);
        self.settle_cursor();
    }
    /// Selects everything from the last file clicked to this one.
    pub fn extend_to(&mut self, i: usize) {
        if i >= self.shown.len() { return }
        let (a, b) = (self.anchor.min(i), self.anchor.max(i));
        self.selected = self.shown[a..=b].iter().map(|&e| self.entries[e].path.clone()).collect();
        self.cursor = i;
    }
    pub fn step(&mut self, by: isize) {
        if self.shown.is_empty() { return }
        let to = if self.selected.is_empty() { 0 } else { self.cursor.saturating_add_signed(by).min(self.shown.len() - 1) };
        self.pick(to);
    }
    pub fn select_all(&mut self) { self.selected = self.shown.iter().map(|&i| self.entries[i].path.clone()).collect() }

    /// While anything is selected, one of the selected files is the current one.
    fn settle_cursor(&mut self) {
        if self.current().is_some() { return }
        let near = (0..self.shown.len()).filter(|&i| self.at(i).is_some_and(|e| self.selected.contains(&e.path))).min_by_key(|i| i.abs_diff(self.cursor));
        self.cursor = near.unwrap_or(self.cursor);
    }

    /// Forgets the place that was open.
    pub fn leave(&mut self) {
        self.tags.clear();
        self.facts.clear();
        self.problems.clear();
        self.selected.clear();
        (self.cursor, self.anchor, self.from_map, self.map_trace) = (0, 0, false, false);
        if !self.keep_filter { self.filter.clear() }
    }

    /// Takes in what is in the place now, in any order.
    pub fn replace(&mut self, mut entries: Vec<Entry>) {
        let here: HashSet<&PathBuf> = entries.iter().map(|e| &e.path).collect();
        self.tags.retain(|p, _| here.contains(p));
        self.facts.retain(|p, _| here.contains(p));
        self.problems.retain(|p, _| here.contains(p));
        entry::sort(&mut entries, self.sort.0, self.sort.1);
        let at = self.marks();
        self.entries = entries;
        self.version += 1;
        self.show(at);
    }
    /// Renamed files keep what is known about them.
    pub fn follow(&mut self, steps: &[Step]) {
        fn moved<T>(map: &mut HashMap<PathBuf, T>, steps: &[Step]) {
            let known: Vec<_> = steps.iter().filter_map(|s| Some((s.to.clone(), map.remove(&s.from)?))).collect();
            map.extend(known);
        }
        moved(&mut self.tags, steps);
        moved(&mut self.facts, steps);
        moved(&mut self.problems, steps);
    }
    pub fn sort_by(&mut self, by: SortBy, down: bool) {
        self.sort = (by, down);
        self.version += 1;
        let at = self.marks();
        entry::sort(&mut self.entries, by, down);
        self.show(at);
    }
    /// Ask for this after the filter changes, and after tags do, since they decide what passes.
    pub fn refilter(&mut self) { let at = self.marks(); self.show(at) }

    /// These say whether anything changed. A reading older than the last one is ignored.
    pub fn take_tags(&mut self, path: PathBuf, ticket: Ticket, tags: Tags) -> bool {
        if !newer(&mut self.newest_tags, &path, ticket) { return false }
        self.problems.remove(&path);
        self.tags.insert(path, tags.clone()) != Some(tags)
    }
    pub fn take_problem(&mut self, path: PathBuf, ticket: Ticket, why: String) {
        if newer(&mut self.newest_tags, &path, ticket) { self.problems.insert(path, why); }
    }
    pub fn take_facts(&mut self, path: PathBuf, ticket: Ticket, facts: Facts) -> bool {
        if !newer(&mut self.newest_facts, &path, ticket) { return false }
        self.facts_version += 1;
        self.facts.insert(path, facts.clone()) != Some(facts)
    }

    /// The files at the cursor and at the anchor. Ask before reordering `entries`.
    fn marks(&self) -> [Option<PathBuf>; 2] {
        [self.cursor, self.anchor].map(|n| self.shown.get(n).and_then(|&i| self.entries.get(i)).map(|e| e.path.clone()))
    }

    /// Applies the filter, and puts the cursor and anchor back on their files.
    fn show(&mut self, marks: [Option<PathBuf>; 2]) {
        let (none, unread) = (Tags::default(), Facts::default());
        let before = std::mem::take(&mut self.shown);
        self.shown = (0..self.entries.len()).filter(|&i| {
            let e = &self.entries[i];
            self.filter.allows(e, self.tags.get(&e.path).unwrap_or(&none), self.facts.get(&e.path).unwrap_or(&unread))
        }).collect();
        if self.shown != before { self.version += 1 }
        let visible: HashSet<&PathBuf> = self.shown.iter().map(|&i| &self.entries[i].path).collect();
        self.selected.retain(|p| visible.contains(p));
        self.counts = self.filter.count(&self.entries, &self.tags, &self.facts);
        let [cursor, anchor] = marks.map(|p| p.and_then(|p| self.shown.iter().position(|&i| self.entries[i].path == p)));
        let last = self.shown.len().saturating_sub(1);
        self.cursor = cursor.unwrap_or(self.cursor).min(last);
        self.anchor = anchor.unwrap_or(self.anchor).min(last);
        self.settle_cursor();
    }
}

/// Whether this ticket is the newest for the file, and if so, notes it.
fn newer(newest: &mut HashMap<PathBuf, Ticket>, path: &Path, ticket: Ticket) -> bool {
    if newest.get(path).is_some_and(|t| *t > ticket) { return false }
    newest.insert(path.to_path_buf(), ticket);
    true
}
