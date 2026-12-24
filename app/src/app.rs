//! What the window knows, and what each action does to it.
use crate::tagger::{Edit, Tagger, Ticket};
use crate::draw::Icon;
use crate::thumbs::{self, Thumbs};
use crate::watch::{News, Watcher};
use bridgecraft_core::entry::{self, Entry, Kind, SortBy};
use bridgecraft_core::facts::Facts;
use bridgecraft_core::filter::{Counts, Filter};
use bridgecraft_core::{bin, handoff, library::Library, rename, xmp::Tags};
use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Place { Folder(PathBuf), Collection(String) }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View { Thumbnails, Details, List }

/// The small window that is open, if any.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dialog { None, Rename, NewFolder, Bin, Keys }

pub enum Act {
    Go(Place), Back, Forward, Up, Refresh,
    Click(usize, Modifiers), Pick(usize), Step(isize), SelectAll, SelectNone,
    Open, OpenIn(usize), Tag(Edit), Review(bool),
    Sort(SortBy, bool), Favorite(PathBuf),
    NewCollection(String), AddTo(String), TakeOut, DeleteCollection(String),
    Rename, UndoRename, NewFolder(String), Bin,
    Ask(Dialog), Find, View(View),
}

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

/// How a shortcut reads in a menu.
pub fn keys_text(ctx: &egui::Context, k: KeyboardShortcut) -> String {
    ctx.format_shortcut(&k).replace("OpenBracket", "[").replace("CloseBracket", "]")
}

/// "1 file", "2 files".
pub fn count(n: usize, what: &str) -> String { format!("{n} {what}{}", if n == 1 { "" } else { "s" }) }

/// Dark colours from brand/tokens.
pub mod color {
    use super::Color32;
    pub const BG: Color32 = Color32::from_rgb(27, 27, 29);
    pub const PANEL: Color32 = Color32::from_rgb(34, 34, 37);
    pub const SURFACE: Color32 = Color32::from_rgb(41, 41, 44);
    pub const BORDER: Color32 = Color32::from_rgb(60, 60, 65);
    pub const TEXT: Color32 = Color32::from_rgb(236, 236, 238);
    pub const MUTED: Color32 = Color32::from_rgb(171, 171, 177);
    pub const CONTROL: Color32 = Color32::from_rgb(133, 133, 141);
    pub const GOLD: Color32 = Color32::from_rgb(243, 200, 119);
    pub const TEAL: Color32 = Color32::from_rgb(15, 107, 114);
}

pub struct RenameBox { pub pattern: String, pub start: usize }

pub struct Bridge {
    pub place: Place,
    past: Vec<Place>,
    future: Vec<Place>,
    pub entries: Vec<Entry>,
    /// Indexes into `entries` that pass the filter, in order.
    pub shown: Vec<usize>,
    pub tags: HashMap<PathBuf, Tags>,
    pub facts: HashMap<PathBuf, Facts>,
    /// How new the tags and facts shown for each file are.
    newest: [HashMap<PathBuf, Ticket>; 2],
    pub selected: HashSet<PathBuf>,
    pub cursor: usize,
    anchor: usize,
    pub reveal: bool,
    pub filter: Filter,
    pub counts: Counts,
    /// Keeps the filter when the folder changes.
    pub keep_filter: bool,
    pub sort: (SortBy, bool),
    pub thumbs: Thumbs,
    pub tagger: Tagger,
    watcher: Watcher,
    pub library: Library,
    library_file: Option<PathBuf>,
    pub apps: Vec<handoff::App>,
    pub home: PathBuf,
    pub tree: HashMap<PathBuf, Vec<PathBuf>>,
    pub review: bool,
    pub view: View,
    pub cell: f32,
    pub columns: usize,
    pub captions: bool,
    pub grid_lines: bool,
    /// The size thumbnails are decoded at.
    pub thumb: u32,
    pub left_open: bool,
    pub right_open: bool,
    pub standard: Vec<(Icon, PathBuf)>,
    pub left_top: usize,
    pub left_bottom: usize,
    pub right_bottom: usize,
    pub new_keyword: String,
    pub new_collection: String,
    pub dialog: Dialog,
    pub find: bool,
    pub new_folder: String,
    pub rename: RenameBox,
    pub undo: Vec<rename::Step>,
    pub message: String,
    #[cfg(debug_assertions)]
    shot: Option<(PathBuf, std::time::Instant)>,
}

