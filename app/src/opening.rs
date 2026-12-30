//! Listing folders away from the window's thread. A quick folder is there in the
//! same frame. A slow one, such as on a drive that doesn't answer, leaves the window free.
use crate::app::Bridge;
use crate::draw::Icon;
use crate::lang::t;
use crate::tr;
use crate::text::{computer_name, drive_label, place_name, short};
use bridgecraft_core::{access, arranged, background, deep, disk};
use bridgecraft_core::clock::Instant;
use bridgecraft_core::drives::{self, Drives};
use bridgecraft_core::entry::{self, Entry, Kind};
use bridgecraft_core::library::{Place, Source};
use bridgecraft_core::remote::Mounts;
use bridgecraft_core::rename::CutOff;
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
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
type Listed = Result<(Vec<Entry>, Option<CutOff>, Vec<PathBuf>), Trouble>;
/// Why a place can't be shown, and the page of the Mac's settings that changes it.
pub struct Trouble { text: String, settings: Option<&'static str> }
impl From<String> for Trouble { fn from(text: String) -> Trouble { Trouble { text, settings: None } } }
/// A folder or collection that is being listed. The answer also says what is on other computers.
pub struct Opening { source: Source, with_hidden: bool, since: Instant, answer: Receiver<(Listed, Mounts)>, walk: Option<Walk> }
/// Going through all folders inside one. It ends when this is dropped.
struct Walk { stop: Arc<AtomicBool>, so_far: Arc<Mutex<Vec<Entry>>>, stopped: bool }
impl Drop for Walk { fn drop(&mut self) { self.stop.store(true, SeqCst) } }

/// The place that is open: whether its files are there yet, and what to do once they are.
#[derive(Default)]
pub struct OpenPlace {
    /// The open place, while its files are on their way.
    pub opening: Option<Opening>,
    /// Files to select once the open place is listed.
    pub to_pick: Vec<PathBuf>,
    /// Places that were left before they answered.
    pub late: Vec<Opening>,
    /// The place whose files are shown.
    listed: Option<Place>,
    /// Why the open place can't be shown.
    pub trouble: Option<String>,
    /// Where the person can allow it, if it was macOS that refused.
    pub settings: Option<&'static str>,
    /// The files of all folders inside the open one are shown too. Going elsewhere ends it.
    pub inside: bool,
    /// The open folder is on another computer.
    pub remote: bool,
    /// What else is, for a collection, which can have files from anywhere.
    pub mounts: Mounts,
    /// Tests have no other computer.
    #[cfg(test)]
    pub pretend_remote: bool,
    /// The folder isn't there now, and its files are those that the catalog knows.
    pub from_catalog: bool,
}

impl OpenPlace {
    /// Whether this file is on another computer. Asks nobody, so it can be used in each frame.
    pub fn is_remote(&self, p: &Path) -> bool {
        #[cfg(test)]
        if self.pretend_remote { return true }
        self.mounts.is_remote(p)
    }
    pub fn now_listed(&mut self, place: Place) { self.listed = Some(place) }
    /// What was about the place before doesn't go along to the next one.
    pub fn leave(&mut self) {
        self.inside = false;
        self.to_pick.clear();
    }

    /// Stops waiting for the files, and keeps the question in case it is asked again.
    fn set_aside(&mut self) {
        // A walk through many folders ends here, and starts again if it is asked for again.
        self.late.extend(self.opening.take().filter(|o| o.walk.is_none()));
        // An answer that nobody waited for is old by now. Those still on their way are not.
        self.late.retain(|o| matches!(o.answer.try_recv(), Err(TryRecvError::Empty)));
    }

    /// The same question, if it was asked before and is still to be answered.
    fn on_its_way(&mut self, source: &Source, with_hidden: bool) -> Option<Opening> {
        let i = self.late.iter().position(|o| o.source == *source && o.with_hidden == with_hidden)?;
        Some(Opening { since: Instant::now(), ..self.late.swap_remove(i) })
    }

