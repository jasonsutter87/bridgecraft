//! What the window knows, and how it takes in what happens in the background.
use crate::act::Act;
use crate::draw::Icon;
use crate::history::History;
use crate::listing::Listing;
use crate::tagger::Tagger;
use crate::text::place_name;
use crate::theme::{self, color, LABELS};
use crate::thumbs::{SHARP, Thumbs};
use crate::watch::{News, Watcher};
use bridgecraft_core::entry::{Entry, Kind};
use bridgecraft_core::library::{Library, Place};
use bridgecraft_core::{handoff, meta::Edit, places, rename};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View { Thumbnails, Details, List }

/// The small window that is open, if any.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dialog { None, Rename, NewFolder, Bin, Keys }

/// Shortcuts that the menus show. `COMMAND` is Ctrl outside the Mac.
pub mod shortcut {
    use super::{Key, KeyboardShortcut, Modifiers};
    const fn plain(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::NONE, k) }
    const fn cmd(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::COMMAND, k) }
    pub const OPEN: KeyboardShortcut = plain(Key::Enter);
    pub const REVIEW: KeyboardShortcut = plain(Key::Space);
    pub const RENAME: KeyboardShortcut = plain(Key::F2);
    pub const BIN: KeyboardShortcut = if cfg!(target_os = "macos") { cmd(Key::Backspace) } else { plain(Key::Delete) };
    pub const NEW_FOLDER: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::N);
    pub const SELECT_ALL: KeyboardShortcut = cmd(Key::A);
    pub const UNDO: KeyboardShortcut = cmd(Key::Z);
    pub const FIND: KeyboardShortcut = cmd(Key::F);
    pub const UP: KeyboardShortcut = cmd(Key::ArrowUp);
    pub const BACK: KeyboardShortcut = cmd(Key::OpenBracket);
    pub const FORWARD: KeyboardShortcut = cmd(Key::CloseBracket);
    pub const REFRESH: KeyboardShortcut = cmd(Key::R);
    /// 0 to 5 are ratings, 6 to 9 the first four labels.
    pub const DIGITS: [KeyboardShortcut; 10] = [cmd(Key::Num0), cmd(Key::Num1), cmd(Key::Num2), cmd(Key::Num3), cmd(Key::Num4),
        cmd(Key::Num5), cmd(Key::Num6), cmd(Key::Num7), cmd(Key::Num8), cmd(Key::Num9)];
}

/// What the app is told when it starts. Tests use folders of their own.
pub struct Setup { pub start: Option<PathBuf>, pub home: PathBuf, pub config: PathBuf }

impl Setup {
    pub fn on_this_computer(start: Option<PathBuf>) -> Setup {
        let home = places::home();
        let config = places::config(&home);
        Setup { start, home, config }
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
            view: View::Thumbnails, cell: 236.0, columns: 1, captions: true, grid_lines: false, thumb: SHARP, reveal: false,
            left_open: true, right_open: true, left_top: 0, left_bottom: 1, right_bottom: 0,
        }
    }
}

pub struct RenameBox { pub pattern: String, pub start: usize }

/// The open dialog, and what has been typed but not used yet.
pub struct Forms {
    pub dialog: Dialog,
    /// Move the keyboard to the search box in the next frame.
    pub find: bool,
    pub rename: RenameBox,
    pub new_folder: String,
    pub new_keyword: String,
    pub new_collection: String,
}

impl Default for Forms {
    fn default() -> Forms {
        let rename = RenameBox { pattern: "{name}_{n:3}".into(), start: 1 };
        Forms { dialog: Dialog::None, find: false, rename, new_folder: String::new(), new_keyword: String::new(), new_collection: String::new() }
    }
}

pub struct Bridge {
    pub history: History,
    pub files: Listing,
    pub look: Look,
    pub forms: Forms,
    pub review: bool,
    pub message: String,
    pub undo: Vec<rename::Step>,
    pub library: Library,
    /// None when the saved library can't be read, so that it is never written over.
    library_file: Option<PathBuf>,
    pub home: PathBuf,
    /// Desktop, Documents and the like.
    pub standard: Vec<(Icon, PathBuf)>,
    /// The folders inside each folder that was opened in the tree.
    pub tree: HashMap<PathBuf, Vec<PathBuf>>,
    pub apps: Vec<handoff::App>,
    pub thumbs: Thumbs,
    pub tagger: Tagger,
    watcher: Watcher,
    #[cfg(debug_assertions)]
    pub shot: Option<(PathBuf, std::time::Instant)>,
}

