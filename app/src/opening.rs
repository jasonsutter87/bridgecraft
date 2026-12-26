//! Listing folders away from the window's thread. A quick folder is there in the
//! same frame. A slow one, such as on a drive that doesn't answer, leaves the window free.
use crate::app::Bridge;
use crate::text::{place_name, short};
use bridgecraft_core::{arranged, background};
use bridgecraft_core::clock::Instant;
use bridgecraft_core::drives::{self, COMPUTER};
use bridgecraft_core::entry::{self, Entry, Kind};
use bridgecraft_core::library::{Place, Source};
use bridgecraft_core::rename::CutOff;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

/// How long the window itself waits for a folder's files, for a branch of the tree, and for the library to be saved.
pub struct Patience { pub files: Duration, pub branch: Duration, pub library: Duration }
impl Default for Patience {
    fn default() -> Patience {
        // Tests look at what is there right after opening a folder.
        if cfg!(test) { return Patience { files: Duration::from_secs(10), branch: Duration::from_secs(10), library: Duration::from_secs(10) } }
        Patience { files: Duration::from_millis(400), branch: Duration::from_millis(20), library: Duration::ZERO }
    }
}

/// The files, a rename that was cut off there, and the order made by dragging.
type Listed = Result<(Vec<Entry>, Option<CutOff>, Vec<PathBuf>), String>;
/// A folder or collection that is being listed.
pub struct Opening { source: Source, with_hidden: bool, since: Instant, answer: Receiver<Listed> }

/// What is known about a folder in the tree.
#[derive(Default)]
pub struct Branch { pub folders: Vec<PathBuf>, pub note: &'static str, stale: bool, asked: Option<Asked> }
/// The question under way, and whether it was for hidden folders as well.
type Asked = (bool, Receiver<Option<Vec<PathBuf>>>);

/// Runs `work` on a thread of its own, since any of them may get stuck.
pub fn away<T: Send + 'static>(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (send, answer) = mpsc::channel();
    let ctx = ctx.clone();
    // Without a thread, `send` is dropped, which reads as a failure.
    background::once("folder", move || { let _ = send.send(work()); ctx.request_repaint() });
    answer
}

fn not_ready(source: &Arc<dyn drives::Source>, root: &Path) -> bool { source.about(root).is_none() }
fn not_ready_text(name: &str) -> String { format!("{name} isn't ready. Put in its disc or card, or connect it, and try again") }

impl Bridge {
    pub fn at_computer(&self) -> bool { self.history.place == Place::Computer }

    /// What to call a place on its own.
    pub fn name_of(&self, place: &Place) -> String {
        match place {
            Place::Folder(p) => match self.drives.get(p) {
                // What the drive's volume is called isn't for assistants.
                Some(d) if self.remote.is_posing() => d.plain_label(),
                Some(d) => d.label(),
                None => crate::text::file_name(p),
            },
            Place::Collection(n) => n.clone(),
            Place::Computer => COMPUTER.into(),
        }
    }

    fn start_opening(&self, source: Source) -> Opening {
        let (drives, with_hidden, what) = (self.drives.source.clone(), self.look.hidden_files, source.clone());
        let place = match &source { Source::Folder(p) => Some(p.clone()), Source::Files(_) => None };
        let root = place.as_ref().and_then(|p| self.drives.root_of(p));
        // This text can stay, also while a picture is taken for an assistant.
        let name = root.as_ref().and_then(|r| self.drives.get(r)).map_or(String::new(), |d| d.plain_label());
        let config = self.config.clone();
        let answer = away(&self.ctx, move || {
            let away = |r: &PathBuf| not_ready(&drives, r);
            if root == place && root.as_ref().is_some_and(away) { return Err(not_ready_text(&name)) }
            let order = match &what { Source::Folder(p) => arranged::read(p).unwrap_or_default(), Source::Files(all) => all.clone() };
            what.open(with_hidden, &config).map(|(files, cut_off)| (files, cut_off, order)).map_err(|e| if root.as_ref().is_some_and(away) { not_ready_text(&name) } else { format!("Can't open {}: {e}", short(&place.unwrap_or_default().to_string_lossy())) })
        });
        Opening { source, with_hidden, since: Instant::now(), answer }
    }

