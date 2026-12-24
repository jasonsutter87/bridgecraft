//! What the window knows, and what each action does to it.
use crate::tagger::{Edit, Tagger};
use crate::thumbs::{self, Thumbs};
use bridgecraft_core::entry::{self, Entry, Kind, SortBy};
use bridgecraft_core::{handoff, library::Library, rename, xmp::Tags};
use eframe::egui::{self, Key, Modifiers};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Place { Folder(PathBuf), Collection(String) }

pub enum Act {
    Go(Place), Back, Forward, Up, Refresh,
    Click(usize, Modifiers), Pick(usize), Step(isize), SelectAll,
    Open, OpenIn(usize), Tag(Edit), Review(bool),
    Sort(SortBy, bool), Favorite(PathBuf),
    NewCollection(String), AddTo(String), TakeOut, DeleteCollection(String),
    Rename, UndoRename,
}

#[derive(Default)]
pub struct Filter {
    pub text: String,
    pub ratings: BTreeSet<i8>,
    pub labels: BTreeSet<String>,
    pub kinds: HashSet<Kind>,
    pub keywords: BTreeSet<String>,
}

impl Filter {
    fn allows(&self, e: &Entry, t: &Tags) -> bool {
        let text = self.text.trim().to_lowercase();
        (text.is_empty() || e.name.to_lowercase().contains(&text) || t.keywords.iter().any(|k| k.to_lowercase().contains(&text)))
            && (self.ratings.is_empty() || (e.kind != Kind::Folder && self.ratings.contains(&t.rating)))
            && (self.labels.is_empty() || self.labels.contains(&t.label))
            && (self.kinds.is_empty() || self.kinds.contains(&e.kind))
            && (self.keywords.is_empty() || t.keywords.iter().any(|k| self.keywords.contains(k)))
    }
}

pub struct RenameBox { pub open: bool, pub pattern: String, pub start: usize }

