//! What the window knows, and how it takes in what happens in the background.
use crate::act::Act;
use crate::draw::Icon;
use crate::fetch::{Fetching, Plan};
use crate::history::History;
use crate::listing::Listing;
use crate::map::MapView;
use crate::remote::Remote;
use crate::renaming::RenameBox;
use crate::cut_off::PuttingBack;
use crate::saver::{self, Saver};
#[cfg(not(target_arch = "wasm32"))]
use crate::streets::internet;
use crate::streets::{Streets, Web};
use crate::tagger::{Did, Tagger};
use crate::opening::{Branch, Opening, Patience};
use crate::theme::{self, color};
use crate::thumbs::{SHARP, Thumbs};
use crate::together::Together;
use crate::updates::{Source, Updates};
use crate::watch::{News, Watcher};
use bridgecraft_core::clock::Instant;
use bridgecraft_core::disk;
use bridgecraft_core::entry::{Entry, Kind};
use bridgecraft_core::kept::{self, Kept};
use bridgecraft_core::library::{Library, Place};
use bridgecraft_core::drives::{self, Drives};
use bridgecraft_core::{fsutil, handoff, rename};
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub use bridgecraft_core::library::View;

/// The small window that is open, if any.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dialog { None, Rename, PutBack, NewFolder, Bin, BinFolder, MoveFiles, Taken, Sharing, AddApp, Run, Download, Streets, Together, LeaveRoom, Keys, About, Duplicates }

/// What the app is told when it starts. Tests use folders of their own.
pub struct Setup { pub start: Option<PathBuf>, pub home: PathBuf, pub config: PathBuf, /** Where thumbnails are kept, if they are. */ pub thumbnails: Option<PathBuf>, pub web: Web, pub drives: Arc<dyn drives::Source>, pub updates: Source }

#[cfg(not(target_arch = "wasm32"))]
impl Setup {
    /// `updated` if an update has just started this copy.
    pub fn on_this_computer(start: Option<PathBuf>, updated: bool) -> Setup {
        use bridgecraft_core::places;
        let home = places::home();
        #[allow(unused_mut)]
        let mut drives: Arc<dyn drives::Source> = Arc::new(drives::System::new());
        #[cfg(debug_assertions)]
        if crate::shot::wants_drives() { drives = Arc::new(crate::shot::MadeDrives) }
        Setup { start, config: places::config(&home), thumbnails: Some(places::thumbnails(&home)), home, web: internet(), drives, updates: Source::real(updated) }
    }
}

/// How the files are shown, and which panels are open.
pub struct Look {
    pub view: View,
    /// The smallest width of a thumbnail, set by the slider.
    pub cell: f32,
    pub columns: usize,
    pub captions: bool,
    pub grid_lines: bool,
    /// The size thumbnails are decoded at.
    pub thumb: u32,
    /// Scroll to the current file in the next frame.
    pub reveal: bool,
    /// Files are being dragged, and to which place if there is one under the pointer.
    pub drag: Option<Option<usize>>,
    /// The folder in the sidebar that they are held over.
    pub drag_to: Option<PathBuf>,
    /// Remembered, unlike the rest here.
    pub hidden_files: bool,
    pub left_open: bool,
    pub right_open: bool,
    /// The open tab of each block that has tabs.
    pub left_top: usize,
    pub left_bottom: usize,
    pub right_bottom: usize,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            view: View::Thumbnails, cell: 170.0, columns: 1, captions: true, grid_lines: false, thumb: SHARP, reveal: false, drag: None, drag_to: None,
            hidden_files: false, left_open: true, right_open: true, left_top: 0, left_bottom: 1, right_bottom: 0,
        }
    }
}

/// The open dialog, and what has been typed but not used yet.
pub struct Forms {
    pub dialog: Dialog,
    /// Move the keyboard to the search box in the next frame.
    pub find: bool,
    /// Waiting for a yes, because some of them could run a program.
    pub to_open: Vec<PathBuf>,
    /// They could run a program. If not, they are online only.
    pub risky: bool,
    /// The app to open them with, or none for each file's usual one.
    pub to_app: Option<handoff::App>,
    /// The folder of the tree that would go to the trash.
    pub going: PathBuf,
    /// What would be downloaded, by itself or by opening files.
    pub download: Plan,
    pub rename: RenameBox,
    pub new_folder: String,
    /// Where the selected files should go.
    pub move_to: String,
    pub new_keyword: String,
    pub new_collection: String,
}