    pub fn stop_walk(&mut self) { if let Some(w) = self.opening.as_mut().and_then(|o| o.walk.as_mut()) { w.stopped = true; w.stop.store(true, SeqCst) } }
    /// How many files a walk has found by now.
    pub fn walked(&self) -> Option<usize> { self.opening.as_ref()?.walk.as_ref().map(|w| w.so_far.lock().unwrap().len()) }
}

/// What is known about a folder in the tree.
#[derive(Default)]
pub struct Branch { pub folders: Vec<PathBuf>, pub note: &'static str, stale: bool, asked: Option<Asked> }
/// The question under way, and whether it was for hidden folders as well.
type Asked = (bool, Receiver<Option<Vec<PathBuf>>>);

/// What the sidebar lists: the usual folders, the drives and the tree.
pub struct Sidebar {
    /// Desktop, Documents and the like.
    pub standard: Vec<(Icon, PathBuf)>,
    /// The folders inside each folder that was opened in the tree.
    pub tree: HashMap<PathBuf, Branch>,
    pub drives: Drives,
    /// How the tree is shown.
    pub shown: crate::tree::Tree,
    /// Which list of drives is shown, when they are.
    shown_drives: u64,
}

impl Sidebar {
    pub fn new(home: &Path, drives: Drives) -> Sidebar { Sidebar { standard: standard_folders(home), tree: HashMap::new(), drives, shown: Default::default(), shown_drives: 0 } }
    /// The tree is read again, bit by bit as it is drawn. Until then it stays as it was.
    pub fn wilt(&mut self) { for b in self.tree.values_mut() { b.stale = true } self.shown.wilt() }
    /// The tree starts again, but doesn't ask a second time where an answer is still to come.
    pub fn replant(&mut self) { for b in self.tree.values_mut() { (b.stale, b.folders, b.note) = (true, vec![], "Opening…") } self.shown.wilt() }
}

/// The folders most people have, where they exist.
fn standard_folders(home: &Path) -> Vec<(Icon, PathBuf)> {
    let movies = if cfg!(target_os = "macos") { "Movies" } else { "Videos" };
    [(Icon::Home, ""), (Icon::Screen, "Desktop"), (Icon::Page, "Documents"), (Icon::Download, "Downloads"), (Icon::Film, movies), (Icon::Picture, "Pictures")]
        .map(|(i, n)| (i, if n.is_empty() { home.to_path_buf() } else { home.join(n) })).into_iter().filter(|(_, p)| disk::is_dir(p)).collect()
}

/// Runs `work` on a thread of its own, since any of them may get stuck.
pub fn away<T: Send + 'static>(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (send, answer) = mpsc::channel();
    let ctx = ctx.clone();
    // Without a thread, `send` is dropped, which reads as a failure.
    background::once("folder", move || { let _ = send.send(work()); ctx.request_repaint() });
    answer
}

fn not_ready(source: &Arc<dyn drives::Source>, root: &Path) -> bool { source.about(root).is_none() }
fn refused_text(name: &str) -> String { tr!("macOS doesn't let BridgeCraft open {name}. You can allow it in System Settings, under Privacy & Security. If it still can't be opened then, start BridgeCraft again", name) }
fn not_ready_text(name: &str) -> String { tr!("{name} isn't ready. Put in its disc or card, or connect it, and try again", name) }

/// How many of a remote folder's shown photos have their tags read straight away: about a screenful.
pub const FIRST_SCREEN: usize = 24;

/// Splits a remote folder's files into those read at once (the first `first` shown, plus the
/// chosen ones) and the rest, which wait until previews have settled. Order follows `paths`.
pub fn split_remote(paths: &[PathBuf], shown: &[PathBuf], selected: &[PathBuf], first: usize) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let ready: HashSet<&PathBuf> = shown.iter().take(first).chain(selected).collect();
    let (mut eager, mut later) = (Vec::new(), Vec::new());
    for path in paths {
        if ready.contains(path) { eager.push(path.clone()) } else { later.push(path.clone()) }
    }
    (eager, later)
}

