//! Searching by what's in photos. It is off until the person turns it on, which fetches a model
//! once. From then on all of it happens on this computer: no photo leaves it, and nothing that
//! someone types. The model is in `sight/` at the top of this project.
pub mod model;
mod work;

use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::dialogs::cancel;
use crate::draw::{icon_button, Icon};
use crate::lang::t;
use crate::text::size_words;
use crate::tr;
use bridgecraft_core::embeddings::Store;
use bridgecraft_core::entry::{Entry, Stamp};
use bridgecraft_core::fsutil;
use bridgecraft_core::kept::Kept;
use bridgecraft_core::library::Place;
use bridgecraft_sight::{ModelFile, TEXT, TOKENS, VISION};
use eframe::egui::{self, ProgressBar, Ui};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex};
use std::{fs, io};
use work::{Order, Question, Worker};

/// The half of the model that looks at photos, and the one that reads.
pub trait Eyes { fn look(&self, photo: &RgbaImage) -> io::Result<Vec<f32>>; }
pub trait Reader { fn read(&self, words: &str) -> io::Result<Vec<f32>>; }
impl Eyes for bridgecraft_sight::Eyes { fn look(&self, photo: &RgbaImage) -> io::Result<Vec<f32>> { self.look(photo) } }
impl Reader for bridgecraft_sight::Reader { fn read(&self, words: &str) -> io::Result<Vec<f32>> { self.read(words) } }

