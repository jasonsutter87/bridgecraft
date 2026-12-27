//! Reads and writes ratings, labels and keywords away from the window.
use crate::lang::t;
use bridgecraft_core::arranged;
use bridgecraft_core::background::{self, Next, Worker};
use bridgecraft_core::facts::{self, Facts};
use bridgecraft_core::entry::{self, Stamp};
use bridgecraft_core::meta::{self, Edit};
use bridgecraft_core::xmp::Tags;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};

/// Every read takes a ticket when it starts and every write when it ends, so
/// the higher ticket is the newer truth, in whatever order they arrive.
pub type Ticket = u64;

/// What to do to a file. All of it waits in one line, so that two never write one file at once.
pub enum Work { Edit(Edit), /** A quarter turn, to the right or else to the left. */ Turn(bool), /** The path is that of the folder. */ Arrange(Vec<PathBuf>) }

/// What was done.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Did { Read, Tagged, /** So its picture has to be made again. */ Turned, Arranged }

pub struct Done {
    pub path: PathBuf,
    pub ticket: Ticket,
    pub result: Result<Tags, String>,
    pub did: Did,
    /// The file before and after a write that worked.
    pub stamps: Option<(Stamp, Stamp)>,
}

/// Reads files in the background and sends the window what it finds.
#[derive(Clone)]
pub struct Reports { pub tags: mpsc::Sender<Done>, facts: mpsc::Sender<(PathBuf, Ticket, Facts)>, tickets: Arc<AtomicU64>, ctx: egui::Context }

impl Reports {
    fn ticket(&self) -> Ticket { self.tickets.fetch_add(1, Ordering::SeqCst) }
    pub fn repaint(&self) { self.ctx.request_repaint() }
    /// Whether the file could be read. If not, the window is only told on the last
    /// try, since the file may be halfway through a save.
    pub fn read_tags(&self, path: &Path, last_try: bool) -> bool {
        let ticket = self.ticket();
        let result = guarded(|| meta::read(path));
        let ok = result.is_ok();
        if ok || last_try {
            let _ = self.tags.send(Done { path: path.into(), ticket, result, did: Did::Read, stamps: None });
            self.repaint();
        }
        ok
    }
    pub fn read_facts(&self, path: &Path) {
        let ticket = self.ticket();
        // One strange file must not cost the rest theirs.
        let found = std::panic::catch_unwind(|| facts::read(path)).unwrap_or_default();
        let _ = self.facts.send((path.into(), ticket, found));
        self.repaint();
    }
}

/// One strange file must never stop the thread that reads or saves the others.
fn guarded<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_| Err(t("BridgeCraft couldn't make sense of this file").into()))
}

pub struct Tagger {
    edits: Option<mpsc::Sender<(PathBuf, Work)>>,
    writer: Option<Worker<()>>,
    pub reports: Reports,
    pub done: mpsc::Receiver<Done>,
    pub facts: mpsc::Receiver<(PathBuf, Ticket, Facts)>,
    reading: Arc<AtomicU64>,
    pub pending: usize,
}

impl Tagger {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, done) = mpsc::channel();
        let (facts_tx, facts) = mpsc::channel();
        let (edits, inbox) = mpsc::channel::<(PathBuf, Work)>();
        let reports = Reports { tags: tx, facts: facts_tx, tickets: Default::default(), ctx: ctx.clone() };
        let out = reports.clone();
        let writer = background::keep(move || {
            let (path, work) = match background::take(&inbox) { Ok(e) => e, Err(next) => return next };
            let before = entry::stamp(&path);
            let did = match work { Work::Edit(_) => Did::Tagged, Work::Turn(_) => Did::Turned, Work::Arrange(_) => Did::Arranged };
            let result = guarded(|| match work { Work::Edit(e) => meta::edit(&path, &[e]), Work::Turn(right) => meta::turn::turn(&path, right).and_then(|_| meta::read(&path)), Work::Arrange(all) => arranged::save(&path, &all).map(|_| Tags::default()).map_err(|e| e.to_string()) });
            // Its size, and for a RAW photo which way up it goes.
            if did == Did::Turned && result.is_ok() { out.read_facts(&path) }
            let stamps = if result.is_ok() { before.zip(entry::stamp(&path)) } else { None };
            let _ = out.tags.send(Done { path, ticket: out.ticket(), result, did, stamps });
            out.repaint();
            Next::Again
        });
        Tagger { edits: Some(edits), writer: Some(writer), reports, done, facts, reading: Default::default(), pending: 0 }
    }

    pub fn edit(&mut self, path: PathBuf, edit: Edit) { self.work(path, Work::Edit(edit)) }
    pub fn turn(&mut self, path: PathBuf, right: bool) { self.work(path, Work::Turn(right)) }
    pub fn arrange(&mut self, folder: PathBuf, order: Vec<PathBuf>) { self.work(folder, Work::Arrange(order)) }
    fn work(&mut self, path: PathBuf, work: Work) {
        if self.edits.as_ref().is_some_and(|e| e.send((path, work)).is_ok()) { self.pending += 1 }
    }

    /// Starts reading a folder's tags, then what the headers say. A newer call
    /// stops an older one.
    pub fn read(&self, paths: Vec<PathBuf>) {
        let mine = self.reading.fetch_add(1, Ordering::SeqCst) + 1;
        let (latest, reports) = (self.reading.clone(), self.reports.clone());
        let (mut tags, mut facts) = (paths.clone().into_iter(), paths.into_iter());
        background::keep(move || {
            if latest.load(Ordering::SeqCst) != mine { return Next::Stop }
            if let Some(path) = tags.next() { reports.read_tags(&path, true); return Next::Again }
            let Some(path) = facts.next() else { return Next::Stop };
            reports.read_facts(&path);
            Next::Again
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_panic_becomes_an_error() {
        assert_eq!(super::guarded(|| Ok(1)), Ok(1));
        assert!(super::guarded(|| -> Result<(), String> { panic!("on purpose, for a test") }).is_err());
    }
}
