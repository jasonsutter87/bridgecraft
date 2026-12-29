//! What is in the open place, which of it the filter lets through, and what is
//! selected. Nothing here draws or touches a file.
use crate::filters::MOST_ROWS;
use crate::tagger::Ticket;
use bridgecraft_core::entry::{self, Entry, Kind, SortBy, Stamp};
use bridgecraft_core::facts::Facts;
use bridgecraft_core::filter::{Counts, Filter};
use bridgecraft_core::rename::Step;
use bridgecraft_core::arranged;
use bridgecraft_core::clock::Instant;
use bridgecraft_core::timeline;
use bridgecraft_core::xmp::Tags;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// When to filter again, after tags or facts came in from the background.
pub struct Refilter {
    /// Tags or facts came in that the filter hasn't seen, when it last ran, and how long that took.
    news: bool,
    filtered: (Instant, Duration),
}

impl Default for Refilter { fn default() -> Refilter { Refilter { news: false, filtered: (Instant::now(), Duration::ZERO) } } }

impl Refilter {
    /// Filters if there is news and it is time for that, and says whether it did.
    pub fn catch_up(&mut self, files: &mut Listing, changed: bool) -> bool {
        self.news |= changed;
        // Filtering a large folder takes a moment. While its files are being read,
        // leave most of the time to the window.
        const LARGE: usize = 1000;
        const REST: u32 = 5;
        let (since, took) = self.filtered;
        if !self.news || (files.entries.len() > LARGE && since.elapsed() < took * REST) { return false }
        let start = Instant::now();
        files.refilter();
        (self.news, self.filtered) = (false, (Instant::now(), start.elapsed()));
        true
    }

    /// While there is news left, when to look again.
    pub fn waiting(&self) -> Option<Duration> { self.news.then_some(self.filtered.1) }

    #[cfg(test)]
    pub fn just_ran(&mut self, took: Duration) { self.filtered = (Instant::now(), took) }
}

#[derive(Default)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// Indexes into `entries` that pass the filter, in order. By time, only photos and videos.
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
    /// The order made by dragging, if this place has one.
    pub order: Vec<PathBuf>,
    /// For the timeline: by when they were taken instead, and whether the oldest comes first.
    pub by_time: bool,
    pub oldest_first: bool,
    /// What passes the filter and has no place on the timeline.
    pub left_out: usize,
    pub filter: Filter,
    pub only_in: crate::only_in::OnlyIn,
    /// Only these pass, the best first, when someone searches by what's in photos.
    best: Option<HashMap<PathBuf, usize>>,
    /// Counts up when the files of the place are listed anew.
    pub listed: u64,
    pub counts: Counts,
    /// Keeps the filter when the folder changes.
    pub keep_filter: bool,
}

