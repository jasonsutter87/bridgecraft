//! Looks for a new version, fetches it, and puts it in place when the person says so.
//! It all happens on a thread of its own. What may be trusted is decided in the core;
//! docs/UPDATES.md says what is asked for and when.
use crate::act::Act;
use crate::app::Bridge;
use crate::commands::Command;
use crate::lang::t;
use crate::tr;
use crate::widgets::outlined;
use bridgecraft_core::entry::Stamp;
use bridgecraft_core::update::place::{started, turn, Place, BY_HAND};
use bridgecraft_core::update::{Keys, News, Offer, Seen, Signed, Version, MANIFEST, MANIFEST_SIGNATURE, MOST_MANIFEST, PLATFORM};
use bridgecraft_core::{files, fsutil};
use eframe::egui::{self, Ui};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const RELEASES: &str = "https://github.com/jasonsutter87/bridgecraft/releases";
const DAY: u64 = 24 * 60 * 60;
/// How often it is looked whether a day has gone by. If GitHub couldn't be reached, this is when it is tried again.
const NAP: Duration = Duration::from_secs(60 * 60);
const PACKAGE: &str = "package";

/// Gets a file of at most so many bytes. Tests bring their own.
pub type Fetch = Arc<dyn Fn(&str, u64) -> Result<Vec<u8>, String> + Send + Sync>;

/// What updates depend on.
#[derive(Clone)]
pub struct Source {
    pub fetch: Fetch,
    /// Without keys nothing is ever asked for.
    pub keys: Option<Keys>,
    pub now: Version,
    /// Where this copy is, or why it can't replace itself.
    pub place: Result<Place, String>,
    pub platform: Option<&'static str>,
    /// Seconds since 1970.
    pub clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// How long after the start the first look is.
    pub first: Duration,
    /// How long a new version has to start.
    pub patience: Duration,
    /// Installs without waiting for a click, to try updates out.
    pub at_once: bool,
    /// An update has just started this copy.
    pub updated: bool,
}

impl Source {
    pub fn real(updated: bool) -> Source {
        // Not every copy at the same moment, and not while the window is just opening.
        let first = Duration::from_secs(10 + u64::from(std::process::id()) % 50);
        let place = std::env::current_exe().map_err(|e| e.to_string()).and_then(|p| Place::of(&if cfg!(windows) { p } else { p.canonicalize().unwrap_or(p) }));
        // Never while BridgeCraft is being made or tested.
        let real = Source {
            fetch: Arc::new(crate::net::from_github), keys: Keys::built_in().filter(|_| !cfg!(debug_assertions)), now: Version::of_this_app(), place, platform: PLATFORM,
            clock: Arc::new(|| SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()), first, patience: Duration::from_secs(40), at_once: false, updated,
        };
        #[cfg(feature = "test-updates")]
        if let Some(d) = std::env::var_os("BRIDGECRAFT_TEST_UPDATES") { return real.for_a_trial(Path::new(&d)) }
        real
    }

    /// With the keys and the server that a folder names. Never part of a release.
    #[cfg(feature = "test-updates")]
    fn for_a_trial(self, folder: &Path) -> Source {
        let text = |n: &str| String::from_utf8_lossy(&files::read(&folder.join(n), MOST_MANIFEST).unwrap_or_default()).into_owned();
        let server = text("server").trim().to_owned();
        let fetch: Fetch = Arc::new(move |url, most| crate::net::from_github(&url.replace(RELEASES, &server), most));
        Source { fetch, keys: Keys::read(&text("main.pub"), &text("spare.pub")), first: Duration::from_secs(1), at_once: true, ..self }
    }
}

/// How far it is. The window only reads this.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Quiet,
    Looking,
    Fetching(Version),
    /// It can be installed.
    Ready(Version),
    /// It is there, and this is how to get it.
    ByHand(Version, String),
    Installing(Version),
    /// The new version runs, so this one can close.
    Replaced,
}

#[derive(Default)]
struct Board { stage: Stage, message: Option<String>, /** The window of this copy has been there for a moment. */ shown: bool }

enum Ask { Look, Install(PathBuf) }