impl Bridge {
    pub fn at_computer(&self) -> bool { self.history.place == Place::Computer }

    /// What to call a place on its own.
    pub fn name_of(&self, place: &Place) -> String {
        match place {
            Place::Folder(p) => match self.sidebar.drives.get(p) {
                // What the drive's volume is called isn't for assistants.
                Some(d) if self.remote.is_posing() => drive_label(d.plain_label()),
                Some(d) => drive_label(d.label()),
                None => crate::text::file_name(p),
            },
            Place::Collection(n) => n.clone(),
            Place::Computer => computer_name().into(),
            Place::Catalog => t("Catalog").into(),
        }
    }

    fn start_opening(&self, source: Source) -> Opening {
        let (drives, with_hidden, what) = (self.sidebar.drives.source.clone(), self.look.hidden_files, source.clone());
        let place = match &source { Source::Folder(p) | Source::Deep(p) => Some(p.clone()), Source::Files(_) => None };
        let root = place.as_ref().and_then(|p| self.sidebar.drives.root_of(p));
        // This text can stay, also while a picture is taken for an assistant.
        let name = root.as_ref().and_then(|r| self.sidebar.drives.get(r)).map_or(String::new(), |d| drive_label(d.plain_label()));
        let (config, home) = (self.config.clone(), self.home.clone());
        let walk = matches!(source, Source::Deep(_)).then(|| Walk { stop: Arc::default(), so_far: Arc::default(), stopped: false });
        let tell = walk.as_ref().map(|w| (w.stop.clone(), w.so_far.clone()));
        let list = move || {
            let away = |r: &PathBuf| not_ready(&drives, r);
            if root == place && root.as_ref().is_some_and(away) { return Err(not_ready_text(&name).into()) }
            let order = match &what { Source::Folder(p) => arranged::read(p).unwrap_or_default(), Source::Files(all) => all.clone(), Source::Deep(_) => vec![] };
            let all = match (&what, tell) {
                (Source::Deep(p), Some((stop, so_far))) => deep::list(p, with_hidden, &stop, |new| so_far.lock().unwrap().extend_from_slice(new)).map(|all| (all, None)),
                _ => what.open(with_hidden, &config),
            };
            if let (Source::Folder(p), Ok(_)) = (&what, &all) { bridgecraft_core::fsutil::sweep(p) }
            all.map(|(files, cut_off)| (files, cut_off, order)).map_err(|e| {
                if root.as_ref().is_some_and(away) { return not_ready_text(&name).into() }
                let place = place.unwrap_or_default();
                let (settings, name) = (access::page_for(&e, &place, &home), short(&place.to_string_lossy()));
                Trouble { text: if settings.is_some() { refused_text(&name) } else { tr!("Can't open {name}: {why}", name, why = e) }, settings }
            })
        };
        let answer = away(&self.ctx, move || (list(), Mounts::now()));
        Opening { source, with_hidden, since: Instant::now(), answer, walk }
    }

    /// Lists the open place again and reads everything in it. What was known about
    /// the files stays until the new readings arrive. Pictures whose photo still has the
    /// same stamp stay on screen (`thumbs.retain_known` once the new listing is in).
    pub fn load(&mut self) {
        self.remote.moved_on();
        self.sidebar.wilt();
        (self.open.trouble, self.open.settings) = (None, None);
        self.open.set_aside();
        self.open.from_catalog = false;
        // These have no pictures of their own files, or older ones from the catalog.
        if self.at_computer() || self.at_catalog() { self.thumbs.retain_known(&[]) }
        if self.at_computer() { return self.show_drives() }
        if self.at_catalog() { return self.show_catalog() }
        let source = match &self.history.place { Place::Folder(p) if self.open.inside => Source::Deep(p.clone()), place => place.source(&self.library) };
        self.open.opening = Some(match self.open.on_its_way(&source, self.look.hidden_files) {
            Some(o) => o,
            None => self.start_opening(source),
        });
        self.take_opened(self.patience.files);
        if self.open.opening.is_none() { return }
        self.watcher.rest();
        if self.open.listed.as_ref() != Some(&self.history.place) { self.files.replace(vec![]) }
    }