impl Bridge {
    pub fn new(ctx: &egui::Context, setup: Setup) -> Self {
        theme::apply(ctx);
        let Setup { start, home, config } = setup;
        let file = config.join("library.json");
        let (library, library_file, message) = match Library::load(&file) {
            Ok(l) => (l, Some(file), String::new()),
            Err(e) => (Library::default(), None, format!("Favorites and collections won't be saved: {e}")),
        };
        let start = start.filter(|p| p.is_dir()).unwrap_or_else(|| {
            let p = home.join("Pictures");
            if p.is_dir() { p } else { home.clone() }
        });
        let tagger = Tagger::new(ctx);
        let mut b = Bridge {
            history: History::new(Place::Folder(start)), files: Listing::default(), look: Look::default(), forms: Forms::default(),
            review: false, message, undo: vec![], library, library_file,
            standard: standard_folders(&home), home, tree: HashMap::new(), apps: handoff::installed(),
            thumbs: Thumbs::new(ctx), watcher: Watcher::new(tagger.reports.clone()), tagger,
            #[cfg(debug_assertions)]
            shot: std::env::var_os("BRIDGECRAFT_SHOT").map(|p| (p.into(), std::time::Instant::now())),
        };
        b.remember();
        b.load();
        b
    }

    /// Puts the open folder at the top of the recent ones.
    fn remember(&mut self) {
        const RECENT: usize = 12;
        let Place::Folder(p) = &self.history.place else { return };
        if self.library.recent.first() == Some(p) { return }
        let p = p.clone();
        self.change_library(|l| {
            l.recent.retain(|r| *r != p);
            l.recent.insert(0, p.clone());
            l.recent.truncate(RECENT);
        });
    }

    /// Changes the saved library, and takes in what other copies of the app saved.
    pub fn change_library(&mut self, change: impl Fn(&mut Library)) {
        let saved = self.library_file.as_ref().map(|f| Library::update(f, &change));
        match saved {
            Some(Ok(l)) => self.library = l,
            Some(Err(e)) => { change(&mut self.library); self.message = format!("Couldn't save collections: {e}") }
            None => change(&mut self.library),
        }
    }

    /// Takes in tags that finished reading or saving in the background.
    pub fn collect_tags(&mut self) {
        let mut changed = false;
        while let Ok(d) = self.tagger.done.try_recv() {
            if d.wrote { self.tagger.pending = self.tagger.pending.saturating_sub(1) }
            match d.result {
                Ok(t) => {
                    if let Some((before, after)) = d.stamps { self.watcher.tagged(d.path.clone(), before, after) }
                    changed |= self.files.take_tags(d.path, d.ticket, t);
                }
                Err(e) if d.wrote => self.message = format!("Couldn't tag {}: {e}", d.path.display()),
                Err(_) => {}
            }
        }
        while let Ok((p, ticket, f)) = self.tagger.facts.try_recv() { changed |= self.files.take_facts(p, ticket, f) }
        if changed { self.files.refilter(); self.keep_reviewing() }
    }

    /// If the picture under review left the view, carries on with the next one.
    pub fn keep_reviewing(&mut self) {
        if self.review && self.files.current().is_none() { self.files.pick(self.files.cursor); self.act(Act::Review(true)) }
    }

    /// Takes in what other apps did to the open place. Only what changed is touched.
    pub fn collect_news(&mut self) {
        let mut listing = None;
        while let Ok(n) = self.watcher.news.try_recv() {
            match n {
                News::Listing(id, entries) => if self.watcher.is_current(id) { listing = Some(entries) },
                News::Picture(p) => self.thumbs.refresh(&p),
            }
        }
        let Some(entries) = listing else { return };
        let folders = |all: &[Entry]| all.iter().filter(|e| e.kind == Kind::Folder).map(|e| e.path.clone()).collect::<HashSet<_>>();
        if folders(&entries) != folders(&self.files.entries) { self.tree.clear() }
        self.files.replace(entries);
        self.keep_reviewing();
    }

