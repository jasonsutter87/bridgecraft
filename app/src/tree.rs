//! The Folders panel: a tree of the computer and the person's favorites, with how many photos
//! each folder has, and a box to find a folder by its name.
use crate::act::Act;
use crate::app::Bridge;
use crate::draw::{icon_button, Icon};
use crate::lang::{t, tn};
use crate::opening::away;
use bridgecraft_core::folders;
use bridgecraft_core::library::Place;
use eframe::egui::{self, collapsing_header::CollapsingState, Ui};
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

/// How many folders are listed when looking for one.
const MOST_FOUND: usize = 200;
/// How many folders are opened at once, and how many of them in one frame.
const MOST_OPENED: usize = 300;
pub const EACH_FRAME: usize = 10;

/// Work that ends when nobody wants it any more.
struct Task<T> { stop: Arc<AtomicBool>, answer: Receiver<T> }
impl<T: Send + 'static> Task<T> {
    fn new(ctx: &egui::Context, work: impl FnOnce(&AtomicBool) -> T + Send + 'static) -> Task<T> {
        let stop = Arc::new(AtomicBool::new(false));
        let told = stop.clone();
        Task { stop, answer: away(ctx, move || work(&told)) }
    }
}
impl<T> Drop for Task<T> { fn drop(&mut self) { self.stop.store(true, SeqCst) } }

/// What is known about the photos in a folder.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Count { Photos(usize), /** It isn't there now, as when its drive isn't connected. */ Gone, Unreadable }

/// `outdated` if the folder may have changed since this began.
struct Counting { folder: PathBuf, outdated: bool, task: Task<Count> }
struct Search { words: String, hidden: bool, found: Arc<Mutex<Vec<PathBuf>>>, task: Task<()>, done: bool }
/// A folder that is being opened with everything inside it, and those opened by now.
struct Unfolding { top: PathBuf, opened: HashSet<PathBuf>, /** Frames in a row with nothing more to open. */ quiet: u8 }

#[derive(Default)]
pub struct Tree {
    pub words: String,
    search: Option<Search>,
    counts: HashMap<PathBuf, Count>,
    /// Those to count again. What was known is shown until then.
    old: HashSet<PathBuf>,
    /// One at a time, so that a slow drive has little to do.
    counting: Option<Counting>,
    wanted: Option<PathBuf>,
    /// The folder under the pointer, with all inside it.
    inside: Option<(PathBuf, Task<Option<usize>>, Option<usize>)>,
    /// The pointer was there in the last frame.
    pointed: bool,
    /// Goes up when all folders are closed, so that each starts anew.
    round: u32,
    unfolding: Option<Unfolding>,
    /// Which list of drives the counts are from.
    drives: u64,
}

impl Tree {
    pub fn wilt(&mut self) {
        self.old.extend(self.counts.keys().cloned());
        self.inside = None;
        if let Some(c) = &mut self.counting { c.outdated = true }
    }
    pub fn recount(&mut self, p: &Path) {
        if self.counts.contains_key(p) { self.old.insert(p.into()); }
        if let Some(c) = self.counting.as_mut().filter(|c| c.folder == p) { c.outdated = true }
    }
    #[cfg(test)]
    pub fn counts_inside(&self) -> bool { self.inside.is_some() }
    /// How far the count with all inside is, so that a test doesn't depend on how fast the computer is.
    #[cfg(test)]
    pub fn set_inside(&mut self, all: Option<usize>) { self.inside.as_mut().unwrap().2 = all }
    pub fn count(&self, p: &Path) -> Option<Count> { self.counts.get(p).copied() }
    pub fn close_all(&mut self) { (self.round, self.unfolding) = (self.round + 1, None) }
    pub fn is_unfolding(&self) -> bool { self.unfolding.is_some() }
    #[cfg(test)]
    pub fn opened(&self) -> usize { self.unfolding.as_ref().map_or(0, |u| u.opened.len()) }
    fn is_looking(&self) -> bool { self.words.trim().chars().count() > 1 }
}