pub struct Updates { board: Arc<Mutex<Board>>, ask: Option<mpsc::Sender<Ask>>, config: PathBuf, /** Since when, and for how many frames, this copy runs without having said so. */ unsaid: Option<(Instant, u32)>, /** An update started it, and waits to hear. */ updated: bool }

/// There when the person said that BridgeCraft shouldn't look by itself. It holds nothing.
fn refusal(config: &Path) -> PathBuf { config.join("updates-off") }

impl Updates {
    pub fn new(ctx: &egui::Context, config: PathBuf, source: Source) -> Updates {
        let board = Arc::new(Mutex::new(Board::default()));
        let (unsaid, updated) = (Some((Instant::now(), 0)), source.updated);
        let Some(keys) = source.keys.clone() else { return Updates { board, ask: None, config, unsaid, updated } };
        let (ask, asked) = mpsc::channel();
        let opened = source.place.as_ref().ok().and_then(Place::opened);
        let worker = Worker { opened, keys, source, config: config.clone(), board: board.clone(), ctx: ctx.clone(), ready: None };
        let running = std::thread::Builder::new().name("updates".into()).spawn(move || worker.run(&asked));
        Updates { board, ask: running.is_ok().then_some(ask), config, unsaid, updated }
    }

    /// Whether this copy can look for updates at all.
    pub fn can(&self) -> bool { self.ask.is_some() }
    /// The new version runs, and this one is about to go.
    pub fn is_replaced(&self) -> bool { self.stage() == Stage::Replaced }
    pub fn stage(&self) -> Stage { self.board.lock().unwrap().stage.clone() }
    pub fn by_itself(&self) -> bool { !refusal(&self.config).exists() }
    pub fn set_by_itself(&self, on: bool) -> io::Result<()> { fsutil::remember(&refusal(&self.config), !on) }
    fn send(&self, a: Ask) { if let Some(s) = &self.ask { let _ = s.send(a); } }
}

/// Why a look found nothing.
enum Failed {
    /// The newest release is older than one that was here: that one was withdrawn, or someone holds it back.
    Older(String),
    Other(String),
}
impl From<String> for Failed { fn from(e: String) -> Failed { Failed::Other(e) } }
impl From<&str> for Failed { fn from(e: &str) -> Failed { Failed::Other(e.into()) } }

struct Worker { source: Source, keys: Keys, config: PathBuf, board: Arc<Mutex<Board>>, ctx: egui::Context, ready: Option<Offer>, /** The app that this copy was started from. */ opened: Option<Stamp> }

impl Worker {
    /// Until the window closes.
    fn run(mut self, asked: &mpsc::Receiver<Ask>) {
        self.take_up();
        let mut wait = self.source.first;
        loop {
            match asked.recv_timeout(wait) {
                Ok(Ask::Look) => { self.tidy(); self.look(true) }
                Ok(Ask::Install(open)) => self.install(&open),
                Err(RecvTimeoutError::Timeout) => { self.tidy(); if self.is_due() { self.look(self.source.at_once) } }
                Err(RecvTimeoutError::Disconnected) => return,
            }
            wait = NAP;
            if self.source.at_once && self.ready.is_some() { self.install(&self.config.clone()) }
        }
    }

    fn turn(&self) -> Result<std::fs::File, String> { turn(&self.config).ok_or_else(|| t("another window is doing that now").into()) }
    /// What a release means for this copy. One that can't replace itself has no use for a package.
    fn news(&self, s: &Signed) -> Result<News, String> { s.news(self.source.now, self.source.platform.filter(|_| self.source.place.is_ok())) }
    fn file(&self, name: &str) -> PathBuf { self.config.join("updates").join(name) }
    fn show(&self, stage: Stage, message: Option<String>) {
        #[cfg(feature = "test-updates")]
        self.tell_trial(&stage, message.as_deref());
        let mut b = self.board.lock().unwrap();
        b.stage = stage;
        if message.is_some() { b.message = message }
        drop(b);
        self.ctx.request_repaint();
    }

    /// For packaging/rehearse.sh, which can't see the window.
    #[cfg(feature = "test-updates")]
    fn tell_trial(&self, stage: &Stage, message: Option<&str>) {
        if let Some(d) = std::env::var_os("BRIDGECRAFT_TEST_UPDATES") { let _ = std::fs::write(Path::new(&d).join("said"), format!("{stage:?} {}", message.unwrap_or_default())); }
    }