impl Default for Forms {
    fn default() -> Forms {
        Forms { dialog: Dialog::None, find: false, to_open: vec![], risky: false, to_app: None, going: PathBuf::new(), download: Plan::default(), rename: RenameBox::default(), new_folder: String::new(), move_to: String::new(), new_keyword: String::new(), new_collection: String::new() }
    }
}

pub struct Bridge {
    pub ctx: egui::Context,
    pub history: History,
    pub files: Listing,
    pub look: Look,
    pub map: MapView,
    pub timeline: crate::timeline::TimelineView,
    pub forms: Forms,
    pub review: bool,
    pub closeup: crate::closeup::Closeup,
    pub message: String,
    pub undo: Vec<rename::Step>,
    /// The places that moved files had in their folder's own order.
    pub places: Vec<bridgecraft_core::arranged::Left>,
    /// A rename that stopped halfway in the folder last opened.
    pub cut_off: Option<rename::CutOff>,
    pub putting_back: Option<PuttingBack>,
    pub library: Library,
    /// None when the saved library can't be read, so that it is never written over.
    saver: Option<Saver>,
    pub config: PathBuf,
    pub home: PathBuf,
    /// Desktop, Documents and the like.
    pub standard: Vec<(Icon, PathBuf)>,
    /// The folders inside each folder that was opened in the tree.
    pub tree: HashMap<PathBuf, Branch>,
    pub drives: Drives,
    /// Which list of drives is shown, when they are.
    pub shown_drives: u64,
    pub patience: Patience,
    /// The open place, while its files are on their way.
    pub opening: Option<Opening>,
    /// Files to select once the open place is listed.
    pub to_pick: Vec<PathBuf>,
    /// Places that were left before they answered.
    pub late: Vec<Opening>,
    /// The place whose files are shown.
    pub listed: Option<Place>,
    /// Why the open place can't be shown.
    pub trouble: Option<String>,
    pub apps: Vec<handoff::App>,
    pub thumbs: Thumbs,
    /// Moves things to the trash. Tests have one of their own.
    pub to_bin: fn(&[PathBuf]) -> Result<(), String>,
    pub tagger: Tagger,
    pub watcher: Watcher,
    /// Tags or facts came in that the filter hasn't seen, when it last ran, and how long that took.
    news: bool,
    filtered: (Instant, Duration),
    pub remote: Remote,
    pub streets: Streets,
    pub fetching: Option<Fetching>,
    pub updates: Updates,
    pub together: Together,
    pub duplicates: crate::duplicates::Duplicates,
    pub moving: crate::moving::Moving,
    pub sharing: crate::share::Sharing,
    pub adding: crate::adding::Adding,
    /// What draws the window, if it says so.
    pub graphics: Option<String>,
    /// The files of all folders inside the open one are shown too. Going elsewhere ends it.
    pub inside: bool,
    #[cfg(debug_assertions)]
    pub shot: Option<(PathBuf, Instant)>,
}

