//! The catalog in the window: the folders that someone picked for it, whether their drives are there,
//! and all of their files in one place. `core` has what is saved, and how it is compared with the disk.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::lang::{t, tn};
use crate::text::{file_name, size_words};
use crate::theme::color;
use crate::tr;
use bridgecraft_core::background;
use bridgecraft_core::catalog::{self as core, inside, is_within, Check, Move, Progress, Record, Shelves, Top, Went};
use bridgecraft_core::clock::Instant;
use bridgecraft_core::disk;
use bridgecraft_core::entry::{Entry, Stamp};
use bridgecraft_core::facts::Facts;
use bridgecraft_core::icons::Session;
use bridgecraft_core::kept::Kept;
use bridgecraft_core::library::Place;
use bridgecraft_core::pictures::{self, Ours};
use bridgecraft_core::rename::Step;
use bridgecraft_core::xmp::Tags;
use eframe::egui::{self, Ui};
use image::RgbaImage;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The size of the small pictures. Searching by what's in photos looks at the same.
const SIDE: u32 = 360;
/// How often to look whether a drive came or went.
const LOOK_EVERY: Duration = Duration::from_secs(4);
/// How long to wait when another window compares the same folder.
const ASK_AGAIN: Duration = Duration::from_secs(60);
/// While files are read, what is known by then is shown this often.
const SHOW_EVERY: Duration = Duration::from_secs(3);

/// What can be done with the catalog.
pub enum Do {
    Add(PathBuf), Check, Stop, Remove(String),
    /// The picked folder is the open one now, since its drive has another place.
    Moved(String),
    /// The files that look like those of another drive are the right ones.
    Sure(String),
}

/// Whether the files of a picked folder can be reached.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Here { /** Not looked yet. */ Unknown, Yes, Away, /** Other files are in its place. */ Strange }

struct Shown { top: Top, shelves: Arc<Shelves>, here: Here, /** Someone is looking whether it is there. */ asked: bool, /** When another window was found comparing it. */ busy: Option<Instant> }

impl Shown {
    fn is_offline(&self) -> bool { self.here != Here::Yes }
    fn files(&self) -> usize { self.shelves.values().map(Vec::len).sum() }
    fn bytes(&self) -> u64 { self.shelves.values().flatten().map(Record::size).sum() }
    /// Some of what is right inside. If none of it is there, neither is the drive.
    fn samples(&self) -> Vec<PathBuf> {
        const MOST: usize = 20;
        let files = self.shelves.get("").into_iter().flatten().map(|r| r.name.as_str());
        let folders = self.shelves.keys().filter_map(|f| f.split('/').next()).filter(|f| !f.is_empty());
        folders.chain(files).collect::<BTreeSet<_>>().into_iter().take(MOST).map(|n| self.top.path.join(n)).collect()
    }
    fn find(&mut self, p: &Path) -> Option<&mut Record> {
        let folder = inside(&self.top.path, p.parent()?)?;
        let name = p.file_name()?.to_str()?;
        Arc::make_mut(&mut self.shelves).get_mut(&folder)?.iter_mut().find(|r| r.name == name)
    }
}

/// What the threads say. The text is which picked folder it is about.
enum News { Shelves(String, Shelves), Here(String, Here), Went(String, Result<Went, String>) }

/// A comparison with the disk that is going on. It ends when this is dropped.
struct Checking { id: String, stop: Arc<AtomicBool>, progress: Arc<Mutex<Progress>> }
impl Drop for Checking { fn drop(&mut self) { self.stop.store(true, SeqCst) } }

/// Files as the catalog knows them, ready to be shown.
#[derive(Default)]
pub struct Listed { entries: Vec<Entry>, tags: HashMap<PathBuf, Tags>, facts: HashMap<PathBuf, Facts>, pictures: HashMap<PathBuf, PathBuf> }