    /// Takes in the files of the open place, if they are there within `wait`.
    pub fn take_opened(&mut self, wait: Duration) {
        /// So that the text on screen keeps up with how long it takes.
        const AGAIN: Duration = Duration::from_millis(500);
        let Some(o) = &self.open.opening else { return };
        let (answer, mounts) = match background::wait(&o.answer, wait) {
            Ok(a) => a,
            Err(RecvTimeoutError::Timeout) => { self.show_so_far(); return self.ctx.request_repaint_after(AGAIN) }
            Err(RecvTimeoutError::Disconnected) => (Err(tr!("Can't open {name}", name = place_name(&self.history.place)).into()), Mounts::default()),
        };
        let Some(Opening { source, with_hidden, walk, .. }) = self.open.opening.take() else { return };
        let stopped = walk.is_some_and(|w| w.stopped);
        self.remote.moved_on();
        if self.show_offline(&answer) { return }
        self.open.listed = Some(self.history.place.clone());
        self.open.mounts = mounts;
        self.open.remote = matches!(&self.history.place, Place::Folder(p) if self.open.is_remote(p));
        let (files, cut_off, order) = answer.unwrap_or_else(|why| { self.message.clone_from(&why.text); (self.open.trouble, self.open.settings) = (Some(why.text), why.settings); Default::default() });
        self.taking_back.cut_off = cut_off;
        self.files.order = order;
        self.files.replace(files);
        self.thumbs.retain_known(&self.files.entries);
        // Watching would bring the rest after all.
        if stopped { self.watcher.rest(); self.message = t("Stopped. Refresh reads all folders").into() }
        else { self.watcher.watch(source, with_hidden, self.open.remote, self.files.entries.clone()) }
        let paths: Vec<PathBuf> = self.files.entries.iter().filter(|e| e.kind != Kind::Folder && !e.online_only).map(|e| e.path.clone()).collect();
        if self.open.remote {
            // A network share: read the first screenful's tags and facts now; the rest waits
            // until the previews have settled, so the first pictures are not crowded out.
            let shown: Vec<PathBuf> = self.files.shown.iter().filter_map(|&i| self.files.entries.get(i)).filter(|e| e.kind != Kind::Folder && !e.online_only).map(|e| e.path.clone()).collect();
            let (first, rest) = split_remote(&paths, &shown, &self.files.selected_files(), FIRST_SCREEN);
            let gate = Arc::new(std::sync::atomic::AtomicBool::new(false));
            self.remote_gate = Some(gate.clone());
            self.tagger.read_remote(first, rest, gate);
        } else {
            self.remote_gate = None;
            self.tagger.read(paths);
        }
        self.pick_dropped();
    }

    /// A folder that isn't there, or that is empty because its drive isn't, may be in the catalog.
    fn show_offline(&mut self, answer: &Listed) -> bool {
        let Place::Folder(p) = &self.history.place else { return false };
        if answer.as_ref().is_ok_and(|a| !a.0.is_empty()) { return false }
        let Some(known) = self.catalog.in_folder(p, self.open.inside) else { return false };
        self.watcher.rest();
        self.thumbs.retain_known(&[]);
        self.open.from_catalog = true;
        self.message = tr!("{name} is offline. This is what the catalog knows", name = self.name_of(&self.history.place));
        self.show_listed(known);
        self.pick_dropped();
        true
    }