impl Bridge {
    pub fn new(ctx: &egui::Context, setup: Setup) -> Self {
        theme::apply(ctx);
        let Setup { start, home, config, thumbnails, web, drives, updates } = setup;
        let repaint = ctx.clone();
        let drives = Drives::new(drives, drives::LIMIT, move || repaint.request_repaint());
        let file = config.join("library.json");
        let (library, saver, message) = match Library::load(&file) {
            Ok(l) => {
                let lost = if saver::lost_some(&file) { "Some changes to favorites or collections couldn't be saved when BridgeCraft last closed" } else { "" };
                (l, Some(Saver::new(ctx, file)), lost.into())
            }
            Err(e) => (Library::default(), None, format!("Favorites and collections won't be saved: {e}")),
        };
        let wanted = start.and_then(|p| if disk::is_dir(&p) { Some((p, None)) } else if disk::is_file(&p) { Some((p.parent()?.into(), Some(p))) } else { None });
        let last = if wanted.is_none() { library.recent.first().cloned() } else { None };
        let last_answers = last.as_ref().is_some_and(|p| answers(ctx, p));
        // If the last folder isn't there now, it stays the last one: its drive may be back next time.
        let gone = last.is_some() && !last_answers;
        let (start, chosen) = wanted.or(last.filter(|_| last_answers).map(|p| (p, None))).unwrap_or_else(|| {
            let p = home.join("Pictures");
            (if disk::is_dir(&p) { p } else { home.clone() }, None)
        });
        let tagger = Tagger::new(ctx);
        let mut b = Bridge {
            ctx: ctx.clone(),
            history: History::new(Place::Folder(start)), files: Listing::default(), look: Look { hidden_files: disk::is_file(&hidden_files(&config)), ..Look::default() }, map: MapView::default(), timeline: Default::default(), forms: Forms::default(),
            review: false, closeup: Default::default(), message, undo: vec![], places: vec![], cut_off: None, putting_back: None, library, saver,
            standard: standard_folders(&home), home, tree: HashMap::new(), drives, shown_drives: 0, patience: Patience::default(), opening: None, to_pick: vec![], late: vec![], listed: None, trouble: None, apps: handoff::installed(),
            thumbs: Thumbs::new(ctx, thumbnails.map(|d| Kept::new(d, kept::MOST))), watcher: Watcher::new(tagger.reports.clone()), to_bin: bridgecraft_core::discard::to_trash, tagger, news: false, filtered: (Instant::now(), Duration::ZERO),
            streets: Streets::new(ctx, config.clone(), web), remote: Remote::new(ctx, config.clone()), updates: Updates::new(ctx, config.clone(), updates), config, fetching: None, duplicates: Default::default(), moving: Default::default(), sharing: Default::default(), adding: Default::default(), graphics: None, inside: false, together: Together::new(),
            #[cfg(debug_assertions)]
            shot: std::env::var_os("BRIDGECRAFT_SHOT").map(|p| (p.into(), Instant::now())),
        };
        if !gone { b.remember() }
        b.load();
        if let Some(i) = chosen.and_then(|p| (0..b.files.shown.len()).find(|&i| b.files.at(i).is_some_and(|e| e.path == p))) { b.files.pick(i); b.look.reveal = true }
        b
    }

    /// Puts the open folder at the top of the recent ones.
    fn remember(&mut self) {
        const RECENT: usize = 12;
        let Place::Folder(p) = &self.history.place else { return };
        if self.library.recent.first() == Some(p) { return }
        let p = p.clone();
        self.change_library(move |l| {
            l.recent.retain(|r| *r != p);
            l.recent.insert(0, p.clone());
            l.recent.truncate(RECENT);
        });
    }

    /// Changes the library here at once, and the saved one as soon as that can be done.
    pub fn change_library(&mut self, change: impl Fn(&mut Library) + Send + 'static) {
        change(&mut self.library);
        if let Some(s) = &mut self.saver { s.save(Box::new(change)) }
        self.collect_library(self.patience.library);
    }

    /// Takes in the saved library, with what other copies of the app changed in it. What
    /// couldn't be saved stays here, and is saved with the next change.
    pub fn collect_library(&mut self, wait: Duration) {
        while let Some(saved) = self.saver.as_mut().and_then(|s| s.saved(wait)) {
            match saved {
                Ok(l) => self.library = l,
                Err(e) => return self.message = format!("Couldn't save favorites and collections yet: {e}"),
            }
        }
    }