pub struct Catalog {
    ctx: egui::Context,
    store: core::Catalog,
    all: Vec<Shown>,
    send: Sender<News>,
    news: Receiver<News>,
    looked: Option<Instant>,
    checking: Option<Checking>,
    /// To be compared next, and whether someone said that the files are the right ones.
    waiting: VecDeque<(String, bool)>,
    /// The small pictures of the files that are shown.
    pictures: HashMap<PathBuf, PathBuf>,
    /// Goes up when there is something new to show, and which one is shown.
    version: u64,
    shown: u64,
    /// When all files were shown last, and how long that took.
    showed: Option<(Instant, Duration)>,
    /// Which picked folder waits for a yes before it is taken out.
    sure: Option<String>,
    problem: String,
    /// Our own changes of tags, by picked folder and the folder in it, and whether some are being saved.
    unsaved: HashMap<(String, String), Vec<Record>>,
    saving: Arc<AtomicBool>,
}

/// Whether a picked folder is there, going by a few of the things that should be in it. A drive that isn't
/// connected can leave an empty folder behind.
fn look_at(top: &Path, some: &[PathBuf]) -> Here {
    let Ok(mut all) = disk::read_dir(top) else { return Here::Away };
    if some.is_empty() || some.iter().any(|p| disk::there_is(p)) { return Here::Yes }
    if all.next().is_some() { Here::Strange } else { Here::Away }
}

/// A small picture of a file: one that was kept, or else a new one.
pub fn small_picture(kept: Option<&Kept>, session: &mut Option<Session>, path: &Path) -> Option<RgbaImage> {
    if let Some(i) = kept.and_then(|k| k.get(path, SIDE)) { return Some(i) }
    match catch_unwind(|| pictures::decode_ourselves(path, SIDE)).ok()? {
        Ours::Done(i) => i,
        Ours::AskSystem => {
            let session = session.get_or_insert_with(Session::start);
            catch_unwind(AssertUnwindSafe(|| pictures::decode_by_system(session, path, SIDE))).ok()?
        }
    }
}

impl Catalog {
    pub fn new(ctx: &egui::Context, config: &Path) -> Catalog {
        let store = core::Catalog::new(config.join("catalog"));
        let (send, news) = mpsc::channel();
        let (tops, problem) = store.tops().map_or_else(|e| (vec![], e), |all| (all, String::new()));
        let all = tops.into_iter().map(|top| Shown { top, shelves: Arc::default(), here: Here::Unknown, asked: false, busy: None }).collect();
        let c = Catalog { ctx: ctx.clone(), store, all, send, news, looked: None, checking: None, waiting: VecDeque::new(), pictures: HashMap::new(), version: 0, shown: 0, showed: None, sure: None, problem, unsaved: HashMap::new(), saving: Arc::default() };
        for s in &c.all { c.read(&s.top.id) }
        c
    }

    pub fn is_empty(&self) -> bool { self.all.is_empty() }
    pub fn tops(&self) -> impl Iterator<Item = &Path> { self.all.iter().map(|s| s.top.path.as_path()) }
    pub fn files(&self) -> usize { self.all.iter().map(Shown::files).sum() }
    /// Whether a folder is one of the picked ones, or in one.
    pub fn has(&self, p: &Path) -> bool { self.tops().any(|t| p.starts_with(t)) }
    #[cfg(test)]
    pub fn here(&self, p: &Path) -> Option<Here> { self.all.iter().find(|s| s.top.path == p).map(|s| s.here) }
    #[cfg(test)]
    pub fn is_busy(&self) -> bool { self.checking.is_some() || !self.waiting.is_empty() || !self.unsaved.is_empty() || self.saving.load(SeqCst) || self.all.iter().any(|s| s.here == Here::Unknown) }
    /// Looks for drives now, and not in a few seconds.
    pub fn look_now(&mut self) { self.looked = None }
    pub fn picture(&self, p: &Path) -> Option<&PathBuf> { self.pictures.get(p) }

    /// Reads what was saved about a picked folder.
    fn read(&self, id: &str) {
        let (id, store, send, ctx) = (id.to_owned(), self.store.clone(), self.send.clone(), self.ctx.clone());
        background::once("catalog", move || { let all = store.shelves(&id); let _ = send.send(News::Shelves(id, all)); ctx.request_repaint() });
    }