impl Bridge {
    pub fn new(ctx: &egui::Context, start: Option<PathBuf>) -> Self {
        ctx.set_theme(egui::Theme::Dark);
        ctx.all_styles_mut(|s| {
            let v = &mut s.visuals;
            v.selection.bg_fill = color::TEAL;
            v.selection.stroke.color = Color32::WHITE;
            v.panel_fill = color::BG;
            v.window_fill = color::SURFACE;
            v.weak_text_color = Some(color::MUTED);
            v.widgets.noninteractive.fg_stroke.color = color::TEXT;
            v.widgets.noninteractive.bg_stroke.color = color::BORDER;
            v.widgets.inactive.fg_stroke.color = color::TEXT;
        });
        // The brand font first; egui's own fonts still cover what it lacks.
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert("brand".into(), std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/FamiljenGrotesk.ttf"))));
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "brand".into());
        ctx.set_fonts(fonts);
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(|| "/".into());
        let config = std::env::var_os("BRIDGECRAFT_HOME").map(PathBuf::from).unwrap_or_else(|| {
            if cfg!(target_os = "macos") { home.join("Library/Application Support/BridgeCraft") }
            else if cfg!(windows) { std::env::var_os("APPDATA").map_or_else(|| home.join("AppData/Roaming"), PathBuf::from).join("BridgeCraft") } else { home.join(".config/bridgecraft") }
        });
        let file = config.join("library.json");
        let (library, library_file, message) = match Library::load(&file) {
            Ok(l) => (l, Some(file), String::new()),
            Err(e) => (Library::default(), None, format!("Favorites and collections won't be saved: {e}")),
        };
        let start = start.filter(|p| p.is_dir()).unwrap_or_else(|| {
            let p = home.join("Pictures");
            if p.is_dir() { p } else { home.clone() }
        });
        let movies = if cfg!(target_os = "macos") { "Movies" } else { "Videos" };
        let standard = [(Icon::Home, ""), (Icon::Screen, "Desktop"), (Icon::Page, "Documents"), (Icon::Download, "Downloads"), (Icon::Film, movies), (Icon::Picture, "Pictures")]
            .map(|(i, n)| (i, if n.is_empty() { home.clone() } else { home.join(n) })).into_iter().filter(|(_, p)| p.is_dir()).collect();
        let tagger = Tagger::new(ctx);
        let mut b = Bridge {
            place: Place::Folder(start), past: vec![], future: vec![], entries: vec![], shown: vec![],
            tags: HashMap::new(), facts: HashMap::new(), newest: Default::default(), selected: HashSet::new(), cursor: 0, anchor: 0, reveal: false,
            filter: Filter::default(), counts: Counts::new(), keep_filter: false, sort: (SortBy::Name, false),
            thumbs: Thumbs::new(ctx), watcher: Watcher::new(tagger.reports.clone()), tagger, library, library_file,
            apps: handoff::installed(), home, tree: HashMap::new(),
            review: false, view: View::Thumbnails, cell: 236.0, columns: 1, captions: true, grid_lines: false, thumb: thumbs::SHARP,
            left_open: true, right_open: true, standard, left_top: 0, left_bottom: 1, right_bottom: 0,
            new_keyword: String::new(), new_collection: String::new(),
            dialog: Dialog::None, find: false, new_folder: String::new(),
            rename: RenameBox { pattern: "{name}_{n:3}".into(), start: 1 }, undo: vec![], message,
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
        let Place::Folder(p) = &self.place else { return };
        if self.library.recent.first() == Some(p) { return }
        self.library.recent.retain(|r| r != p);
        self.library.recent.insert(0, p.clone());
        self.library.recent.truncate(RECENT);
        self.save_library();
    }

    pub fn tags_of(&self, p: &Path) -> Tags { self.tags.get(p).cloned().unwrap_or_default() }
    pub fn current(&self) -> Option<&Entry> {
        self.shown.get(self.cursor).map(|&i| &self.entries[i]).filter(|e| self.selected.contains(&e.path))
    }
    pub fn selection(&self) -> impl Iterator<Item = &Entry> {
        self.shown.iter().map(|&i| &self.entries[i]).filter(|e| self.selected.contains(&e.path))
    }
    /// Selected files, without folders, in the order they are shown.
    fn selected_files(&self) -> Vec<PathBuf> {
        self.selection().filter(|e| e.kind != Kind::Folder).map(|e| e.path.clone()).collect()
    }

    /// Takes in tags that finished reading or saving in the background.
    pub fn collect_tags(&mut self) {
        let mut changed = false;
        while let Ok(d) = self.tagger.done.try_recv() {
            if d.wrote { self.tagger.pending = self.tagger.pending.saturating_sub(1) }
            match d.result {
                Ok(t) => {
                    if let Some((before, after)) = d.stamps { self.watcher.tagged(d.path.clone(), before, after) }
                    if newer(&mut self.newest[0], &d.path, d.ticket) && self.tags.get(&d.path) != Some(&t) { self.tags.insert(d.path, t); changed = true }
                }
                Err(e) if d.wrote => self.message = format!("Couldn't tag {}: {e}", d.path.display()),
                Err(_) => {}
            }
        }
        while let Ok((p, ticket, f)) = self.tagger.facts.try_recv() {
            if newer(&mut self.newest[1], &p, ticket) && self.facts.get(&p) != Some(&f) { self.facts.insert(p, f); changed = true }
        }
        if changed { self.refilter(); self.keep_reviewing() }
    }

    /// If the picture under review left the view, carries on with the next one.
    fn keep_reviewing(&mut self) {
        if self.review && self.current().is_none() { self.pick(self.cursor); self.act(Act::Review(true)) }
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
        let Some(mut entries) = listing else { return };
        let here: HashSet<&PathBuf> = entries.iter().map(|e| &e.path).collect();
        self.tags.retain(|p, _| here.contains(p));
        self.facts.retain(|p, _| here.contains(p));
        let folders = |all: &[Entry]| all.iter().filter(|e| e.kind == Kind::Folder).map(|e| e.path.clone()).collect::<HashSet<_>>();
        if folders(&entries) != folders(&self.entries) { self.tree.clear() }
        entry::sort(&mut entries, self.sort.0, self.sort.1);
        let at = self.places();
        self.entries = entries;
        self.show(at);
        self.keep_reviewing();
    }

    fn load(&mut self) {
        let at = self.places();
        self.thumbs.clear();
        self.tags.clear();
        self.facts.clear();
        self.tree.clear();
        self.entries = match &self.place {
            Place::Folder(p) => entry::scan(p).unwrap_or_else(|e| { self.message = format!("Can't open {}: {e}", p.display()); vec![] }),
            Place::Collection(n) => self.library.collections.get(n).into_iter().flatten().filter_map(|p| entry::load(p)).collect(),
        };
        entry::sort(&mut self.entries, self.sort.0, self.sort.1);
        let files = if let Place::Collection(n) = &self.place { self.library.collections.get(n).cloned().unwrap_or_default() } else { vec![] };
        self.watcher.watch(self.place.clone(), files, self.entries.clone());
        self.tagger.read(self.entries.iter().filter(|e| e.kind != Kind::Folder).map(|e| e.path.clone()).collect());
        self.show(at);
    }

    pub fn refilter(&mut self) { let at = self.places(); self.show(at) }

    /// The files at the cursor and at the anchor. Ask before reordering `entries`.
    fn places(&self) -> [Option<PathBuf>; 2] {
        [self.cursor, self.anchor].map(|n| self.shown.get(n).and_then(|&i| self.entries.get(i)).map(|e| e.path.clone()))
    }

    /// Applies the filter, and puts the cursor and anchor back on their files.
    fn show(&mut self, at: [Option<PathBuf>; 2]) {
        let (none, unread) = (Tags::default(), Facts::default());
        self.shown = (0..self.entries.len())
            .filter(|&i| {
                let e = &self.entries[i];
                self.filter.allows(e, self.tags.get(&e.path).unwrap_or(&none), self.facts.get(&e.path).unwrap_or(&unread))
            }).collect();
        let visible: HashSet<&PathBuf> = self.shown.iter().map(|&i| &self.entries[i].path).collect();
        self.selected.retain(|p| visible.contains(p));
        self.counts = self.filter.count(&self.entries, &self.tags, &self.facts);
        let [cursor, anchor] = at.map(|p| p.and_then(|p| self.shown.iter().position(|&i| self.entries[i].path == p)));
        let last = self.shown.len().saturating_sub(1);
        self.cursor = cursor.unwrap_or(self.cursor).min(last);
        self.anchor = anchor.unwrap_or(self.anchor).min(last);
    }

    fn go(&mut self, to: Place) {
        self.place = to;
        self.selected.clear();
        (self.cursor, self.anchor, self.reveal) = (0, 0, true);
        if !self.keep_filter { self.filter.clear() }
        self.review = false;
        self.message.clear();
        self.remember();
        self.load();
    }

    fn pick(&mut self, i: usize) {
        let Some(&e) = self.shown.get(i) else { return };
        self.selected = HashSet::from([self.entries[e].path.clone()]);
        (self.cursor, self.anchor) = (i, i);
    }

    fn save_library(&mut self) {
        if let Some(f) = &self.library_file {
            if let Err(e) = self.library.save(f) { self.message = format!("Couldn't save collections: {e}") }
        }
    }

    fn run_rename(&mut self, steps: Vec<rename::Step>, undoing: bool) {
        if self.tagger.pending > 0 { self.message = "Still saving tags. Try again in a moment.".into(); return }
        if let Err(e) = rename::apply(&steps) { self.message = format!("Nothing was renamed: {e}"); self.load(); return }
        self.library.follow(&steps);
        self.save_library();
        self.selected = steps.iter().map(|s| s.to.clone()).collect();
        self.message = format!("{} {}", if undoing { "Restored" } else { "Renamed" }, count(steps.len(), "file"));
        self.undo = if undoing { vec![] } else { steps.into_iter().map(|s| rename::Step { from: s.to, to: s.from }).collect() };
        self.dialog = Dialog::None;
        self.load();
    }

    pub fn act(&mut self, a: Act) {
        match a {
            Act::Go(p) => if p != self.place { self.past.push(self.place.clone()); self.future.clear(); self.go(p) },
            Act::Back => if let Some(p) = self.past.pop() { self.future.push(self.place.clone()); self.go(p) },
            Act::Forward => if let Some(p) = self.future.pop() { self.past.push(self.place.clone()); self.go(p) },
            Act::Up => if let Place::Folder(p) = &self.place {
                if let Some(up) = p.parent() { let up = up.to_path_buf(); self.act(Act::Go(Place::Folder(up))) }
            },
            Act::Refresh => { self.thumbs.clear_all(); self.load() }
            Act::Pick(i) => self.pick(i),
            Act::Click(i, m) => {
                let Some(&e) = self.shown.get(i) else { return };
                if m.shift {
                    let (a, b) = (self.anchor.min(i), self.anchor.max(i));
                    self.selected = self.shown[a..=b].iter().map(|&e| self.entries[e].path.clone()).collect();
                    self.cursor = i;
                } else if m.command {
                    let p = self.entries[e].path.clone();
                    if !self.selected.remove(&p) { self.selected.insert(p); }
                    (self.cursor, self.anchor) = (i, i);
                } else { self.pick(i) }
            }
            Act::Step(by) => if !self.shown.is_empty() {
                let to = if self.selected.is_empty() { 0 } else { self.cursor.saturating_add_signed(by).min(self.shown.len() - 1) };
                self.pick(to);
                self.reveal = true;
            },
            Act::SelectAll => self.selected = self.shown.iter().map(|&i| self.entries[i].path.clone()).collect(),
            Act::SelectNone => self.selected.clear(),
            Act::Ask(d) => { self.dialog = d; if d == Dialog::NewFolder { self.new_folder.clear() } }
            Act::Find => self.find = true,
            Act::View(v) => (self.view, self.reveal) = (v, true),
            Act::NewFolder(name) => if let Place::Folder(p) = &self.place {
                match rename::new_folder(p, name.trim()) {
                    Ok(made) => {
                        self.dialog = Dialog::None;
                        self.message.clear();
                        self.load();
                        if let Some(i) = self.shown.iter().position(|&i| self.entries[i].path == made) { self.pick(i); self.reveal = true }
                    }
                    Err(e) => self.message = e,
                }
            },
            Act::Bin => {
                self.dialog = Dialog::None;
                if self.tagger.pending > 0 { self.message = "Still saving tags. Try again in a moment.".into(); return }
                let going: Vec<PathBuf> = self.selection().map(|e| e.path.clone()).collect();
                if going.is_empty() { return }
                self.message = bin::discard(&going).map_or_else(|e| format!("Couldn't move {e}"), |_| format!("Moved {} to the {}", count(going.len(), "item"), bin::NAME));
                self.load();
                // While reviewing, carry on with the next picture.
                self.keep_reviewing();
            }
            Act::Open => {
                let Some(e) = self.current().cloned() else { return };
                if e.kind == Kind::Folder { return self.act(Act::Go(Place::Folder(e.path))) }
                let files = self.selected_files();
                self.message = handoff::open_default(&files).map_or_else(|e| e, |_| format!("Opened {}", count(files.len(), "file")));
            }
            Act::OpenIn(i) => {
                let files = self.selected_files();
                let (Some(app), false) = (self.apps.get(i), files.is_empty()) else { return };
                self.message = handoff::open(app, &files).map_or_else(|e| e, |_| format!("Sent {} to {}", count(files.len(), "file"), app.name));
            }
            Act::Tag(edit) => for p in self.selected_files() { self.tagger.edit(p, edit.clone()) },
            Act::Review(on) => {
                self.review = on && self.current().is_some_and(|e| thumbs::can_show(e.kind));
                self.reveal = true;
            }
            Act::Sort(by, down) => { self.sort = (by, down); let at = self.places(); entry::sort(&mut self.entries, by, down); self.show(at) }
            Act::Favorite(p) => {
                if let Some(i) = self.library.favorites.iter().position(|f| *f == p) { self.library.favorites.remove(i); }
                else { self.library.favorites.push(p) }
                self.save_library();
            }
            Act::NewCollection(n) => {
                let n = n.trim().to_owned();
                if n.is_empty() { return }
                self.library.collections.entry(n.clone()).or_default();
                self.act(Act::AddTo(n));
            }
            Act::AddTo(n) => {
                let files = self.selected_files();
                let c = self.library.collections.entry(n).or_default();
                for f in files { if !c.contains(&f) { c.push(f) } }
                self.save_library();
            }
            Act::TakeOut => if let Place::Collection(n) = &self.place {
                if let Some(c) = self.library.collections.get_mut(n) { c.retain(|p| !self.selected.contains(p)) }
                self.save_library();
                self.load();
            },
            Act::DeleteCollection(n) => {
                self.library.collections.remove(&n);
                self.save_library();
                self.past.retain(|p| *p != Place::Collection(n.clone()));
                self.future.retain(|p| *p != Place::Collection(n.clone()));
                if self.place == Place::Collection(n) { let h = self.home.clone(); self.go(Place::Folder(h)) }
            }
            Act::Rename => match rename::plan(&self.selected_files(), &self.rename.pattern, self.rename.start) {
                Ok(s) => self.run_rename(s, false),
                Err(e) => self.message = e,
            },
            Act::UndoRename => { let s = self.undo.clone(); if !s.is_empty() { self.run_rename(s, true) } }
        }
    }

    pub fn rename_plan(&self) -> Result<Vec<rename::Step>, String> {
        rename::plan(&self.selected_files(), &self.rename.pattern, self.rename.start)
    }

    fn keys(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if self.dialog != Dialog::None {
            if ctx.input(|i| i.key_pressed(Key::Escape)) { acts.push(Act::Ask(Dialog::None)) }
            return;
        }
        if ctx.memory(|m| m.focused().is_some()) || egui::Popup::is_any_open(ctx) { return }
        let row = if self.review { 1 } else { self.columns as isize };
        let some = !self.selected.is_empty();
        ctx.input_mut(|i| {
            for (n, s) in shortcut::DIGITS.iter().enumerate() {
                let hit = i.consume_shortcut(s) || (self.review && i.consume_key(Modifiers::NONE, s.logical_key));
                if hit { acts.push(Act::Tag(if n <= 5 { Edit::Rating(n as i8) } else { Edit::Label(crate::panels::LABELS[n - 6].0.into()) })) }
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

    pub fn can_go(&self, forward: bool) -> bool { !if forward { &self.future } else { &self.past }.is_empty() }
    pub fn can_add_folder(&self) -> bool { matches!(self.place, Place::Folder(_)) }

    /// Debug builds can photograph their own window: set BRIDGECRAFT_SHOT to a PNG path.
    #[cfg(debug_assertions)]
    fn self_shot(&mut self, ctx: &egui::Context) {
        const SETTLE: u64 = 3;
        let Some((path, since)) = &self.shot else { return };
        if self.selected.is_empty() && !self.shown.is_empty() {
            let first = self.shown.iter().position(|&i| thumbs::can_show(self.entries[i].kind)).unwrap_or(0);
            self.selected.insert(self.entries[self.shown[first]].path.clone());
            self.cursor = first;
        }
        if std::env::var_os("BRIDGECRAFT_SHOT_REVIEW").is_some() { self.review = true }
        match std::env::var("BRIDGECRAFT_SHOT_VIEW").as_deref() { Ok("details") => self.view = View::Details, Ok("list") => self.view = View::List, _ => {} }
        // A layout width such as 1920, whatever the size of this screen.
        if let Some(w) = std::env::var("BRIDGECRAFT_SHOT_WIDTH").ok().and_then(|w| w.parse::<f32>().ok()) {
            let now = ctx.content_rect().width() * ctx.zoom_factor();
            ctx.set_zoom_factor(now / w);
        }
        if since.elapsed().as_secs() >= SETTLE {
            let (path, done) = (path.clone(), ctx.clone());
            self.shot = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let bytes: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                if let Err(e) = image::save_buffer(&path, &bytes, img.resolution()[0] as u32, img.resolution()[1] as u32, image::ColorType::Rgba8) {
                    eprintln!("screenshot failed: {e}");
                }
                done.send_viewport_cmd(egui::ViewportCommand::Close);
                done.request_repaint();
            })));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
}

/// Whether this ticket is the newest for the file, and if so, notes it.
fn newer(newest: &mut HashMap<PathBuf, Ticket>, path: &Path, ticket: Ticket) -> bool {
    if newest.get(path).is_some_and(|t| *t > ticket) { return false }
    newest.insert(path.to_path_buf(), ticket);
    true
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