    /// The files found by now, while the rest of the folders is still read. When the same place
    /// is read again, what was there stays until all of it is known.
    fn show_so_far(&mut self) {
        let Some(w) = self.open.opening.as_ref().and_then(|o| o.walk.as_ref()) else { return };
        if self.open.listed.as_ref() == Some(&self.history.place) { return }
        let found = w.so_far.lock().unwrap();
        // Each time costs more, so the steps grow too.
        if found.len() <= self.files.entries.len() + self.files.entries.len() / 4 { return }
        let found = found.clone();
        self.remote.moved_on();
        self.files.order.clear();
        self.files.replace(found);
        self.thumbs.retain_known(&self.files.entries);
    }

    /// Shows the files of all folders inside this one too, or only its own again.
    pub fn show_inside(&mut self, on: bool) {
        if !self.in_folder() || self.open.inside == on { return }
        self.open.inside = on;
        self.open.listed = None;
        self.message.clear();
        self.load();
    }
    /// The folder a file is in, as seen from the open one, when files of several are shown.
    pub fn folder_of(&self, e: &Entry) -> Option<String> {
        let (true, Place::Folder(top)) = (self.open.inside, &self.history.place) else { return None };
        let p = e.path.parent()?.strip_prefix(top).ok()?;
        (!p.as_os_str().is_empty()).then(|| bridgecraft_core::fsutil::shown(&p.to_string_lossy()))
    }

    /// Why there are no files to see yet, or at all.
    pub fn opening_text(&self) -> Option<String> {
        const SLOW: Duration = Duration::from_secs(4);
        let Some(o) = &self.open.opening else { return self.open.trouble.clone() };
        let name = self.name_of(&self.history.place);
        Some(if o.since.elapsed() < SLOW { tr!("Opening {name}…", name) } else { tr!("{name} isn't answering yet. You can go somewhere else meanwhile", name) })
    }

    /// Lists the drives as they are known now.
    pub fn show_drives(&mut self) {
        self.sidebar.shown_drives = self.sidebar.drives.version();
        self.watcher.rest();
        self.files.replace(self.sidebar.drives.list().iter().map(|d| { let mut e = d.entry(); e.name = drive_label(e.name); e }).collect());
        self.open.listed = Some(Place::Computer);
    }
    pub fn collect_drives(&mut self) { if self.at_computer() && self.sidebar.shown_drives != self.sidebar.drives.version() { self.show_drives() } }

    /// The folders in a folder of the tree.
    pub fn branch(&mut self, p: &Path) -> &Branch {
        let (drives, hidden) = (&self.sidebar.drives, self.look.hidden_files);
        let b = self.sidebar.tree.entry(p.into()).or_insert_with(|| Branch { stale: true, note: "Opening…", ..Branch::default() });
        let mut wait = Duration::ZERO;
        if b.stale && b.asked.is_none() {
            let (at, source, is_root) = (p.to_path_buf(), drives.source.clone(), drives.get(p).is_some());
            let answer = away(&self.ctx, move || if is_root && not_ready(&source, &at) { None } else { entry::folders(&at, hidden).ok() });
            b.asked = Some((hidden, answer));
            (b.stale, wait) = (false, if self.sidebar.shown.is_unfolding() { Duration::ZERO } else { self.patience.branch });
        }
        match b.asked.as_ref().map(|(_, a)| background::wait(a, wait)) {
            None | Some(Err(RecvTimeoutError::Timeout)) => {}
            // Hidden folders were switched on or off since. The next frame asks again.
            Some(Ok(_)) if b.asked.as_ref().is_some_and(|a| a.0 != hidden) => { (b.stale, b.asked) = (true, None); self.ctx.request_repaint() }
            Some(Ok(Some(all))) => (b.folders, b.note, b.asked) = (all, "", None),
            Some(_) => (b.folders, b.note, b.asked) = match self.catalog.folders_in(p) { Some(known) => (known, "", None), None => (vec![], "Can't be opened now", None) },
        }
        b
    }
}