    /// Asks for each picked folder whether it is there. A drive that doesn't answer only holds up its own.
    fn look(&mut self) {
        if self.all.is_empty() { return }
        self.ctx.request_repaint_after(LOOK_EVERY);
        if self.looked.is_some_and(|l| l.elapsed() < LOOK_EVERY) { return }
        self.looked = Some(Instant::now());
        let again: Vec<String> = self.all.iter_mut().filter(|s| s.busy.is_some_and(|b| b.elapsed() > ASK_AGAIN)).map(|s| { s.busy = None; s.top.id.clone() }).collect();
        for id in again { self.queue(&id, false) }
        for s in self.all.iter_mut().filter(|s| !s.asked) {
            s.asked = true;
            let (id, top, some, send, ctx) = (s.top.id.clone(), s.top.path.clone(), s.samples(), self.send.clone(), self.ctx.clone());
            background::once("catalog", move || {
                let here = look_at(&top, &some);
                let _ = send.send(News::Here(id, here));
                ctx.request_repaint()
            });
        }
    }

    fn take_here(&mut self, id: &str, here: Here) {
        let Some(s) = self.all.iter_mut().find(|s| s.top.id == id) else { return };
        s.asked = false;
        // That other files are there was found out by a closer look than this one.
        if here == s.here || (here, s.here) == (Here::Yes, Here::Strange) { return }
        s.here = here;
        self.version += 1;
        // It just came, so something may be new. If it looks like another drive, a closer look says whether it is.
        if here != Here::Away { self.queue(id, false) }
    }

    fn queue(&mut self, id: &str, sure: bool) {
        if self.waiting.iter().any(|w| w.0 == id && w.1 >= sure) { return }
        self.waiting.push_back((id.into(), sure));
    }
    pub fn check_all(&mut self) {
        self.look_now();
        for id in self.all.iter().filter(|s| s.here == Here::Yes).map(|s| s.top.id.clone()).collect::<Vec<_>>() { self.queue(&id, false) }
    }
    fn stop(&mut self) { self.waiting.clear(); if let Some(c) = &self.checking { c.stop.store(true, SeqCst) } }

