//! Saves favorites and collections away from the window. A large library takes a while
//! to write, and another copy of BridgeCraft may be using it.
use bridgecraft_core::background::{self, Next, Worker};
use bridgecraft_core::library::Library;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

type Change = Box<dyn Fn(&mut Library) + Send>;

pub struct Saver { changes: Option<Sender<Change>>, worker: Option<Worker<()>>, saved: Receiver<Result<Library, String>>, pending: usize }

impl Saver {
    pub fn new(ctx: &egui::Context, file: PathBuf) -> Saver {
        let ((changes, inbox), (tell, saved), ctx) = (mpsc::channel::<Change>(), mpsc::channel(), ctx.clone());
        let worker = background::keep(move || {
            let change = match background::take(&inbox) { Ok(c) => c, Err(next) => return next };
            let _ = tell.send(Library::update(&file, change));
            ctx.request_repaint();
            Next::Again
        });
        Saver { changes: Some(changes), worker: Some(worker), saved, pending: 0 }
    }

    pub fn save(&mut self, change: Change) { if self.changes.as_ref().is_some_and(|c| c.send(change).is_ok()) { self.pending += 1 } }

    /// The library once all changes so far are in it, with those of other copies, or why
    /// one couldn't be saved.
    pub fn saved(&mut self, wait: Duration) -> Option<Result<Library, String>> {
        while self.pending > 0 {
            let library = background::wait(&self.saved, wait).ok()?;
            self.pending -= 1;
            if self.pending == 0 || library.is_err() { return Some(library) }
        }
        None
    }
}

impl Drop for Saver {
    /// Finishes before the app closes.
    fn drop(&mut self) {
        self.changes = None;
        if let Some(w) = self.worker.take() { let _ = w.join(); }
    }
}