    /// Lists the open place again and reads everything in it. What was known about
    /// the files stays until the new readings arrive.
    pub fn load(&mut self) {
        self.remote.moved_on();
        self.thumbs.clear();
        self.wilt();
        self.trouble = None;
        self.late.extend(self.opening.take());
        // An answer that nobody waited for is old by now. Those still on their way are not.
        self.late.retain(|o| matches!(o.answer.try_recv(), Err(TryRecvError::Empty)));
        if self.at_computer() { return self.show_drives() }
        let source = self.history.place.source(&self.library);
        let on_its_way = self.late.iter().position(|o| o.source == source && o.with_hidden == self.look.hidden_files);
        self.opening = Some(match on_its_way {
            Some(i) => Opening { since: Instant::now(), ..self.late.swap_remove(i) },
            None => self.start_opening(source),
        });
        self.take_opened(self.patience.files);
        if self.opening.is_none() { return }
        self.watcher.rest();
        if self.listed.as_ref() != Some(&self.history.place) { self.files.replace(vec![]) }
    }

    /// Takes in the files of the open place, if they are there within `wait`.
    pub fn take_opened(&mut self, wait: Duration) {
        /// So that the text on screen keeps up with how long it takes.
        const AGAIN: Duration = Duration::from_millis(500);
        let Some(o) = &self.opening else { return };
        let answer = match background::wait(&o.answer, wait) {
            Ok(a) => a,
            Err(RecvTimeoutError::Timeout) => return self.ctx.request_repaint_after(AGAIN),
            Err(RecvTimeoutError::Disconnected) => Err(format!("Can't open {}", place_name(&self.history.place))),
        };
        let Some(Opening { source, with_hidden, .. }) = self.opening.take() else { return };
        self.remote.moved_on();
        self.listed = Some(self.history.place.clone());
        let (files, cut_off, order) = answer.unwrap_or_else(|why| { self.message.clone_from(&why); self.trouble = Some(why); Default::default() });
        self.cut_off = cut_off;
        self.files.order = order;
        self.files.replace(files);
        self.watcher.watch(source, with_hidden, self.files.entries.clone());
        self.tagger.read(self.files.entries.iter().filter(|e| e.kind != Kind::Folder && !e.online_only).map(|e| e.path.clone()).collect());
        self.pick_dropped();
    }

    /// Why there are no files to see yet, or at all.
    pub fn opening_text(&self) -> Option<String> {
        const SLOW: Duration = Duration::from_secs(4);
        let Some(o) = &self.opening else { return self.trouble.clone() };
        let name = self.name_of(&self.history.place);
        Some(if o.since.elapsed() < SLOW { format!("Opening {name}…") } else { format!("{name} isn't answering yet. You can go somewhere else meanwhile") })
    }

    /// Lists the drives as they are known now.
    fn show_drives(&mut self) {
        self.shown_drives = self.drives.version();
        self.watcher.rest();
        self.files.replace(self.drives.list().iter().map(|d| d.entry()).collect());
        self.listed = Some(Place::Computer);
    }
    pub fn collect_drives(&mut self) { if self.at_computer() && self.shown_drives != self.drives.version() { self.show_drives() } }

    /// The tree is read again, bit by bit as it is drawn. Until then it stays as it was.
    pub fn wilt(&mut self) { for b in self.tree.values_mut() { b.stale = true } }
    /// The tree starts again, but doesn't ask a second time where an answer is still to come.
    pub fn replant(&mut self) { for b in self.tree.values_mut() { (b.stale, b.folders, b.note) = (true, vec![], "Opening…") } }

    /// The folders in a folder of the tree.
    pub fn branch(&mut self, p: &Path) -> &Branch {
        let (drives, hidden) = (&self.drives, self.look.hidden_files);
        let b = self.tree.entry(p.into()).or_insert_with(|| Branch { stale: true, note: "Opening…", ..Branch::default() });
        let mut wait = Duration::ZERO;
        if b.stale && b.asked.is_none() {
            let (at, source, is_root) = (p.to_path_buf(), drives.source.clone(), drives.get(p).is_some());
            let answer = away(&self.ctx, move || if is_root && not_ready(&source, &at) { None } else { entry::folders(&at, hidden).ok() });
            b.asked = Some((hidden, answer));
            (b.stale, wait) = (false, self.patience.branch);
        }
        match b.asked.as_ref().map(|(_, a)| background::wait(a, wait)) {
            None | Some(Err(RecvTimeoutError::Timeout)) => {}
            // Hidden folders were switched on or off since. The next frame asks again.
            Some(Ok(_)) if b.asked.as_ref().is_some_and(|a| a.0 != hidden) => { (b.stale, b.asked) = (true, None); self.ctx.request_repaint() }
            Some(Ok(Some(all))) => (b.folders, b.note, b.asked) = (all, "", None),
            Some(_) => (b.folders, b.note, b.asked) = (vec![], "Can't be opened now", None),
        }
        b
    }
}