    /// Compares the next picked folder with the disk, one at a time.
    fn check_next(&mut self, kept: &Option<Arc<Kept>>) {
        if self.checking.is_some() { return }
        let Some((id, sure)) = self.waiting.pop_front() else { return };
        let Some(top) = self.all.iter().find(|s| s.top.id == id).map(|s| s.top.clone()) else { return };
        let (stop, progress) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Progress::default())));
        let (store, send, ctx, kept, halt, tell) = (self.store.clone(), self.send.clone(), self.ctx.clone(), kept.clone(), stop.clone(), progress.clone());
        self.checking = Some(Checking { id: id.clone(), stop, progress });
        let started = background::once("catalog", move || {
            let (mut session, mut told) = (None, (Instant::now(), 0));
            let went = Check { catalog: &store, top: &top, stop: &halt, sure }.run(&mut |p| small_picture(kept.as_deref(), &mut session, p), &mut |p| {
                *tell.lock().unwrap() = p;
                ctx.request_repaint_after(Duration::from_millis(100));
                if p.saved > told.1 && told.0.elapsed() > SHOW_EVERY { told = (Instant::now(), p.saved); let _ = send.send(News::Shelves(top.id.clone(), store.shelves(&top.id))); }
            });
            let _ = send.send(News::Shelves(top.id.clone(), store.shelves(&top.id)));
            let _ = send.send(News::Went(top.id.clone(), went.map_err(|e| e.to_string())));
            ctx.request_repaint();
        });
        if !started { self.checking = None }
    }

    /// Takes in how a comparison went, and says which files moved.
    fn take_went(&mut self, id: &str, went: Result<Went, String>) -> Vec<Move> {
        if self.checking.as_ref().is_some_and(|c| c.id == id) { self.checking = None }
        // It was taken out while it was being read, which may have saved something after that.
        if self.all.iter().all(|s| s.top.id != id) { let _ = self.store.remove(id); return vec![] }
        if let (Some(s), Ok(Went::Busy)) = (self.all.iter_mut().find(|s| s.top.id == id), &went) { s.busy = Some(Instant::now()) }
        let here = match &went { Ok(Went::Away) => Some(Here::Away), Ok(Went::Strange) => Some(Here::Strange), Ok(Went::Checked(_)) => Some(Here::Yes), _ => None };
        if let (Some(s), Some(here)) = (self.all.iter_mut().find(|s| s.top.id == id), here) { if s.here != here { s.here = here; self.version += 1 } }
        match went {
            Ok(Went::Checked(moves)) => { self.problem.clear(); moves }
            Err(e) => { self.problem = tr!("The catalog couldn't be saved: {why}", why = e); vec![] }
            _ => vec![],
        }
    }

    /// Files as they are known, of those folders that `wanted` lets through.
    fn list<'a>(&self, all: impl Iterator<Item = &'a Shown>, wanted: impl Fn(&Shown, &str) -> bool) -> Listed {
        let mut out = Listed::default();
        for s in all {
            for (folder, files) in s.shelves.iter().filter(|(f, _)| wanted(s, f)) {
                let dir = core::place(&s.top.path, folder);
                for r in files {
                    let e = r.entry(&dir, s.is_offline());
                    out.tags.insert(e.path.clone(), r.tags());
                    out.facts.insert(e.path.clone(), r.facts());
                    out.pictures.extend(self.store.picture(&s.top.id, r).map(|p| (e.path.clone(), p)));
                    out.entries.push(e);
                }
            }
        }
        out
    }

    /// The picked folder that `p` is in, if it is offline and something is known about `p`, and where in it that is.
    fn offline_with(&self, p: &Path) -> Option<(&Shown, String)> {
        let s = self.all.iter().find(|s| p.starts_with(&s.top.path)).filter(|s| s.here == Here::Away)?;
        let at = inside(&s.top.path, p)?;
        s.shelves.keys().any(|f| is_within(f, &at)).then_some((s, at))
    }
    /// The folders in one that is offline.
    pub fn folders_in(&self, p: &Path) -> Option<Vec<PathBuf>> {
        let (s, at) = self.offline_with(p)?;
        let names: BTreeSet<&str> = s.shelves.keys().filter(|f| is_within(f, &at)).filter_map(|f| f[at.len()..].trim_start_matches('/').split('/').next()).filter(|n| !n.is_empty()).collect();
        let mut all: Vec<PathBuf> = names.into_iter().map(|n| p.join(n)).collect();
        all.sort_by(|a, b| bridgecraft_core::entry::natural(&file_name(a), &file_name(b)));
        Some(all)
    }
    /// What is in a folder that is offline, or in all folders inside it as well.
    pub fn in_folder(&self, p: &Path, deep: bool) -> Option<Listed> {
        let (s, at) = self.offline_with(p)?;
        let mut out = self.list(std::iter::once(s), |_, f| if deep { is_within(f, &at) } else { f == at });
        if !deep { out.entries.extend(self.folders_in(p)?.into_iter().map(core::offline_folder)) }
        Some(out)
    }

    /// Our own change of a file's tags. It is saved here too, so that nothing has to be read again.
    pub fn tagged(&mut self, p: &Path, tags: &Tags, before: Stamp, now: Stamp) {
        for s in self.all.iter_mut().filter(|s| p.starts_with(&s.top.path)) {
            let id = s.top.id.clone();
            // One that someone else changed before that has a new picture too, so the next check has to read it.
            let Some(r) = s.find(p).filter(|r| r.stamp() == before) else { continue };
            r.retag(tags, Some(now));
            let r = r.clone();
            if let Some(folder) = p.parent().and_then(|d| inside(&s.top.path, d)) { self.unsaved.entry((id, folder)).or_default().push(r) }
        }
    }
    /// Saves the changes that came in since the last time, all in one go.
    fn save_changes(&mut self) {
        if self.unsaved.is_empty() || self.saving.swap(true, SeqCst) { return }
        let (all, store, saving, ctx) = (std::mem::take(&mut self.unsaved), self.store.clone(), self.saving.clone(), self.ctx.clone());
        let started = background::once("catalog", move || {
            for ((id, folder), files) in all { store.keep(&id, &folder, &files) }
            saving.store(false, SeqCst);
            ctx.request_repaint();
        });
        if !started { self.saving.store(false, SeqCst) }
    }
    /// Files went elsewhere or to the trash. The disk says where, but until then they aren't shown where they were.
    pub fn gone(&mut self, files: &[PathBuf]) {
        let mut ids = vec![];
        for s in &mut self.all {
            let here: Vec<&PathBuf> = files.iter().filter(|f| f.starts_with(&s.top.path)).collect();
            if here.is_empty() { continue }
            for p in here {
                let (Some(folder), Some(name)) = (p.parent().and_then(|d| inside(&s.top.path, d)), p.file_name().and_then(|n| n.to_str())) else { continue };
                if let Some(all) = Arc::make_mut(&mut s.shelves).get_mut(&folder) { all.retain(|r| r.name != name) }
            }
            ids.push(s.top.id.clone());
        }
        for id in ids { self.version += 1; self.queue(&id, false) }
    }
    /// The same after a rename, and where the files are now may be in a picked folder too.
    pub fn follow(&mut self, steps: &[Step]) {
        self.gone(&steps.iter().map(|s| s.from.clone()).collect::<Vec<_>>());
        let ids: Vec<String> = self.all.iter().filter(|s| steps.iter().any(|step| step.to.starts_with(&s.top.path))).map(|s| s.top.id.clone()).collect();
        for id in ids { self.queue(&id, false) }
    }

    fn add(&mut self, p: &Path) -> Result<(), String> {
        let top = self.store.add(p)?;
        self.queue(&top.id, false);
        self.all.push(Shown { top, shelves: Arc::default(), here: Here::Yes, asked: false, busy: None });
        self.version += 1;
        Ok(())
    }
    fn remove(&mut self, id: &str) -> Result<(), String> {
        self.halt(id);
        self.waiting.retain(|w| w.0 != id);
        self.store.remove(id)?;
        self.all.retain(|s| s.top.id != id);
        self.version += 1;
        Ok(())
    }
    /// Lets the comparison of one folder end soon. The next begins after that.
    fn halt(&self, id: &str) { if let Some(c) = self.checking.as_ref().filter(|c| c.id == id) { c.stop.store(true, SeqCst) } }
    /// Says from where to where each file went.
    fn relink(&mut self, id: &str, to: &Path) -> Result<Vec<Move>, String> {
        self.halt(id);
        self.store.relink(id, to)?;
        let Some(s) = self.all.iter_mut().find(|s| s.top.id == id) else { return Ok(vec![]) };
        let from = std::mem::replace(&mut s.top.path, to.into());
        s.here = Here::Yes;
        let moves = s.shelves.iter().flat_map(|(f, all)| { let (a, b) = (core::place(&from, f), core::place(to, f)); all.iter().map(move |r| Move { from: a.join(&r.name), to: b.join(&r.name), stamp: r.stamp() }) }).collect();
        self.version += 1;
        self.queue(id, false);
        Ok(moves)
    }

    fn state_words(&self, id: &str, here: Here) -> String {
        match (self.checking.as_ref().filter(|c| c.id == id).map(|c| *c.progress.lock().unwrap()), here) {
            (Some(p), _) if p.all > 0 => tr!("Reading {done} of {all}", done = p.done, all = p.all),
            (Some(_), _) => t("Looking for changes").into(),
            (_, Here::Yes) => t("Connected").into(),
            (_, Here::Unknown) => String::new(),
            (_, Here::Away) => t("Offline").into(),
            (_, Here::Strange) => t("There are other files in its place, as if it were another drive.").into(),
        }
    }

    /// How far it is, for the bar at the bottom.
    pub fn words(&self) -> Option<String> {
        let p = *self.checking.as_ref()?.progress.lock().unwrap();
        (p.all > 0).then(|| tr!("Adding to the catalog: {done} of {all}.", done = p.done, all = p.all))
    }
}

