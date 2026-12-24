//! Reads and writes ratings, labels and keywords away from the window.
use bridgecraft_core::facts::{self, Facts};
use bridgecraft_core::{meta, xmp::{Change, Tags}};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;

#[derive(Clone, Debug)]
pub enum Edit { Rating(i8), Label(String), AddKeyword(String), RemoveKeyword(String) }

pub struct Done { pub path: PathBuf, pub wrote: bool, pub result: Result<Tags, String> }

pub struct Tagger {
    edits: Option<mpsc::Sender<(PathBuf, Edit)>>,
    writer: Option<JoinHandle<()>>,
    tx: mpsc::Sender<Done>,
    pub done: mpsc::Receiver<Done>,
    facts_tx: mpsc::Sender<(PathBuf, Facts)>,
    pub facts: mpsc::Receiver<(PathBuf, Facts)>,
    ctx: egui::Context,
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
        let (out, repaint) = (tx.clone(), ctx.clone());
        let writer = std::thread::spawn(move || {
            for (path, edit) in inbox {
                let result = apply(&path, edit);
                let _ = out.send(Done { path, wrote: true, result });
                repaint.request_repaint();
            }
        });
        Tagger { edits: Some(edits), writer: Some(writer), tx, done, facts_tx, facts, ctx: ctx.clone(), reading: Default::default(), pending: 0 }
    }

    pub fn edit(&mut self, path: PathBuf, edit: Edit) {
        if self.edits.as_ref().is_some_and(|e| e.send((path, edit)).is_ok()) { self.pending += 1 }
    }

    /// Starts reading a folder's tags, then what the headers say. A newer call
    /// stops an older one.
    pub fn read(&self, paths: Vec<PathBuf>) {
        let mine = self.reading.fetch_add(1, Ordering::SeqCst) + 1;
        let (latest, tx, facts, ctx) = (self.reading.clone(), self.tx.clone(), self.facts_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            for path in &paths {
                if latest.load(Ordering::SeqCst) != mine { return }
                let result = meta::read(path);
                if tx.send(Done { path: path.clone(), wrote: false, result }).is_err() { return }
                ctx.request_repaint();
            }
            for path in paths {
                if latest.load(Ordering::SeqCst) != mine { return }
                // One strange file must not cost the rest theirs.
                let found = std::panic::catch_unwind(|| facts::read(&path)).unwrap_or_default();
                if facts.send((path, found)).is_err() { return }
                ctx.request_repaint();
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
