//! Reads and writes ratings, labels and keywords away from the window.
use bridgecraft_core::facts::{self, Facts};
use bridgecraft_core::entry::{self, Stamp};
use bridgecraft_core::{meta, xmp::{Change, Tags}};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;

#[derive(Clone, Debug)]
pub enum Edit { Rating(i8), Label(String), AddKeyword(String), RemoveKeyword(String) }

/// Every read takes a ticket when it starts and every write when it ends, so
/// the higher ticket is the newer truth, in whatever order they arrive.
pub type Ticket = u64;

pub struct Done {
    pub path: PathBuf,
    pub ticket: Ticket,
    pub result: Result<Tags, String>,
    /// Only for our own edits.
    pub wrote: bool,
    /// The file before and after a write that worked.
    pub stamps: Option<(Stamp, Stamp)>,
}

/// Reads files in the background and sends the window what it finds.
#[derive(Clone)]
pub struct Reports { pub tags: mpsc::Sender<Done>, facts: mpsc::Sender<(PathBuf, Ticket, Facts)>, tickets: Arc<AtomicU64>, ctx: egui::Context }

impl Reports {
    fn ticket(&self) -> Ticket { self.tickets.fetch_add(1, Ordering::SeqCst) }
    pub fn repaint(&self) { self.ctx.request_repaint() }
    /// False if the file can't be read, which the window isn't told.
    pub fn read_tags(&self, path: &Path) -> bool {
        let ticket = self.ticket();
        let Ok(tags) = meta::read(path) else { return false };
        let _ = self.tags.send(Done { path: path.into(), ticket, result: Ok(tags), wrote: false, stamps: None });
        self.repaint();
        true
    }
    pub fn read_facts(&self, path: &Path) {
        let ticket = self.ticket();
        // One strange file must not cost the rest theirs.
        let found = std::panic::catch_unwind(|| facts::read(path)).unwrap_or_default();
        let _ = self.facts.send((path.into(), ticket, found));
        self.repaint();
    }
}

pub struct Tagger {
    edits: Option<mpsc::Sender<(PathBuf, Edit)>>,
    writer: Option<JoinHandle<()>>,
    pub reports: Reports,
    pub done: mpsc::Receiver<Done>,
    pub facts: mpsc::Receiver<(PathBuf, Ticket, Facts)>,
    reading: Arc<AtomicU64>,
    pub pending: usize,
}

/// Reads the file's current tags first, so an edit never undoes another app's.
fn apply(path: &Path, edit: Edit) -> Result<Tags, String> {
    let mut t = meta::read(path)?;
    let mut c = Change::default();
    match edit {
        Edit::Rating(r) => { t.rating = r; c.rating = Some(r) }
        Edit::Label(l) => { t.label = l.clone(); c.label = Some(l) }
        Edit::AddKeyword(k) => {
            if t.keywords.contains(&k) { return Ok(t) }
            t.keywords.push(k);
            c.keywords = Some(t.keywords.clone());
        }
        Edit::RemoveKeyword(k) => { t.keywords.retain(|x| *x != k); c.keywords = Some(t.keywords.clone()) }
    }
    meta::write(path, &c)?;
    Ok(t)
}

impl Tagger {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, done) = mpsc::channel();
        let (facts_tx, facts) = mpsc::channel();
        let (edits, inbox) = mpsc::channel::<(PathBuf, Edit)>();
        let reports = Reports { tags: tx, facts: facts_tx, tickets: Default::default(), ctx: ctx.clone() };
        let out = reports.clone();
        let writer = std::thread::spawn(move || {
            for (path, edit) in inbox {
                let before = entry::stamp(&path);
                let result = apply(&path, edit);
                let stamps = if result.is_ok() { before.zip(entry::stamp(&path)) } else { None };
                let _ = out.tags.send(Done { path, ticket: out.ticket(), result, wrote: true, stamps });
                out.repaint();
            }
        });
        Tagger { edits: Some(edits), writer: Some(writer), reports, done, facts, reading: Default::default(), pending: 0 }
    }

    pub fn edit(&mut self, path: PathBuf, edit: Edit) {
        if self.edits.as_ref().is_some_and(|e| e.send((path, edit)).is_ok()) { self.pending += 1 }
    }

    /// Starts reading a folder's tags, then what the headers say. A newer call
    /// stops an older one.
    pub fn read(&self, paths: Vec<PathBuf>) {
        let mine = self.reading.fetch_add(1, Ordering::SeqCst) + 1;
        let (latest, reports) = (self.reading.clone(), self.reports.clone());
        std::thread::spawn(move || {
            for path in &paths {
                if latest.load(Ordering::SeqCst) != mine { return }
                reports.read_tags(path);
            }
            for path in paths {
                if latest.load(Ordering::SeqCst) != mine { return }
                reports.read_facts(&path);
            }
        });
    }
}

impl Drop for Tagger {
    /// Finishes queued writes before the app closes.
    fn drop(&mut self) {
        self.edits = None;
        if let Some(w) = self.writer.take() { let _ = w.join(); }
    }
}