impl Bridge {
    pub fn at_catalog(&self) -> bool { self.history.place == Place::Catalog }
    /// Whether something that is selected can't be reached now.
    pub fn any_offline(&self) -> bool { self.files.selection().any(|e| e.offline) }

    /// Once a frame: takes in what the threads found, and gives them their next work.
    pub fn collect_catalog(&mut self) {
        while let Ok(n) = self.catalog.news.try_recv() {
            match n {
                News::Shelves(id, all) => if let Some(s) = self.catalog.all.iter_mut().find(|s| s.top.id == id) { if *s.shelves != all { s.shelves = Arc::new(all); self.catalog.version += 1 } },
                News::Here(id, here) => self.catalog.take_here(&id, here),
                News::Went(id, went) => { let moves = self.catalog.take_went(&id, went); self.sight_moved(moves) }
            }
        }
        self.catalog.save_changes();
        self.catalog.look();
        self.catalog.check_next(&self.thumbs.kept);
        // With many files, showing them takes a moment, so it leaves the window some time in between.
        const REST: u32 = 10;
        if self.catalog.shown == self.catalog.version { return }
        if let Some((since, took)) = self.catalog.showed.filter(|(since, took)| since.elapsed() < *took * REST) { return self.ctx.request_repaint_after((took * REST).saturating_sub(since.elapsed())) }
        self.catalog.shown = self.catalog.version;
        if self.at_catalog() { return self.show_catalog() }
        // The drive of the open folder came back or went, or more is known about it.
        let Place::Folder(p) = &self.history.place else { return };
        let known = self.catalog.offline_with(p).is_some();
        if known != self.open.from_catalog && self.open.opening.is_none() { self.load() }
    }