impl Listing {
    pub fn tags_of(&self, p: &Path) -> &Tags {
        static NONE: Tags = Tags { rating: 0, label: String::new(), keywords: vec![] };
        self.tags.get(p).unwrap_or(&NONE)
    }
    /// The same, with no more keywords than fit on screen.
    pub fn tags_to_show(&self, p: &Path) -> Tags {
        let t = self.tags_of(p);
        Tags { rating: t.rating, label: t.label.clone(), keywords: t.keywords.iter().take(MOST_ROWS).cloned().collect() }
    }
    /// The entry at a place in the view.
    pub fn at(&self, i: usize) -> Option<&Entry> { self.shown.get(i).map(|&e| &self.entries[e]) }
    /// Where a file is among those shown.
    pub fn position(&self, p: &Path) -> Option<usize> { self.shown.iter().position(|&i| self.entries[i].path == p) }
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
        if self.current().is_none() { self.cursor = self.nearest(|e| self.selected.contains(&e.path)).unwrap_or(self.cursor) }
    }

    /// The files in view that aren't hidden, and how many of them are before the cursor.
    fn unhidden(&self) -> (Vec<usize>, usize) {
        let all: Vec<usize> = (0..self.shown.len()).filter(|&i| self.at(i).is_some_and(|e| !e.hidden)).collect();
        let before = all.partition_point(|&i| i < self.cursor);
        (all, before)
    }
    /// The place closest to the cursor, counted as if hidden files weren't there: an assistant
    /// that sees which file is next must not learn of them. A hidden one only if there is no other.
    pub fn nearest(&self, wanted: impl Fn(&Entry) -> bool) -> Option<usize> {
        let wanted = |i: usize| self.at(i).is_some_and(&wanted);
        let (all, before) = self.unhidden();
        let near = all.iter().enumerate().filter(|(_, &i)| wanted(i)).min_by_key(|(n, _)| n.abs_diff(before)).map(|(_, &i)| i);
        near.or_else(|| (0..self.shown.len()).filter(|&i| wanted(i)).min_by_key(|i| i.abs_diff(self.cursor)))
    }
    /// What the current file would be without the hidden ones.
    pub fn unhidden_current(&self) -> Option<&Entry> {
        self.current().filter(|e| !e.hidden).or_else(|| self.at(self.nearest(|e| !e.hidden && self.selected.contains(&e.path))?))
    }
    pub fn unselect_hidden(&mut self) {
        for e in self.entries.iter().filter(|e| e.hidden) { self.selected.remove(&e.path); }
        self.settle_cursor();
    }

    /// Forgets the place that was open.
    pub fn leave(&mut self) {
        self.tags.clear();
        self.facts.clear();
        self.problems.clear();
        self.order.clear();
        self.selected.clear();
        (self.cursor, self.anchor, self.from_map, self.map_trace) = (0, 0, false, false);
        // Another place has other folders.
        self.only_in.clear();
        if !self.keep_filter { self.filter.clear(); self.best = None }
    }

    /// Takes in what the catalog knows about files that are about to be shown.
    pub fn know(&mut self, tags: HashMap<PathBuf, Tags>, facts: HashMap<PathBuf, Facts>) {
        (self.tags, self.facts) = (tags, facts);
        self.facts_version += 1;
    }

    /// Takes in what is in the place now, in any order.
    pub fn replace(&mut self, entries: Vec<Entry>) {
        let here: HashSet<&PathBuf> = entries.iter().map(|e| &e.path).collect();
        self.tags.retain(|p, _| here.contains(p));
        self.facts.retain(|p, _| here.contains(p));
        self.problems.retain(|p, _| here.contains(p));
        let at = self.marks();
        self.entries = entries;
        self.put_in_order();
        self.version += 1;
        self.listed += 1;
        self.show(at);
    }
    /// We wrote to this file ourselves, and nobody else did in between.
    pub fn written(&mut self, path: &Path, before: Stamp, after: Stamp, sidecar: Option<Stamp>) {
        let Some(e) = self.entries.iter_mut().find(|e| e.path == path && e.stamp() == before) else { return };
        (e.size, e.modified) = after;
        if sidecar.is_some() { e.sidecar = sidecar }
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
        let to: HashMap<&PathBuf, &PathBuf> = steps.iter().map(|s| (&s.from, &s.to)).collect();
        for p in &mut self.order { if let Some(new) = to.get(p) { *p = new.to_path_buf() } }
    }
    pub fn sort_by(&mut self, by: SortBy, down: bool) {
        self.sort = (by, down);
        self.version += 1;
        let at = self.marks();
        self.put_in_order();
        self.show(at);
    }
    fn put_in_order(&mut self) {
        // One's own order goes one way.
        if self.sort.0 == SortBy::Manual { self.sort.1 = false; arranged::sort(&mut self.entries, &self.order) } else { entry::sort(&mut self.entries, self.sort.0, self.sort.1) }
    }

    /// Moves the selected files in front of the one at this place in the view, or behind the
    /// last. Files that a filter hides keep their neighbours. Says whether anything moved.
    pub fn move_to(&mut self, to: usize) -> bool {
        let is_file = |e: &Entry| e.kind != Kind::Folder;
        let going: Vec<PathBuf> = self.selected_files();
        let set: HashSet<&PathBuf> = going.iter().collect();
        let stays = |i: &usize| self.at(*i).filter(|e| is_file(e) && !set.contains(&e.path));
        if going.is_empty() || self.by_time { return false }
        let next = (to..self.shown.len()).find_map(|i| stays(&i)).map(|e| &e.path);
        let before = (0..to.min(self.shown.len())).rev().find_map(|i| stays(&i)).map(|e| &e.path);
        let now: Vec<&PathBuf> = self.entries.iter().filter(|e| is_file(e)).map(|e| &e.path).collect();
        let mut new: Vec<&PathBuf> = now.iter().copied().filter(|p| !set.contains(p)).collect();
        let find = |p: &PathBuf| new.iter().position(|n| *n == p);
        let at = next.and_then(find).or(before.and_then(find).map(|i| i + 1)).unwrap_or(new.len());
        new.splice(at..at, &going);
        if new == now { return false }
        self.order = new.into_iter().cloned().collect();
        self.sort_by(SortBy::Manual, false);
        true
    }
    /// The same by one place, earlier or later.
    pub fn shift(&mut self, later: bool) -> bool {
        let mut chosen = (0..self.shown.len()).filter(|&i| self.at(i).is_some_and(|e| e.kind != Kind::Folder && self.selected.contains(&e.path)));
        let Some(first) = chosen.next() else { return false };
        let to = if later { chosen.next_back().unwrap_or(first) + 2 } else { first.saturating_sub(1) };
        self.move_to(to)
    }
    /// The photos that show what someone looks for, the best first, or all files again. Says whether that changed anything.
    pub fn show_best(&mut self, all: Option<Vec<PathBuf>>) -> bool {
        let best = all.map(|all| all.into_iter().enumerate().map(|(i, p)| (p, i)).collect());
        if self.best == best { return false }
        self.best = best;
        self.refilter();
        true
    }
    pub fn is_best_first(&self) -> bool { self.best.is_some() }
    pub fn is_filtered(&self) -> bool { self.best.is_some() || !self.filter.is_empty() || self.only_in.is_on() }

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

    fn order_by_time(&mut self) {
        let all = self.shown.len();
        let mut dated: Vec<_> = self.shown.iter().map(|&i| (i, &self.entries[i])).filter(|(_, e)| timeline::belongs(e.kind)).map(|(i, e)| (timeline::when(e, self.facts.get(&e.path)).0, i)).collect();
        // Pictures of the same second keep the order of their names, which is how a burst went.
        dated.sort_by(|(a, i), (b, j)| (if self.oldest_first { a.cmp(b) } else { b.cmp(a) }).then_with(|| entry::natural(&self.entries[*i].name, &self.entries[*j].name)));
        self.shown = dated.into_iter().map(|d| d.1).collect();
        self.left_out = all - self.shown.len();
    }

    /// The files at the cursor and at the anchor, and how many that aren't hidden come
    /// before the cursor. Ask before reordering `entries`.
    fn marks(&self) -> ([Option<PathBuf>; 2], usize) {
        ([self.cursor, self.anchor].map(|n| self.at(n).map(|e| e.path.clone())), self.unhidden().1)
    }

    /// Applies the filter, and puts the cursor and anchor back on their files.
    fn show(&mut self, (marks, place): ([Option<PathBuf>; 2], usize)) {
        let (none, unread) = (Tags::default(), Facts::default());
        self.only_in.count(&self.entries);
        let before = std::mem::take(&mut self.shown);
        self.shown = (0..self.entries.len()).filter(|&i| {
            let e = &self.entries[i];
            self.only_in.allows(e) && self.filter.allows(e, self.tags.get(&e.path).unwrap_or(&none), self.facts.get(&e.path).unwrap_or(&unread))
        }).collect();
        if let Some(best) = &self.best {
            let place = |i: &usize| best.get(&self.entries[*i].path);
            self.shown.retain(|i| place(i).is_some());
            self.shown.sort_by_key(place);
        }
        self.left_out = 0;
        if self.by_time { self.order_by_time() }
        if self.shown != before { self.version += 1 }
        let visible: HashSet<&PathBuf> = self.shown.iter().map(|&i| &self.entries[i].path).collect();
        self.selected.retain(|p| visible.contains(p));
        self.counts = self.filter.count(&self.entries, &self.tags, &self.facts);
        let [cursor, anchor] = marks.map(|p| p.and_then(|p| self.position(&p)));
        let last = self.shown.len().saturating_sub(1);
        // If its file is gone, the cursor goes to the one that took its place.
        let next = || { let all = self.unhidden().0; all.get(place).or(all.last()).copied() };
        self.cursor = cursor.or_else(next).unwrap_or(self.cursor).min(last);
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