    fn is_due(&self) -> bool {
        if self.is_off(false) { return false }
        let (last, now) = (files::read(&self.file("looked"), 100).ok().and_then(|b| String::from_utf8(b).ok()?.parse::<u64>().ok()), (self.source.clock)());
        // A clock that was set back doesn't keep us from looking for years.
        last.is_none_or(|l| now < l || now - l >= DAY)
    }

    /// Clears away what the last update left, once no other window needs it.
    fn tidy(&self) {
        let shown = self.board.lock().unwrap().shown;
        if let (true, Ok(place)) = (shown, &self.source.place) { place.tidy(self.opened) }
    }

    /// `asked` if the person wants to know. Otherwise only good news is told.
    fn look(&mut self, asked: bool) {
        let before = self.board.lock().unwrap().stage.clone();
        if asked { self.show(Stage::Looking, None) }
        let found = self.find(asked);
        // What was ready stays, unless something else is the newest version now.
        if !matches!(found, Ok(News::Offer(_)) | Err(Failed::Other(_))) { self.forget() }
        let (stage, text) = match found {
            Ok(News::None) => (Stage::Quiet, tr!("BridgeCraft {version} is the newest version", version = self.source.now)),
            Ok(News::ByHand(v)) => {
                let how = self.source.place.clone().err().unwrap_or_else(|| BY_HAND.into());
                (Stage::ByHand(v, how), tr!("BridgeCraft {version} is out", version = v))
            }
            Ok(News::Offer(o)) => { let v = o.version; self.ready = Some(o); (Stage::Ready(v), tr!("BridgeCraft {version} is ready to install", version = v)) }
            Err(Failed::Older(e)) => (Stage::Quiet, tr!("Couldn't look for updates: {why}", why = e)),
            Err(Failed::Other(e)) => (if matches!(before, Stage::Ready(_) | Stage::ByHand(..)) { before } else { Stage::Quiet }, tr!("Couldn't look for updates: {why}", why = e)),
        };
        self.show(stage, asked.then_some(text));
    }

    /// Nothing is ready any more.
    fn forget(&mut self) {
        self.ready = None;
        if let Ok(_turn) = self.turn() { self.discard() }
    }
    /// Only during our turn.
    fn discard(&self) { for name in [MANIFEST, MANIFEST_SIGNATURE, PACKAGE] { let _ = fsutil::remove_if_there(&self.file(name)); } }

    /// Asks GitHub, and fetches the package if there is something newer.
    fn find(&self, asked: bool) -> Result<News, Failed> {
        let _turn = self.turn()?;
        let latest = |name: &str| self.get(asked, format!("latest/download/{name}"), MOST_MANIFEST);
        let (manifest, signature) = (latest(MANIFEST)?, latest(MANIFEST_SIGNATURE)?);
        let signed = Signed::open(&manifest, &signature, &self.keys)?;
        let mut seen = Seen::read(&self.file("seen"));
        if let Err(e) = seen.take(&signed, &self.keys) { self.note_look()?; return Err(Failed::Older(e)) }
        seen.save(&self.file("seen")).map_err(|e| e.to_string())?;
        let news = self.news(&signed)?;
        if let News::Offer(o) = &news {
            if self.kept(o).is_err() {
                let package = self.fetch(asked, o)?;
                for (name, bytes) in [(PACKAGE, &package), (MANIFEST, &manifest), (MANIFEST_SIGNATURE, &signature)] {
                    fsutil::replace_private(&self.file(name), bytes).map_err(|e| tr!("it can't be kept: {why}", why = e))?;
                }
            }
        }
        // Last, so that whatever failed is tried again in an hour.
        self.note_look()?;
        Ok(news)
    }
    /// The package of an offer, once it was checked.
    fn fetch(&self, asked: bool, o: &Offer) -> Result<Vec<u8>, String> {
        self.show(Stage::Fetching(o.version), None);
        let package = self.get(asked, format!("download/v{}/{}", o.version, o.package.name), o.package.size);
        package.and_then(|p| o.check(&p, &self.keys).map(|_| p)).map_err(|e| if self.is_off(asked) { e } else { self.note_failure(o.version).err().unwrap_or(e) })
    }
    /// Turning it off counts from the next request on.
    fn get(&self, asked: bool, at: String, most: u64) -> Result<Vec<u8>, String> {
        if self.is_off(asked) { return Err(t("it was turned off").into()) }
        (self.source.fetch)(&format!("{RELEASES}/{at}"), most)
    }
    fn is_off(&self, asked: bool) -> bool { !asked && refusal(&self.config).exists() }
    /// The second time that a version's package doesn't come or isn't right, the next try is tomorrow.
    fn note_failure(&self, v: Version) -> Result<(), String> {
        let (file, v) = (self.file("failed"), v.to_string());
        if files::read(&file, 100).is_ok_and(|f| f == v.as_bytes()) { return self.note_look() }
        fsutil::replace_private(&file, v.as_bytes()).map_err(|e| e.to_string())
    }
    fn note_look(&self) -> Result<(), String> { fsutil::replace_private(&self.file("looked"), (self.source.clock)().to_string().as_bytes()).map_err(|e| e.to_string()) }