    /// All files of all picked folders.
    pub fn show_catalog(&mut self) {
        let start = Instant::now();
        self.catalog.shown = self.catalog.version;
        self.watcher.rest();
        let all = self.catalog.list(self.catalog.all.iter(), |_, _| true);
        self.show_listed(all);
        self.catalog.showed = Some((Instant::now(), start.elapsed()));
    }
    /// Shows files with what the catalog knows about them. Nothing is read for that.
    pub fn show_listed(&mut self, all: Listed) {
        self.remote.moved_on();
        self.catalog.pictures = all.pictures;
        self.files.know(all.tags, all.facts);
        self.files.replace(all.entries);
        self.open.now_listed(self.history.place.clone());
        self.keep_reviewing();
    }

    /// Selected files that can't be reached can't be changed or opened either. Says so.
    pub fn refuse_offline(&mut self) -> bool {
        let n = self.files.selection().filter(|e| e.offline && e.kind != bridgecraft_core::entry::Kind::Folder).count();
        if n > 0 { self.message = tn("{n} file is offline. Connect its drive first", "{n} files are offline. Connect their drive first", n) }
        n > 0
    }

    pub fn ask_catalog(&mut self) {
        (self.catalog.sure, self.forms.dialog) = (None, Dialog::Catalog);
        self.catalog.look_now();
    }
    pub fn change_catalog(&mut self, what: Do) {
        self.catalog.sure = None;
        let went = match what {
            Do::Check => { self.catalog.check_all(); Ok(()) }
            Do::Stop => { self.catalog.stop(); Ok(()) }
            Do::Sure(id) => { self.catalog.queue(&id, true); Ok(()) }
            Do::Add(p) => { let went = self.catalog.add(&p); if went.is_ok() { self.message = tr!("{folder} is being added to the catalog", folder = file_name(&p)) } went }
            Do::Remove(id) => self.catalog.remove(&id),
            Do::Moved(id) => match self.history.place.clone() { Place::Folder(p) => self.catalog.relink(&id, &p).map(|moves| self.sight_moved(moves)), _ => Ok(()) },
        };
        self.catalog.problem = went.err().map_or(String::new(), |e| tr!("Couldn't change the catalog: {why}", why = e));
        if self.forms.dialog != Dialog::Catalog && !self.catalog.problem.is_empty() { self.message.clone_from(&self.catalog.problem) }
        if self.at_catalog() && self.catalog.is_empty() { self.act(Act::Go(Place::Folder(self.home.clone()))) }
    }