    /// Lists the open place again and reads everything in it. What was known about
    /// the files stays until the new readings arrive.
    pub fn load(&mut self) {
        self.thumbs.clear();
        self.tree.clear();
        let source = self.history.place.source(&self.library);
        let entries = source.list().unwrap_or_else(|e| { self.message = format!("Can't open {}: {e}", place_name(&self.history.place)); vec![] });
        self.files.replace(entries);
        self.watcher.watch(source, self.files.entries.clone());
        self.tagger.read(self.files.entries.iter().filter(|e| e.kind != Kind::Folder).map(|e| e.path.clone()).collect());
    }

    /// Shows the place that history now points at.
    pub fn enter(&mut self) {
        self.files.leave();
        self.look.reveal = true;
        self.review = false;
        self.message.clear();
        self.remember();
        self.load();
    }

    fn keys(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if self.forms.dialog != Dialog::None {
            if ctx.input(|i| i.key_pressed(Key::Escape)) { acts.push(Act::Ask(Dialog::None)) }
            return;
        }
        if ctx.memory(|m| m.focused().is_some()) || egui::Popup::is_any_open(ctx) { return }
        let row = if self.review { 1 } else { self.look.columns as isize };
        let some = !self.files.selected.is_empty();
        ctx.input_mut(|i| {
            for (n, s) in shortcut::DIGITS.iter().enumerate() {
                let hit = i.consume_shortcut(s) || (self.review && i.consume_key(Modifiers::NONE, s.logical_key));
                if hit { acts.push(Act::Tag(if n <= 5 { Edit::Rating(n as i8) } else { Edit::Label(LABELS[n - 6].0.into()) })) }
            }
            for (s, a) in [
                (shortcut::UP, Act::Up), (shortcut::BACK, Act::Back), (shortcut::FORWARD, Act::Forward), (shortcut::REFRESH, Act::Refresh),
                (shortcut::SELECT_ALL, Act::SelectAll), (shortcut::UNDO, Act::UndoRename), (shortcut::FIND, Act::Find),
                (shortcut::REVIEW, Act::Review(!self.review)), (shortcut::OPEN, Act::Open),
            ] { if i.consume_shortcut(&s) { acts.push(a) } }
            let asks = [(shortcut::NEW_FOLDER, Dialog::NewFolder, self.can_add_folder()), (shortcut::RENAME, Dialog::Rename, some), (shortcut::BIN, Dialog::Bin, some)];
            for (s, d, can) in asks { if i.consume_shortcut(&s) && can { acts.push(Act::Ask(d)) } }
            let mut hit = |k: Key| i.consume_key(Modifiers::NONE, k);
            for (k, by) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1), (Key::ArrowUp, -row), (Key::ArrowDown, row)] {
                if hit(k) { acts.push(Act::Step(by)) }
            }
            if hit(Key::Escape) { acts.push(Act::Review(false)) }
        });
    }

}

/// The folders most people have, where they exist.
fn standard_folders(home: &Path) -> Vec<(Icon, PathBuf)> {
    let movies = if cfg!(target_os = "macos") { "Movies" } else { "Videos" };
    [(Icon::Home, ""), (Icon::Screen, "Desktop"), (Icon::Page, "Documents"), (Icon::Download, "Downloads"), (Icon::Film, movies), (Icon::Picture, "Pictures")]
        .map(|(i, n)| (i, if n.is_empty() { home.to_path_buf() } else { home.join(n) })).into_iter().filter(|(_, p)| p.is_dir()).collect()
}

impl eframe::App for Bridge {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) { self.frame(ui) }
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
        let mut acts = Vec::new();
        self.keys(&ctx, &mut acts);
        if self.review { self.review_screen(ui, &mut acts) } else { self.panels(ui, &mut acts) }
        self.dialogs(&ctx, &mut acts);
        for a in acts { self.act(a) }
    }
}
