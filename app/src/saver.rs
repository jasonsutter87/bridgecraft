//! Saves favorites and collections away from the window. A large library takes a while
//! to write, and another copy of BridgeCraft may be using it. A change that couldn't be
//! saved is made again together with the next one, and a last time before the app closes.
use crate::lang::t;
use crate::tr;
use bridgecraft_core::background::{self, Next, Worker};
use bridgecraft_core::clock::Instant;
use bridgecraft_core::library::{Library, PATIENCE};
use bridgecraft_core::{disk, fsutil};
use eframe::egui;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

type Change = Box<dyn Fn(&mut Library) + Send>;
/// How many changes this is about, and the library with all of them in it.
type Saved = (usize, Result<Library, String>);

/// Favorites, collections and the like: here, and in the saved file. It reads as a `Library`,
/// and only `change` and `collect` write it, so that no change is left unsaved.
pub struct SavedLibrary {
    library: Library,
    /// None when the saved library can't be read, so that it is never written over.
    saver: Option<Saver>,
}

impl SavedLibrary {
    /// The saved library, or an empty one, and what there is to say about it.
    pub fn load(ctx: &egui::Context, file: PathBuf) -> (SavedLibrary, String) {
        match Library::load(&file) {
            Ok(library) => {
                let lost = if lost_some(&file) { t("Some changes to favorites or collections couldn't be saved when BridgeCraft last closed") } else { "" };
                (SavedLibrary { library, saver: Some(Saver::new(ctx, file)) }, lost.into())
            }
            Err(e) => (SavedLibrary { library: Library::default(), saver: None }, tr!("Favorites and collections won't be saved: {why}", why = e)),
        }
    }

    /// Changes the library here at once, and the saved one as soon as that can be done.
    pub fn change(&mut self, change: impl Fn(&mut Library) + Send + 'static) {
        change(&mut self.library);
        if let Some(s) = &mut self.saver { s.save(Box::new(change)) }
    }

    /// Takes in the saved library, with what other copies of the app changed in it. What
    /// couldn't be saved stays here, and is saved with the next change.
    pub fn collect(&mut self, wait: Duration) -> Result<(), String> {
        while let Some(saved) = self.saver.as_mut().and_then(|s| s.saved(wait)) { self.library = saved? }
        Ok(())
    }
}

impl Deref for SavedLibrary { type Target = Library; fn deref(&self) -> &Library { &self.library } }
/// Only tests change it behind the saver's back, to set up what they need.
#[cfg(test)]
impl std::ops::DerefMut for SavedLibrary { fn deref_mut(&mut self) -> &mut Library { &mut self.library } }

struct Saver { changes: Option<Sender<Change>>, worker: Option<Worker<()>>, saved: Receiver<Saved>, pending: usize, /** When the app began to close. */ closing: Arc<OnceLock<Instant>> }

impl Saver {
    fn new(ctx: &egui::Context, file: PathBuf) -> Saver {
        let ((changes, inbox), (tell, saved), ctx) = (mpsc::channel::<Change>(), mpsc::channel(), ctx.clone());
        let closing = Arc::new(OnceLock::new());
        let (since, mut waiting) = (closing.clone(), vec![]);
        let worker = background::keep(move || {
            let next = match background::take(&inbox) {
                Ok(c) => { waiting.push(c); Next::Again }
                Err(Next::Stop) if !waiting.is_empty() => Next::Stop,
                Err(next) => return next,
            };
            waiting.extend(inbox.try_iter());
            let saved = Library::update_within(time_left(&since), &file, |l| for c in &waiting { c(l) });
            // The window is gone by then, so the next one says it.
            if next == Next::Stop && saved.is_err() { let _ = fsutil::replace_private(&lost(&file), b""); }
            let _ = tell.send((waiting.len(), saved.clone()));
            if saved.is_ok() { waiting.clear() }
            ctx.request_repaint();
            next
        });
        Saver { changes: Some(changes), worker: Some(worker), saved, pending: 0, closing }
    }

    fn save(&mut self, change: Change) { if self.changes.as_ref().is_some_and(|c| c.send(change).is_ok()) { self.pending += 1 } }

    /// The library once all changes so far are in it, with those of other copies, or why
    /// they couldn't be saved yet.
    fn saved(&mut self, wait: Duration) -> Option<Result<Library, String>> {
        while self.pending > 0 {
            let (changes, library) = background::wait(&self.saved, wait).ok()?;
            if library.is_err() { return Some(library) }
            self.pending = self.pending.saturating_sub(changes);
            if self.pending == 0 { return Some(library) }
        }
        None
    }
}

/// All waiting together is over soon after the app began to close.
fn time_left(closing: &OnceLock<Instant>) -> Duration { closing.get().map_or(PATIENCE, |since| PATIENCE.saturating_sub(since.elapsed())) }

/// There if the app closed before everything was saved.
fn lost(library: &Path) -> PathBuf { library.with_extension("lost") }
/// Whether that happened the last time. Said once.
fn lost_some(library: &Path) -> bool { let f = lost(library); disk::is_file(&f) && fsutil::remove_if_there(&f).is_ok() }

impl Drop for Saver {
    /// Finishes before the app closes.
    fn drop(&mut self) {
        let _ = self.closing.set(Instant::now());
        self.changes = None;
        if let Some(w) = self.worker.take() { let _ = w.join(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closing_waits_once_however_many_changes_there_are() {
        let closing = OnceLock::new();
        assert_eq!(time_left(&closing), PATIENCE);
        if let Some(earlier) = Instant::now().checked_sub(PATIENCE) { closing.set(earlier).unwrap(); assert_eq!(time_left(&closing), Duration::ZERO) }
    }
}