    /// The package that was fetched before, checked anew each time.
    fn kept(&self, o: &Offer) -> Result<Vec<u8>, String> {
        let package = files::read(&self.file(PACKAGE), o.package.size).map_err(|e| e.to_string())?;
        o.check(&package, &self.keys).map(|_| package)
    }

    /// Goes on with what another window or an earlier start has fetched. This asks for nothing.
    fn take_up(&mut self) {
        let Ok(_turn) = self.turn() else { return };
        let read = |name| files::read(&self.file(name), MOST_MANIFEST).ok();
        let Some((manifest, signature)) = read(MANIFEST).zip(read(MANIFEST_SIGNATURE)) else { return };
        let news = Signed::open(&manifest, &signature, &self.keys).and_then(|s| { Seen::read(&self.file("seen")).take(&s, &self.keys)?; self.news(&s) });
        match news {
            Ok(News::Offer(o)) if self.kept(&o).is_ok() => { self.show(Stage::Ready(o.version), None); self.ready = Some(o) }
            _ => self.discard(),
        }
    }

    /// Puts the new version in place and starts it on the folder that is open.
    fn install(&mut self, open: &Path) {
        let (Some(o), Ok(place)) = (self.ready.take(), self.source.place.clone()) else { return };
        self.show(Stage::Installing(o.version), None);
        let done = self.turn().and_then(|turn| {
            let package = self.kept(&o)?;
            let here = place.turn(self.opened)?;
            place.install(&here, &o, &package, &self.keys)?;
            place.start(&here, o.version, open, &self.config, self.source.patience)?;
            Ok((turn, here))
        });
        match done {
            // The turns end when this program does, so that nothing is cleared away before.
            Ok(turns) => { std::mem::forget(turns); self.discard(); self.show(Stage::Replaced, None) }
            Err(e) => self.show(Stage::ByHand(o.version, e.clone()), Some(tr!("Couldn't update: {why}", why = how_words(e)))),
        }
    }
}

/// How to get a new version by hand, which the core says in a few set ways. Anything else is why it failed.
fn how_words(how: String) -> String {
    match how.as_str() {
        BY_HAND => t("Download the new version and install it like the first time").into(),
        "This copy came as a package for your system, so get the new .deb or .rpm and install it the same way" => t("This copy came as a package for your system, so get the new .deb or .rpm and install it the same way").into(),
        "Get the new AppImage and put it in place of this one" => t("Get the new AppImage and put it in place of this one").into(),
        "Move BridgeCraft to your Applications folder first, and open it there" => t("Move BridgeCraft to your Applications folder first, and open it there").into(),
        "You can't change the folder BridgeCraft is in. Download the new version and install it like the first time" => t("You can't change the folder BridgeCraft is in. Download the new version and install it like the first time").into(),
        "BridgeCraft can't replace itself on this kind of disk. Download the new version and install it like the first time, or move it to your Mac's own disk" => t("BridgeCraft can't replace itself on this kind of disk. Download the new version and install it like the first time, or move it to your Mac's own disk").into(),
        _ => how,
    }
}