impl Bridge {
    pub fn tree_panel(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            let wide = (ui.available_width() - 32.0).max(60.0);
            let tree = &mut self.sidebar.shown;
            ui.add(egui::TextEdit::singleline(&mut tree.words).hint_text(t("Find a folder")).desired_width(wide));
            if !tree.words.is_empty() { if icon_button(ui, Icon::Clear, false, t("Show all folders again")).clicked() { tree.words.clear() } }
            else if icon_button(ui, Icon::Minus, false, t("Close all folders")).clicked() { tree.close_all() }
        });
        ui.add_space(4.0);
        egui::ScrollArea::both().id_salt("tree").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            if self.sidebar.shown.is_looking() { self.found_folders(ui, acts) } else { self.sidebar.shown.search = None; self.computer(ui, acts) }
        });
    }

    /// The computer with its drives, the person's own folder, and the favorites.
    fn computer(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let mut budget = EACH_FRAME;
        let id = ui.make_persistent_id("computer");
        CollapsingState::load_with_default_open(ui.ctx(), id, true).show_header(ui, |ui| self.computer_row(ui, acts)).body(|ui| {
            for d in self.sidebar.drives.list() { self.folder(ui, &d.path, &mut budget, acts) }
            let home = self.home.clone();
            self.folder(ui, &home, &mut budget, acts);
        });
        self.catalog_row(ui, acts);
        let mut kept: Vec<PathBuf> = self.library.favorites.iter().filter(|p| **p != self.home && self.sidebar.drives.get(p).is_none()).cloned().collect();
        // Those of the catalog are here even while their drive isn't.
        kept.extend(self.catalog.tops().filter(|p| **p != self.home && self.sidebar.drives.get(p).is_none() && !self.library.favorites.iter().any(|f| f == p)).map(Path::to_path_buf));
        if !kept.is_empty() { ui.separator(); }
        ui.push_id("favorites", |ui| for p in kept { self.folder(ui, &p, &mut budget, acts) });
        // The rest follows in the next frames, and it ends when nothing more comes.
        let Some(u) = &mut self.sidebar.shown.unfolding else { return };
        // Until those above it are open, it isn't in the tree itself.
        let above = u.opened.is_empty();
        let waits = self.sidebar.tree.iter().any(|(p, b)| b.note == "Opening…" && (p.starts_with(&u.top) || above && u.top.starts_with(p)));
        u.quiet = if budget < EACH_FRAME || waits { 0 } else { u.quiet + 1 };
        if u.quiet > 5 { self.sidebar.shown.unfolding = None } else if !waits { ui.ctx().request_repaint() }
    }

    fn folder(&mut self, ui: &mut Ui, p: &Path, budget: &mut usize, acts: &mut Vec<Act>) {
        let id = ui.make_persistent_id((p, self.sidebar.shown.round));
        let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, p == self.home);
        if let Some(u) = self.sidebar.shown.unfolding.as_mut().filter(|u| p.starts_with(&u.top)) {
            if *budget > 0 && u.opened.len() < MOST_OPENED && !u.opened.contains(p) {
                u.opened.insert(p.into());
                *budget -= 1;
                state.set_open(true);
                state.store(ui.ctx());
            }
        }
        let open = state.is_open();
        state.show_header(ui, |ui| self.place_row(ui, Icon::Folder, p, true, "", acts)).body(|ui| {
            if !open { return }
            let b = self.branch(p);
            let (kids, note) = (b.folders.clone(), b.note);
            match note { "" => {} "Opening…" => { ui.weak(t("Opening…")); } _ => { ui.weak(t("Can't be opened now")); } }
            for k in kids { self.folder(ui, &k, budget, acts) }
        });
    }

    /// Opens a folder of the tree and all inside it, some in each frame.
    pub fn unfold(&mut self, p: &Path) { self.sidebar.shown.unfolding = Some(Unfolding { top: p.into(), opened: HashSet::new(), quiet: 0 }) }

    /// The person's own folder, the favorites and the other drives. The drive of the system has mostly things that nobody looks for.
    fn places_to_look(&self) -> Vec<PathBuf> {
        let drives = self.sidebar.drives.list().into_iter().filter(|d| !d.is_away() && !self.home.starts_with(&d.path)).map(|d| d.path);
        std::iter::once(self.home.clone()).chain(self.library.favorites.iter().cloned()).chain(drives).collect()
    }

    fn found_folders(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let (words, hidden) = (self.sidebar.shown.words.trim().to_owned(), self.look.hidden_files);
        if self.sidebar.shown.search.as_ref().is_none_or(|s| s.words != words || s.hidden != hidden) {
            let (tops, found) = (self.places_to_look(), Arc::new(Mutex::new(vec![])));
            let (to, what, ctx) = (found.clone(), words.clone(), self.ctx.clone());
            // Looking for a folder is no reason for the system to ask about Documents or another drive.
            let (home, opened) = (self.home.clone(), self.opened_of_those_it_asks_about());
            let enter = move |p: &Path| bridgecraft_core::access::asks_about(p, &home).is_none_or(|top| opened.contains(&top));
            let task = Task::new(&self.ctx, move |stop| folders::find(tops, &what, hidden, stop, enter, |p| {
                let mut all = to.lock().unwrap();
                all.push(p.to_path_buf());
                ctx.request_repaint();
                all.len() < MOST_FOUND
            }));
            self.sidebar.shown.search = Some(Search { words, hidden, found, task, done: false });
        }
        let Some(s) = &mut self.sidebar.shown.search else { return };
        s.done |= !matches!(s.task.answer.try_recv(), Err(TryRecvError::Empty));
        let (done, found) = (s.done, s.found.lock().unwrap().clone());
        for p in &found {
            let within = p.parent().map(crate::text::file_name).unwrap_or_default();
            ui.push_id(p, |ui| self.place_row(ui, Icon::Folder, p, true, &within, acts));
        }
        if !done { ui.weak(t("Looking for folders…")); }
        else if found.is_empty() { ui.weak(t("No folder has this in its name")); }
        else if found.len() == MOST_FOUND { ui.weak(tn("Only the first {n} folder is shown", "Only the first {n} folders are shown", MOST_FOUND)); }
    }

    /// Whether to look into a folder by itself. Some systems ask the person before an app may see folders such as
    /// Documents, or another drive, so those are left alone until they are opened.
    fn may_look_into(&self, p: &Path) -> bool {
        if self.sidebar.drives.get(p).is_some_and(|d| d.is_away()) { return false }
        // A favorite can be in such a folder. Its row alone is no reason to ask.
        if bridgecraft_core::access::asks_about(p, &self.home).is_some_and(|top| !self.has_opened_in(&top)) { return false }
        let opened = self.sidebar.tree.get(p).is_some_and(|b| b.note.is_empty()) || self.history.place == Place::Folder(p.into());
        let common = |up: &Path| up == self.home || self.sidebar.drives.get(up).is_some();
        opened || self.library.favorites.iter().any(|f| f == p) || !(self.sidebar.drives.get(p).is_some() || p == self.home || p.parent().is_none_or(common))
    }

    /// The folders that the system asks about, in which the person has opened one, here or in the tree.
    fn opened_of_those_it_asks_about(&self) -> HashSet<PathBuf> {
        let here = match &self.history.place { Place::Folder(p) => Some(p.as_path()), _ => None };
        let tree = self.sidebar.tree.iter().filter(|(_, b)| b.note.is_empty()).map(|(p, _)| p.as_path());
        here.into_iter().chain(tree).filter_map(|p| bridgecraft_core::access::asks_about(p, &self.home)).collect()
    }

    /// Whether the person has opened this folder or one inside it, here or in the tree.
    fn has_opened_in(&self, top: &Path) -> bool {
        matches!(&self.history.place, Place::Folder(p) if p.starts_with(top)) || self.sidebar.tree.iter().any(|(p, b)| b.note.is_empty() && p.starts_with(top))
    }

    /// The photos in a folder as far as they are known. Asks for them if they aren't, and it is `seen`.
    pub fn count_of(&mut self, p: &Path, seen: bool) -> Option<Count> {
        if !self.may_look_into(p) { return None }
        let tree = &mut self.sidebar.shown;
        if seen && tree.wanted.is_none() && (!tree.counts.contains_key(p) || tree.old.contains(p)) { tree.wanted = Some(p.into()) }
        tree.count(p)
    }

    /// Takes in what was counted, and goes on with the next. Once a frame.
    pub fn count_photos(&mut self) {
        let (hidden, version) = (self.look.hidden_files, self.sidebar.drives.version());
        let tree = &mut self.sidebar.shown;
        if tree.drives != version { tree.drives = version; tree.wilt() }
        // Nobody waits for it any more.
        if !std::mem::take(&mut tree.pointed) && tree.inside.as_ref().is_some_and(|i| i.2.is_none()) { tree.inside = None }
        if let Some(c) = tree.counting.take() {
            match c.task.answer.try_recv() {
                Err(TryRecvError::Empty) => tree.counting = Some(c),
                answer => {
                    if c.outdated { tree.old.insert(c.folder.clone()); } else { tree.old.remove(&c.folder); }
                    tree.counts.insert(c.folder.clone(), answer.unwrap_or(Count::Unreadable));
                    self.ctx.request_repaint();
                }
            }
        }
        let wanted = tree.wanted.take();
        if tree.counting.is_some() { return }
        let Some(p) = wanted else { return };
        let at = p.clone();
        let task = Task::new(&self.ctx, move |_| match folders::photos(&at, hidden) {
            Ok(n) => Count::Photos(n),
            Err(e) if e.kind() == ErrorKind::NotFound => Count::Gone,
            Err(_) => Count::Unreadable,
        });
        tree.counting = Some(Counting { folder: p, outdated: false, task });
    }

    /// What is said about a folder under the pointer.
    pub fn about_folder(&mut self, ui: &mut Ui, p: &Path) {
        ui.label(p.display().to_string());
        if let Some(d) = self.sidebar.drives.get(p) { ui.weak(crate::text::type_words(d.says())); }
        match self.count_of(p, true) {
            Some(Count::Photos(n)) => { ui.label(tn("{n} photo in this folder", "{n} photos in this folder", n)); }
            Some(Count::Gone) => { ui.label(t("This folder isn't there now. Its drive may not be connected")); return }
            Some(Count::Unreadable) | None => return,
        }
        // All of a drive, or of the person's own folder, would take long.
        if p == self.home || self.sidebar.drives.get(p).is_some() { return }
        let hidden = self.look.hidden_files;
        self.sidebar.shown.pointed = true;
        if self.sidebar.shown.inside.as_ref().is_none_or(|i| i.0 != p) {
            let at = p.to_path_buf();
            self.sidebar.shown.inside = Some((p.into(), Task::new(&self.ctx, move |stop| folders::photos_inside(&at, hidden, stop)), None));
        }
        let Some((_, task, all)) = &mut self.sidebar.shown.inside else { return };
        if let Ok(n) = task.answer.try_recv() { *all = n }
        match all { Some(n) => ui.label(tn("{n} photo with its subfolders", "{n} photos with its subfolders", *n)), None => ui.weak(t("Counting those in subfolders…")) };
    }
}