/// Where the model comes from and how it is opened. Tests bring their own.
#[derive(Clone)]
pub struct Source {
    pub files: Arc<[ModelFile]>,
    pub fetch: model::Fetch,
    pub eyes: fn(&Path) -> io::Result<Box<dyn Eyes>>,
    pub reader: fn(&Path) -> io::Result<Box<dyn Reader>>,
}
impl Source {
    pub fn real() -> Source {
        Source {
            files: [VISION, TEXT, TOKENS].into(),
            fetch: if cfg!(test) { Arc::new(|url, _, _| panic!("asked for {url}")) } else { Arc::new(crate::net::pieces_from_github) },
            eyes: |f| Ok(Box::new(bridgecraft_sight::Eyes::open(f)?)), reader: |f| Ok(Box::new(bridgecraft_sight::Reader::open(f)?)),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Off,
    Fetching,
    /// The person said yes, but the model isn't all here. This is why.
    Stopped(String),
    Ready,
}

/// What the window reads and the threads write.
#[derive(Default)]
pub struct Board {
    stage: Stage,
    got: u64,
    /// How many photos of the open place were looked at, and how many there are.
    looked: (usize, usize),
    /// The answer to a question: the photos that fit, the best first.
    found: Option<(u64, Vec<PathBuf>)>,
}

pub struct Sight {
    ctx: egui::Context,
    folder: PathBuf,
    source: Source,
    board: Arc<Mutex<Board>>,
    stop: Arc<AtomicBool>,
    orders: Option<mpsc::Sender<Order>>,
    /// Whether the thread may still save. It holds this while it does.
    may_save: Arc<Mutex<bool>>,
    /// The search box is for what's in photos, and not for names.
    pub on: bool,
    pub words: String,
    /// Photos like this one are looked for, and not what was typed.
    like: Option<PathBuf>,
    /// What was asked last, and which question that was.
    asked: Option<Question>,
    question: u64,
    pub answered: bool,
    /// Which list of files the thread knows.
    listed: Option<u64>,
}

/// Deletes the model, and the folders it was in if nothing else is there.
fn delete(model: &Path, files: &[ModelFile]) {
    model::remove(model, files);
    for p in [Some(model), model.parent()].into_iter().flatten() { let _ = fs::remove_dir(p); }
}

impl Sight {
    pub fn new(ctx: &egui::Context, config: &Path, source: Source) -> Sight {
        let folder = config.join("photo-search");
        let mut s = Sight { ctx: ctx.clone(), folder, source, board: Arc::default(), stop: Arc::default(), orders: None, may_save: Arc::default(), on: false, words: String::new(), like: None, asked: None, question: 0, answered: false, listed: None };
        if s.consent().is_file() { s.board.lock().unwrap().stage = if model::is_here(&s.model(), &s.source.files) { Stage::Ready } else { Stage::Stopped(t("The download isn't finished").into()) } }
        s.got_by_now();
        s
    }
    /// There when the person said yes.
    fn consent(&self) -> PathBuf { self.folder.join("on") }
    fn model(&self) -> PathBuf { self.folder.join("model") }
    fn store(&self) -> Store { Store::new(self.folder.join("photos"), self.source.files.first().map_or([0; 32], ModelFile::sum)) }
    fn size(&self) -> u64 { model::size(&self.source.files) }
    pub fn stage(&self) -> Stage { self.board.lock().unwrap().stage.clone() }
    pub fn is_ready(&self) -> bool { self.board.lock().unwrap().stage == Stage::Ready }
    /// Photos that weren't looked at yet.
    pub fn looked(&self) -> (usize, usize) { self.board.lock().unwrap().looked }
    fn got_by_now(&mut self) { if self.is_ready() { self.board.lock().unwrap().got = self.size() } }

    fn turn_on(&mut self) -> Result<(), String> {
        if matches!(self.stage(), Stage::Fetching | Stage::Ready) { return Ok(()) }
        fsutil::remember(&self.consent(), true).map_err(|e| tr!("This won't be remembered: {why}", why = e))?;
        self.stop = Arc::default();
        self.board.lock().unwrap().stage = Stage::Fetching;
        let (folder, consent, source, board, stop, ctx) = (self.model(), self.consent(), self.source.clone(), self.board.clone(), self.stop.clone(), self.ctx.clone());
        let started = std::thread::Builder::new().name("model".into()).spawn(move || {
            let told = |n| { if !stop.load(SeqCst) { board.lock().unwrap().got = n; ctx.request_repaint(); } };
            let went = model::fetch(&folder, &source.files, &source.fetch, &stop, &told);
            // On Windows, a file that is still being written can't be deleted by whoever turned this off.
            if stop.load(SeqCst) && !consent.is_file() { delete(&folder, &source.files) }
            let mut b = board.lock().unwrap();
            // Another try, or turning it off, has the say by now.
            if stop.load(SeqCst) { return }
            b.stage = match went { Ok(true) => Stage::Ready, Ok(false) => return, Err(why) => Stage::Stopped(why) };
            drop(b);
            ctx.request_repaint();
        });
        if let Err(e) = started { self.board.lock().unwrap().stage = Stage::Stopped(e.to_string()) }
        Ok(())
    }

    fn pause(&mut self) {
        self.stop.store(true, SeqCst);
        self.board.lock().unwrap().stage = Stage::Stopped(t("The download isn't finished").into());
    }

    /// Deletes the model and everything that was seen with it.
    fn turn_off(&mut self) -> Result<(), String> {
        self.stop.store(true, SeqCst);
        (self.orders, self.on, self.listed) = (None, false, None);
        self.clear();
        self.asked = None;
        *self.board.lock().unwrap() = Board::default();
        // The thread may still be at work. What it says isn't read any more, and it saves nothing more.
        *self.may_save.lock().unwrap() = false;
        self.board = Arc::default();
        fsutil::remove_if_there(&self.consent()).map_err(|e| e.to_string())?;
        self.store().clear();
        let _ = fs::remove_dir(self.folder.join("photos"));
        delete(&self.model(), &self.source.files);
        Ok(())
    }

    fn order(&mut self, o: Order, kept: &Option<Arc<Kept>>) {
        if self.orders.is_none() {
            let (send, inbox) = mpsc::channel();
            self.may_save = Arc::new(Mutex::new(true));
            let (source, model, store, kept, board) = (self.source.clone(), self.model(), self.store(), kept.clone(), self.board.clone());
            let (consent, may_save, ctx) = (self.consent(), self.may_save.clone(), self.ctx.clone());
            // Made on its own thread, because on Windows what it shows files with can't move to another.
            let work = move || Worker { source, model, store, kept, board, consent, may_save, ctx, state: Default::default() }.run(&inbox);
            if std::thread::Builder::new().name("sight".into()).spawn(work).is_ok() { self.orders = Some(send) }
        }
        if let Some(s) = &self.orders { let _ = s.send(o); }
    }

    /// Our own change of its tags leaves a photo as it was.
    pub fn tagged(&mut self, path: &Path, before: Stamp, after: Stamp) { if let Some(s) = &self.orders { let _ = s.send(Order::Tagged(path.into(), before, after)); } }
    /// The place was left, and what was looked for there.
    pub fn clear(&mut self) { self.words.clear(); self.like = None }
    /// Typing something ends looking for photos like one.
    fn question(&self) -> Option<Question> {
        if !self.on { return None }
        match (self.words.trim(), &self.like) { ("", like) => like.clone().map(Question::Like), (words, _) => Some(Question::Words(words.into())) }
    }
    /// What the empty search box says.
    pub fn hint(&self) -> String {
        match &self.like { Some(p) => tr!("Similar to {name}", name = crate::text::file_name(p)), None => t("What's in the photo?").into() }
    }
}

/// A photo that can be looked at without downloading it.
fn can_look(e: &Entry) -> bool { e.kind.is_photo() && (!e.online_only || e.offline) }

impl Bridge {
    /// Once a frame: tells the thread what is here and what is asked, and takes in its answers.
    pub fn collect_sight(&mut self) {
        if !self.sight.is_ready() { self.sight.orders = None; self.sight.listed = None; if self.sight.on { self.search_by_look(false) } return }
        if self.open.opening.is_none() && self.sight.listed != Some(self.files.listed) {
            self.sight.listed = Some(self.files.listed);
            let photos = self.files.entries.iter().filter(|e| can_look(e)).filter_map(|e| {
                let small = self.catalog.picture(&e.path).cloned();
                // Without its drive there is only the small picture to look at.
                (small.is_some() || !e.offline).then(|| (e.path.clone(), e.stamp(), small))
            }).collect();
            let whole = match &self.history.place { Place::Folder(p) if !self.open.inside => Some(p.clone()), _ => None };
            self.sight.order(Order::Photos(photos, whole), &self.thumbs.kept);
        }
        if !self.sight.words.is_empty() { self.sight.like = None }
        let what = self.sight.question();
        if what != self.sight.asked {
            self.sight.asked.clone_from(&what);
            self.sight.question += 1;
            self.sight.answered = false;
            if what.is_none() { self.files.show_best(None); }
            self.sight.order(Order::Ask(self.sight.question, what), &self.thumbs.kept);
        }
        let found = self.sight.board.lock().unwrap().found.take();
        if let Some((id, all)) = found.filter(|f| f.0 == self.sight.question && self.sight.asked.is_some()) {
            let first = !std::mem::replace(&mut self.sight.answered, true);
            if self.files.show_best(Some(all)) { self.keep_reviewing() }
            // The best one is at the top.
            if first && id > 0 && !self.review { self.files.cursor = 0; self.look.reveal = true }
        }
    }

    /// Photos that are somewhere else now needn't be looked at again.
    pub fn sight_moved(&mut self, moves: Vec<bridgecraft_core::catalog::Move>) {
        if self.sight.is_ready() && !moves.is_empty() { self.sight.order(Order::Moved(moves), &self.thumbs.kept) }
    }

    /// Whether the search box is for what's in photos. What was typed stays.
    fn search_by_look(&mut self, on: bool) {
        if on { self.sight.words = std::mem::take(&mut self.files.filter.text) }
        else { self.sight.like = None; self.files.filter.text = std::mem::take(&mut self.sight.words); self.files.show_best(None); }
        self.sight.on = on;
        self.files.refilter();
    }

    pub fn can_find_similar(&self) -> bool { self.sight.is_ready() && !self.at_computer() && self.files.current().is_some_and(can_look) }
    pub fn find_similar(&mut self) {
        if !self.can_find_similar() { return }
        let like = self.files.current().map(|e| e.path.clone());
        if !self.sight.on { self.search_by_look(true) }
        self.sight.words.clear();
        (self.sight.like, self.review) = (like, false);
    }

    pub fn turn_sight(&mut self, on: bool) {
        if let Err(e) = if on { self.sight.turn_on() } else { self.sight.turn_off() } { self.message = e }
        if !on { self.files.show_best(None); self.forms.dialog = Dialog::None; }
    }
    pub fn pause_sight(&mut self) { self.sight.pause() }

    /// The button in front of the search box, once this is turned on.
    pub fn sight_button(&mut self, ui: &mut Ui) {
        if !self.sight.is_ready() { return }
        let on = self.sight.on;
        if icon_button(ui, Icon::Eye, on, if on { t("Searches by what's in photos. Click to search by name and keywords") } else { t("Searches by name and keywords. Click to search by what's in photos") }).clicked() {
            self.search_by_look(!on);
            self.forms.find = true;
        }
    }

    /// Why nothing is shown, if this is why.
    pub fn nothing_like_that(&self) -> Option<String> {
        self.sight.question()?;
        let (n, all) = self.sight.looked();
        Some(if !self.sight.answered || n < all { tr!("Looking at the photos: {n} of {all}", n, all) } else { t("No photo here seems to show that").into() })
    }

    pub fn sight_words(&self) -> Option<String> {
        if self.sight.stage() == Stage::Fetching { let b = self.sight.board.lock().unwrap().got; return Some(tr!("Downloading what searching by photos needs: {done} of {all}.", done = size_words(b), all = size_words(self.sight.size()))) }
        let (n, all) = self.sight.looked();
        (self.sight.on && self.sight.is_ready() && n < all).then(|| format!("{}.", tr!("Looking at the photos: {n} of {all}", n, all)))
    }

    pub fn sight_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.label(t("Type what you remember, such as \"dog on a beach\", and see the photos that show it. It understands many languages."));
        ui.add_space(6.0);
        ui.label(t("It happens on this computer. No photo leaves it, and nothing you type."));
        ui.add_space(6.0);
        let size = size_words(self.sight.size());
        let off = |ui: &mut Ui, acts: &mut Vec<Act>| if ui.button(t("Turn off and delete the download")).clicked() { acts.push(Act::Sight(false)) };
        match self.sight.stage() {
            Stage::Off => {
                ui.label(tr!("It needs a download of {size} from GitHub, once. After that, BridgeCraft looks at the photos in each folder you open, which takes a while the first time.", size));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(t("Turn on and download")).clicked() { acts.push(Act::Sight(true)) }
                    cancel(ui, acts);
                });
            }
            Stage::Fetching => {
                let got = self.sight.board.lock().unwrap().got;
                ui.label(tr!("Downloaded {done} of {all}. You can close this window meanwhile.", done = size_words(got), all = size));
                ui.add(ProgressBar::new(got as f32 / self.sight.size().max(1) as f32));
                ui.add_space(6.0);
                if ui.button(t("Stop downloading")).clicked() { acts.push(Act::PauseSight) }
            }
            Stage::Stopped(why) => {
                ui.colored_label(crate::theme::color::REJECTED, why);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(t("Go on with the download")).clicked() { acts.push(Act::Sight(true)) }
                    off(ui, acts);
                });
            }
            Stage::Ready => {
                ui.label(t("It is on. Click the eye in front of the search box to search this way."));
                ui.add_space(6.0);
                off(ui, acts);
            }
        }
    }
}