pub struct Bridge {
    pub place: Place,
    past: Vec<Place>,
    future: Vec<Place>,
    pub entries: Vec<Entry>,
    /// Indexes into `entries` that pass the filter, in order.
    pub shown: Vec<usize>,
    pub tags: HashMap<PathBuf, Tags>,
    pub selected: HashSet<PathBuf>,
    pub cursor: usize,
    anchor: usize,
    pub reveal: bool,
    pub filter: Filter,
    pub sort: (SortBy, bool),
    pub thumbs: Thumbs,
    pub tagger: Tagger,
    pub library: Library,
    library_file: Option<PathBuf>,
    pub apps: Vec<handoff::App>,
    pub home: PathBuf,
    pub tree: HashMap<PathBuf, Vec<PathBuf>>,
    pub review: bool,
    pub cell: f32,
    pub columns: usize,
    pub left_top: usize,
    pub left_bottom: usize,
    pub right_bottom: usize,
    pub new_keyword: String,
    pub new_collection: String,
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
            // "River teal", from brand/tokens
            s.visuals.selection.bg_fill = egui::Color32::from_rgb(15, 107, 114);
            s.visuals.selection.stroke.color = egui::Color32::WHITE;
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
        let mut b = Bridge {
            place: Place::Folder(start), past: vec![], future: vec![], entries: vec![], shown: vec![],
            tags: HashMap::new(), selected: HashSet::new(), cursor: 0, anchor: 0, reveal: false,
            filter: Filter::default(), sort: (SortBy::Name, false),
            thumbs: Thumbs::new(ctx), tagger: Tagger::new(ctx), library, library_file,
            apps: handoff::installed(), home, tree: HashMap::new(),
            review: false, cell: 170.0, columns: 1, left_top: 0, left_bottom: 0, right_bottom: 0,
            new_keyword: String::new(), new_collection: String::new(),
            rename: RenameBox { open: false, pattern: "{name}_{n:3}".into(), start: 1 }, undo: vec![], message,
            #[cfg(debug_assertions)]
            shot: std::env::var_os("BRIDGECRAFT_SHOT").map(|p| (p.into(), std::time::Instant::now())),
        };
        b.load();
        b
    }

    pub fn tags_of(&self, p: &Path) -> Tags { self.tags.get(p).cloned().unwrap_or_default() }
    pub fn current(&self) -> Option<&Entry> {
        self.shown.get(self.cursor).map(|&i| &self.entries[i]).filter(|e| self.selected.contains(&e.path))
    }
    /// Selected files, without folders, in the order they are shown.
    fn selected_files(&self) -> Vec<PathBuf> {
        self.shown.iter().map(|&i| &self.entries[i])
            .filter(|e| e.kind != Kind::Folder && self.selected.contains(&e.path)).map(|e| e.path.clone()).collect()
    }

    /// Takes in tags that finished reading or saving in the background.
    pub fn collect_tags(&mut self) {
        let mut changed = false;
        while let Ok(d) = self.tagger.done.try_recv() {
            if d.wrote { self.tagger.pending = self.tagger.pending.saturating_sub(1) }
            match d.result {
                Ok(t) => { self.tags.insert(d.path, t); changed = true }
                Err(e) if d.wrote => self.message = format!("Couldn't tag {}: {e}", d.path.display()),
                Err(_) => {}
            }
        }
        if changed { self.refilter() }
    }

    fn load(&mut self) {
        self.thumbs.clear();
        self.tags.clear();
        self.tree.clear();
        self.entries = match &self.place {
            Place::Folder(p) => entry::scan(p).unwrap_or_else(|e| { self.message = format!("Can't open {}: {e}", p.display()); vec![] }),
            Place::Collection(n) => self.library.collections.get(n).into_iter().flatten().filter_map(|p| entry::load(p)).collect(),
        };
        entry::sort(&mut self.entries, self.sort.0, self.sort.1);
        self.tagger.read(self.entries.iter().filter(|e| e.kind != Kind::Folder).map(|e| e.path.clone()).collect());
        self.refilter();
    }

    pub fn refilter(&mut self) {
        let at = self.shown.get(self.cursor).and_then(|&i| self.entries.get(i)).map(|e| e.path.clone());
        let none = Tags::default();
        self.shown = (0..self.entries.len())
            .filter(|&i| self.filter.allows(&self.entries[i], self.tags.get(&self.entries[i].path).unwrap_or(&none))).collect();
        let visible: HashSet<&PathBuf> = self.shown.iter().map(|&i| &self.entries[i].path).collect();
        self.selected.retain(|p| visible.contains(p));
        let found = at.and_then(|p| self.shown.iter().position(|&i| self.entries[i].path == p));
        self.cursor = found.unwrap_or(self.cursor).min(self.shown.len().saturating_sub(1));
        self.anchor = self.anchor.min(self.shown.len().saturating_sub(1));
    }

    fn go(&mut self, to: Place) {
        self.place = to;
        self.selected.clear();
        (self.cursor, self.anchor, self.reveal) = (0, 0, true);
        self.filter = Filter::default();
        self.review = false;
        self.message.clear();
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
        self.message = format!("{} {} files", if undoing { "Restored" } else { "Renamed" }, steps.len());
        self.undo = if undoing { vec![] } else { steps.into_iter().map(|s| rename::Step { from: s.to, to: s.from }).collect() };
        self.rename.open = false;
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
            Act::Refresh => self.load(),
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
            Act::Open => {
                let Some(e) = self.current().cloned() else { return };
                if e.kind == Kind::Folder { return self.act(Act::Go(Place::Folder(e.path))) }
                let files = self.selected_files();
                self.message = handoff::open_default(&files).map_or_else(|e| e, |_| format!("Opened {} files", files.len()));
            }
            Act::OpenIn(i) => {
                let files = self.selected_files();
                let (Some(app), false) = (self.apps.get(i), files.is_empty()) else { return };
                self.message = handoff::open(app, &files).map_or_else(|e| e, |_| format!("Sent {} files to {}", files.len(), app.name));
            }
            Act::Tag(edit) => for p in self.selected_files() { self.tagger.edit(p, edit.clone()) },
            Act::Review(on) => {
                self.review = on && self.current().is_some_and(|e| thumbs::can_show(e.kind));
                self.reveal = true;
            }
            Act::Sort(by, down) => { self.sort = (by, down); entry::sort(&mut self.entries, by, down); self.refilter() }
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
        if self.rename.open || ctx.memory(|m| m.focused().is_some()) { return }
        let row = if self.review { 1 } else { self.columns as isize };
        ctx.input_mut(|i| {
            let mut hit = |m: Modifiers, k: Key| i.consume_key(m, k);
            for (k, by) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1), (Key::ArrowUp, -row), (Key::ArrowDown, row)] {
                if hit(Modifiers::NONE, k) { acts.push(Act::Step(by)) }
            }
            let digits = [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5];
            for (n, k) in digits.into_iter().enumerate() {
                if hit(Modifiers::COMMAND, k) || (self.review && hit(Modifiers::NONE, k)) { acts.push(Act::Tag(Edit::Rating(n as i8))) }
            }
            for (n, k) in [Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().enumerate() {
                if hit(Modifiers::COMMAND, k) || (self.review && hit(Modifiers::NONE, k)) {
                    acts.push(Act::Tag(Edit::Label(crate::panels::LABELS[n].0.into())));
                }
            }
            if hit(Modifiers::NONE, Key::Space) { acts.push(Act::Review(!self.review)) }
            if hit(Modifiers::NONE, Key::Escape) { acts.push(Act::Review(false)) }
            if hit(Modifiers::NONE, Key::Enter) { acts.push(Act::Open) }
            if hit(Modifiers::COMMAND, Key::A) { acts.push(Act::SelectAll) }
            if hit(Modifiers::COMMAND, Key::ArrowUp) { acts.push(Act::Up) }
            if hit(Modifiers::COMMAND, Key::OpenBracket) { acts.push(Act::Back) }
            if hit(Modifiers::COMMAND, Key::CloseBracket) { acts.push(Act::Forward) }
            if hit(Modifiers::COMMAND, Key::R) { acts.push(Act::Refresh) }
        });
    }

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

impl eframe::App for Bridge {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) { self.frame(ui) }
}

impl Bridge {
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        #[cfg(debug_assertions)]
        self.self_shot(&ctx);
        self.thumbs.update(&ctx);
        self.collect_tags();
        let mut acts = Vec::new();
        self.keys(&ctx, &mut acts);
        if self.review { self.review_screen(ui, &mut acts) } else { self.panels(ui, &mut acts) }
        for a in acts { self.act(a) }
    }
}