impl Bridge {
    /// Looks for updates now, because the person asked.
    pub fn look_for_updates(&mut self) {
        if !self.updates.can() { self.message = t("This copy of BridgeCraft wasn't built to update itself").into(); return }
        self.updates.send(Ask::Look);
    }

    pub fn update_by_itself(&mut self, on: bool) {
        if let Err(e) = self.updates.set_by_itself(on) { self.message = tr!("Couldn't change that: {why}", why = e) }
    }

    /// Installs what is ready, or leads to the download. Never in the middle of something.
    pub fn update_now(&mut self) {
        match self.updates.stage() {
            Stage::Ready(_) if self.is_busy() => self.message = t("Something is still being saved or downloaded. Try again in a moment").into(),
            Stage::Ready(_) => {
                let open = if let bridgecraft_core::library::Place::Folder(p) = &self.history.place { p.clone() } else { self.home.clone() };
                self.updates.send(Ask::Install(open));
            }
            Stage::ByHand(..) => self.ctx.open_url(egui::OpenUrl::new_tab(format!("{RELEASES}/latest"))),
            _ => {}
        }
    }
    /// Something that an update would cut off.
    fn is_busy(&self) -> bool {
        self.tagger.pending > 0 || self.fetching.is_some() || self.taking_back.putting_back.is_some()
            || self.moving.is_busy() || self.colors.is_changing() || self.sharing.is_busy() || self.import.is_saving() || self.duplicates.is_clearing()
    }

    /// Takes in what the thread has to say. The window closes once the new version runs.
    pub fn collect_updates(&mut self) {
        if let Some(m) = self.updates.board.lock().unwrap().message.take() { self.message = m }
        if self.updates.is_replaced() && !self.is_busy() { self.ctx.send_viewport_cmd(egui::ViewportCommand::Close) }
    }

    /// Notes that this version runs, a few frames after it started, and tells the one that updated to it.
    pub fn report_start(&mut self) {
        const FRAMES: u32 = 10;
        const LEAST: Duration = Duration::from_secs(1);
        let Some((since, frames)) = self.updates.unsaid.as_mut() else { return };
        *frames += 1;
        self.ctx.request_repaint();
        if *frames < FRAMES || since.elapsed() < LEAST { return }
        self.updates.unsaid = None;
        self.updates.board.lock().unwrap().shown = true;
        if !self.updates.updated { return }
        let _ = fsutil::replace_private(&started(&self.updates.config), Version::of_this_app().to_string().as_bytes());
    }

    /// In the Help menu.
    pub fn update_rows(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.separator();
        self.row(ui, acts, Command::Update);
        let mut on = self.updates.can() && self.updates.by_itself();
        let tip = t("Once a day, BridgeCraft asks GitHub for its newest version. Nothing about you or your files is sent, and nothing is installed until you say so. Off means that it never asks by itself");
        let row = ui.add_enabled_ui(self.updates.can(), |ui| outlined(ui, |ui| ui.checkbox(&mut on, t("Check once a day")))).inner;
        if row.on_hover_text(tip).on_disabled_hover_text(t("This copy of BridgeCraft wasn't built to update itself")).changed() { acts.push(Act::AutoUpdates(on)) }
    }

    /// There only when there is a new version.
    pub fn update_button(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let (name, tip) = match self.updates.stage() {
            Stage::Ready(v) => (t("Restart to update").to_owned(), tr!("BridgeCraft {version} is ready. It opens in this folder, and this window closes once it runs", version = v)),
            Stage::ByHand(v, how) => (tr!("BridgeCraft {version} is out", version = v), how_words(how)),
            _ => return,
        };
        if ui.button(name).on_hover_text(tip).clicked() { acts.push(Act::UpdateNow) }
        ui.add_space(4.0);
    }

    /// What it is doing, for the end of the line below the files.
    pub fn update_words(&self) -> String {
        match self.updates.stage() {
            Stage::Looking => format!(". {}", t("Checking for updates…")),
            Stage::Fetching(v) => format!(". {}", tr!("Downloading BridgeCraft {version}…", version = v)),
            Stage::Installing(v) => format!(". {}", tr!("Starting BridgeCraft {version}…", version = v)),
            _ => String::new(),
        }
    }
}