    /// Takes in tags that finished reading or saving in the background.
    pub fn collect_tags(&mut self) {
        let mut changed = false;
        while let Ok(d) = self.tagger.done.try_recv() {
            if d.did != Did::Read { self.tagger.pending = self.tagger.pending.saturating_sub(1) }
            match d.result {
                Ok(_) if d.did == Did::Arranged => {}
                Err(e) if d.did == Did::Arranged => self.message = format!("Your order is only here until you leave this folder. It couldn't be saved: {e}"),
                Ok(t) => {
                    if let Some((before, after)) = d.stamps { self.watcher.tagged(d.path.clone(), before, after) }
                    // For a RAW photo, what is asked for beside it says so below, whoever wrote that.
                    if d.did == Did::Turned && !bridgecraft_core::entry::is_raw(&bridgecraft_core::entry::ext_of(&d.path)) { self.thumbs.refresh(&d.path) }
                    changed |= self.files.take_tags(d.path, d.ticket, t);
                }
                Err(e) if d.did == Did::Turned => self.message = format!("Couldn't rotate {}: {e}", fsutil::name_of(&d.path)),
                Err(e) if d.did == Did::Tagged => self.message = format!("Couldn't tag {}: {e}", fsutil::name_of(&d.path)),
                Err(e) => self.files.take_problem(d.path, d.ticket, e),
            }
        }
        while let Ok((p, ticket, f)) = self.tagger.facts.try_recv() {
            if self.files.facts.get(&p).is_some_and(|was| was.turn != f.turn) { self.thumbs.refresh(&p) }
            changed |= self.files.take_facts(p, ticket, f);
        }
        self.news |= changed;
        // Filtering a large folder takes a moment. While its files are being read,
        // leave most of the time to the window.
        const LARGE: usize = 1000;
        const REST: u32 = 5;
        let (since, took) = self.filtered;
        if !self.news || (self.files.entries.len() > LARGE && since.elapsed() < took * REST) { return }
        let start = Instant::now();
        self.files.refilter();
        (self.news, self.filtered) = (false, (Instant::now(), start.elapsed()));
        self.keep_reviewing();
    }

    /// If the picture under review left the view, carries on with the next one.
    pub fn keep_reviewing(&mut self) {
        if !self.review || self.files.current().is_some() { return }
        if let Some(i) = self.files.nearest(|_| true) { self.files.pick(i) }
        self.act(Act::Review(true));
    }

    /// Takes in what other apps did to the open place. Only what changed is touched.
    pub fn collect_news(&mut self) {
        self.collect_drives();
        self.collect_library(Duration::ZERO);
        self.take_opened(Duration::ZERO);
        self.take_put_back(Duration::ZERO);
        self.take_duplicates(Duration::ZERO);
        self.take_moved(Duration::ZERO);
        self.take_shared(Duration::ZERO);
        self.take_apps(Duration::ZERO);
        let mut listing = None;
        while let Ok(n) = self.watcher.news.try_recv() {
            match n {
                News::Listing(id, entries) => if self.watcher.is_current(id) { listing = Some(entries) },
                News::Picture(p) => self.thumbs.refresh(&p),
            }
        }
        let Some(entries) = listing else { return };
        let folders = |all: &[Entry]| all.iter().filter(|e| e.kind == Kind::Folder).map(|e| e.path.clone()).collect::<HashSet<_>>();
        if folders(&entries) != folders(&self.files.entries) { self.wilt() }
        self.trouble = None;
        // Something that assistants may not see could have come in while a picture is taken.
        self.remote.moved_on();
        self.files.replace(entries);
        self.keep_reviewing();
    }

    /// Shows or hides hidden files, here and in the tree, and remembers which.
    pub fn show_hidden(&mut self, on: bool) {
        self.look.hidden_files = on;
        self.replant();
        self.load();
        if let Err(e) = fsutil::remember(&hidden_files(&self.config), on) { self.message = format!("This won't be remembered: {e}") }
    }

    /// Shows the place that history now points at.
    pub fn enter(&mut self) {
        self.inside = false;
        self.files.leave();
        self.to_pick.clear();
        self.map.leave();
        self.timeline.leave();
        self.look.reveal = true;
        self.review = false;
        self.message.clear();
        // There is nothing to put on a map or a timeline there.
        if self.at_computer() && matches!(self.look.view, View::Map | View::Timeline) { self.set_view(View::Thumbnails) }
        self.remember();
        self.load();
    }
}