    pub fn catalog_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const TALLEST: f32 = 300.0;
        ui.label(t("The catalog remembers what is in the folders you pick, with small pictures. You can look through them, search and filter while their drive isn't connected."));
        ui.add_space(4.0);
        ui.weak(t("It stays on this computer. Your files stay where they are, and the catalog changes nothing in them."));
        ui.separator();
        egui::ScrollArea::vertical().max_height(TALLEST).auto_shrink([false, true]).show(ui, |ui| for i in 0..self.catalog.all.len() { self.top_row(ui, i, acts); ui.separator(); });
        self.add_row(ui, acts);
        if !self.catalog.problem.is_empty() { ui.colored_label(color::REJECTED, &self.catalog.problem); }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let some = !self.catalog.is_empty();
            if ui.add_enabled(some, egui::Button::new(t("Show all files"))).clicked() { acts.push(Act::Go(Place::Catalog)); acts.push(Act::Ask(Dialog::None)) }
            if self.catalog.checking.is_some() { if ui.button(t("Stop")).clicked() { acts.push(Act::Catalog(Do::Stop)) } }
            else if ui.add_enabled(some, egui::Button::new(t("Look for changes"))).clicked() { acts.push(Act::Catalog(Do::Check)) }
            if ui.button(t("Close")).clicked() { acts.push(Act::Ask(Dialog::None)) }
        });
    }

    /// The open folder, if it can be picked.
    fn add_row(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        match &self.history.place {
            Place::Folder(p) if self.catalog.has(p) => {}
            Place::Folder(p) if self.can_add_folder() => if ui.button(tr!("Add “{folder}”", folder = file_name(p))).clicked() { acts.push(Act::Catalog(Do::Add(p.clone()))) },
            _ => { ui.weak(t("To add a folder, open it first.")); }
        }
    }

    /// One picked folder: how much is in it, whether it is there, and what to do about it.
    fn top_row(&mut self, ui: &mut Ui, i: usize, acts: &mut Vec<Act>) {
        let s = &self.catalog.all[i];
        let (id, here, path, size) = (s.top.id.clone(), s.here, s.top.path.clone(), format!("{}, {}", tn("{n} file", "{n} files", s.files()), size_words(s.bytes())));
        let name = file_name(&path);
        ui.push_id(&id, |ui| {
            ui.horizontal(|ui| {
                if ui.link(egui::RichText::new(&name).strong()).clicked() { acts.push(Act::Go(Place::Folder(path.clone()))); acts.push(Act::Ask(Dialog::None)) }
                ui.add(egui::Label::new(egui::RichText::new(path.display().to_string()).weak()).truncate());
            });
            ui.label(format!("{size}. {}", self.catalog.state_words(&id, here)));
            if self.catalog.sure.as_deref() == Some(&id) { self.ask_take_out(ui, id.clone(), &name, acts) } else { self.top_buttons(ui, id.clone(), here, acts) }
        });
    }
    fn ask_take_out(&mut self, ui: &mut Ui, id: String, name: &str, acts: &mut Vec<Act>) {
        ui.label(tr!("Take {folder} out of the catalog? Its files stay as they are.", folder = name));
        ui.horizontal(|ui| {
            if ui.button(t("Yes, take it out")).clicked() { acts.push(Act::Catalog(Do::Remove(id))) }
            if ui.button(t("No")).clicked() { self.catalog.sure = None }
        });
    }
    fn top_buttons(&mut self, ui: &mut Ui, id: String, here: Here, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            if ui.button(t("Take out…")).clicked() { self.catalog.sure = Some(id.clone()) }
            if here == Here::Strange && ui.button(t("They are the right ones")).clicked() { acts.push(Act::Catalog(Do::Sure(id.clone()))) }
            let Place::Folder(p) = &self.history.place else { return };
            if !matches!(here, Here::Away | Here::Strange) || self.open.from_catalog || self.catalog.has(p) { return }
            if ui.button(tr!("It is “{folder}” now", folder = file_name(p))).on_hover_text(t("For when its drive or folder is in another place now")).clicked() { acts.push(Act::Catalog(Do::Moved(id))) }
        });
    }
}