/// Whether this folder can be opened now. A drive that is off or asleep could keep the
/// window from starting, so it isn't waited for.
fn answers(ctx: &egui::Context, folder: &Path) -> bool {
    const PATIENCE: Duration = Duration::from_secs(1);
    let p = folder.to_path_buf();
    bridgecraft_core::background::wait(&crate::opening::away(ctx, move || disk::read_dir(&p).is_ok()), PATIENCE).unwrap_or(false)
}

const CELL: &str = "thumbnail size";
const SORT: &str = "sort";
const DOWN: &str = ", descending";
impl Bridge {
    /// How things looked when the app was last closed.
    pub fn recall_look(&mut self, from: &dyn eframe::Storage) {
        let cell = from.get_string(CELL).and_then(|c| c.parse::<f32>().ok()).filter(|c| c.is_finite());
        if let Some(c) = cell { self.look.cell = c.clamp(*crate::bars::CELLS.start(), *crate::bars::CELLS.end()) }
        let sort = from.get_string(SORT).unwrap_or_default();
        let (name, down) = sort.strip_suffix(DOWN).map_or((sort.as_str(), false), |s| (s, true));
        if let Some(by) = crate::bars::SORTS.iter().find(|s| s.1 == name) { self.files.sort_by(by.0, down) }
    }
}

/// There when the person asked to see hidden files. It holds nothing.
fn hidden_files(config: &Path) -> PathBuf { config.join("show-hidden-files") }

/// The folders most people have, where they exist.
fn standard_folders(home: &Path) -> Vec<(Icon, PathBuf)> {
    let movies = if cfg!(target_os = "macos") { "Movies" } else { "Videos" };
    [(Icon::Home, ""), (Icon::Screen, "Desktop"), (Icon::Page, "Documents"), (Icon::Download, "Downloads"), (Icon::Film, movies), (Icon::Picture, "Pictures")]
        .map(|(i, n)| (i, if n.is_empty() { home.to_path_buf() } else { home.join(n) })).into_iter().filter(|(_, p)| disk::is_dir(p)).collect()
}

impl eframe::App for Bridge {
    /// Runs before each frame, and also while the window is hidden behind others.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        if crate::mac_menu::about_asked() { self.act(crate::act::Act::Ask(Dialog::About)) }
        self.mind_closing(ctx);
        self.answer_assistants(ctx);
        self.report_start();
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) { self.frame(ui) }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { self.say_goodbye(); bridgecraft_core::pictures::stop_converting() }
    fn save(&mut self, to: &mut dyn eframe::Storage) { 
        to.set_string(CELL, self.look.cell.round().to_string());
        to.set_string(SORT, format!("{}{}", crate::bars::sort_name(self.files.sort.0), if self.files.sort.1 { DOWN } else { "" }));
    }
    /// Only the window and what `save` says. What egui itself keeps isn't worth a file.
    fn persist_egui_memory(&self) -> bool { false }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { color::BG.to_normalized_gamma_f32() }
}

impl Bridge {
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        #[cfg(debug_assertions)]
        self.self_shot(&ctx);
        self.thumbs.update(&ctx);
        self.collect_news();
        self.collect_tags();
        self.collect_downloads();
        self.collect_updates();
        self.collect_room();
        self.drives.watch(self.at_computer() || self.look.left_open && self.look.left_top == 1);
        if self.news { ctx.request_repaint_after(self.filtered.1) }
        self.remote.note_use(&ctx);
        if self.look.view != View::Map || self.review || self.in_room() { self.streets.rest() }
        let mut acts = Vec::new();
        if self.in_room() { self.room_keys(&ctx, &mut acts) } else { self.keys(&ctx, &mut acts) }
        if !self.review || self.in_room() { self.leave_closeup() }
        if self.in_room() { self.room_screen(ui, &mut acts) } else if self.review { self.review_screen(ui, &mut acts) } else { self.panels(ui, &mut acts) }
        // A room stays with the photos it was opened with.
        if !self.in_room() { self.drops(&ctx, &mut acts) }
        self.dialogs(&ctx, &mut acts);
        self.guard_pictures(&ctx);
        for a in acts { self.act(a) }
    }
}
