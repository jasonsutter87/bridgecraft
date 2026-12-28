//! Lets an AI assistant see and steer this window, if the person allows it. The
//! questions come from `bridgecraft-mcp` on this computer. None can change a file.
use crate::act::Act;
use crate::app::{Bridge, Dialog, View};
use bridgecraft_core::entry::Entry;
use bridgecraft_core::library::Place;
use bridgecraft_core::link::{Host, Reply, Request, Show, State};
use bridgecraft_core::locations::{self, Locations};
use bridgecraft_core::{fsutil, pictures};
use eframe::egui::{self, ColorImage, ViewportCommand};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, io};

/// How long a question waits for the window. After that it is no longer answered.
const PATIENCE: Duration = Duration::from_secs(6);
const MOST_PICTURE_BYTES: usize = 1024 * 1024;

type Answer = Result<(State, Option<Arc<ColorImage>>), String>;
struct Call { request: Request, until: Instant, answer: mpsc::SyncSender<Answer> }

pub struct Remote {
    ctx: egui::Context,
    config: PathBuf,
    host: Option<Host>,
    send: mpsc::SyncSender<Call>,
    calls: mpsc::Receiver<Call>,
    used: SystemTime,
    /// Counts each time the window shows something else, or stops letting assistants in.
    moves: Arc<AtomicU64>,
    /// The pictures being taken for assistants, and since when. Each holds its own mark
    /// until it is there, since there can be several at once.
    posing: Vec<(Instant, Weak<()>)>,
    /// How many pictures were taken, so that a test can wait for one.
    #[cfg(test)]
    pub pictures: usize,
}

/// There when the person said yes. It holds nothing.
fn consent(config: &Path) -> PathBuf { config.join("assistants-allowed") }

impl Remote {
    pub fn new(ctx: &egui::Context, config: PathBuf) -> Remote {
        const WAITING: usize = 4;
        let (send, calls) = mpsc::sync_channel(WAITING);
        let mut r = Remote { ctx: ctx.clone(), host: None, send, calls, used: SystemTime::now(), moves: Arc::default(), posing: vec![], #[cfg(test)] pictures: 0, config };
        if consent(&r.config).is_file() { r.host = r.listen().ok() }
        r
    }

    pub fn is_on(&self) -> bool { self.host.is_some() }

    pub fn is_posing(&self) -> bool { self.posing.iter().any(|(since, mark)| since.elapsed() < PATIENCE && mark.strong_count() > 0) }

    /// The window leaves out what assistants may not see until what this gives is dropped.
    #[must_use]
    pub fn pose(&mut self) -> Arc<()> {
        let mark = Arc::new(());
        self.posing.retain(|p| p.1.strong_count() > 0);
        self.posing.push((Instant::now(), Arc::downgrade(&mark)));
        mark
    }

    pub fn moved_on(&self) { self.moves.fetch_add(1, Ordering::SeqCst); }

    /// Remembers the choice for the next window as well.
    pub fn turn(&mut self, on: bool) -> io::Result<()> {
        let file = consent(&self.config);
        if !on {
            self.host = None;
            self.moved_on();
            return fsutil::remember(&file, false);
        }
        self.host = Some(self.listen()?);
        fsutil::remember(&file, true)
    }

    /// What assistants may know, in every window and for every assistant.
    pub fn locations(&self) -> Locations { locations::read(&self.config) }
    pub fn share_locations(&self, to: Locations) -> io::Result<()> {
        // A picture that is on its way was asked for under the old choice.
        self.moved_on();
        locations::write(&self.config, to)
    }

    fn listen(&self) -> io::Result<Host> {
        let (send, ctx) = (self.send.clone(), self.ctx.clone());
        Host::open(&self.config, move |request| wait_for_window(&send, &ctx, request))
    }

    /// With several windows open, an assistant means the one used last.
    pub fn note_use(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.focused && !i.events.is_empty()) { self.used = SystemTime::now() }
    }
}

/// Runs on the link's thread: hands the question to the window and waits.
fn wait_for_window(send: &mpsc::SyncSender<Call>, ctx: &egui::Context, request: Request) -> Reply {
    let (answer, answered) = mpsc::sync_channel(1);
    send.try_send(Call { request, until: Instant::now() + PATIENCE, answer }).map_err(|_| "the window is busy")?;
    ctx.request_repaint();
    let (state, picture) = answered.recv_timeout(PATIENCE).map_err(|_| "the window didn't answer in time")??;
    let picture = picture.map_or(Ok(vec![]), |p| {
        let pixels = p.pixels().iter().flat_map(|p| p.to_array()).collect();
        let img = image::RgbaImage::from_raw(p.width() as u32, p.height() as u32, pixels).ok_or("the picture is damaged")?;
        pictures::jpeg(img, MOST_PICTURE_BYTES)
    })?;
    Ok((state, picture))
}

impl Bridge {
    pub fn answer_assistants(&mut self, ctx: &egui::Context) {
        while let Ok(c) = self.remote.calls.try_recv() {
            // Nothing may change after the assistant was told it didn't work, or after a "no".
            if !self.remote.is_on() || Instant::now() > c.until { continue }
            self.collect_news();
            self.collect_tags();
            let answer = match c.request {
                // The friend didn't agree to be seen by an assistant.
                _ if self.in_room() => Err("the person is reviewing photos with a friend. Try again later".into()),
                // They closed it, and wouldn't see what it does.
                _ if self.tray.hidden => Err("the window is closed. The person can open it again from the tray".into()),
                Request::State => Ok((self.state(), None)),
                Request::Show(s) => self.show(ctx, *s).map(|_| (self.state(), None)),
                // It would give away where photos were taken.
                Request::Picture if self.hides_choice() => Err("the window can't be shown now. Photo locations are turned off for assistants".into()),
                Request::Picture if self.at_computer() => Err("the window shows the drives of this computer, which assistants can't see".into()),
                Request::Picture if self.at_catalog() => Err("the window shows the person's catalog, which assistants can't see".into()),
                Request::Picture if self.files.entries.iter().any(|e| e.hidden) => Err("the window can't be shown now, because it shows hidden files".into()),
                Request::Picture => match self.undisturbed(ctx) {
                    Ok(()) => { self.photograph(ctx, c.answer); continue }
                    Err(e) => Err(e),
                }
            };
            let _ = c.answer.try_send(answer);
        }
    }

    /// Takes the next frame. The server decides by the state whether the picture
    /// may be passed on, so if the window moves on before that, nothing is sent.
    fn photograph(&mut self, ctx: &egui::Context, answer: mpsc::SyncSender<Answer>) {
        #[cfg(test)]
        { self.remote.pictures += 1 }
        // Around the choice made now, not the one made on the map before.
        if self.remote.locations() == Locations::Private && std::mem::take(&mut self.files.map_trace) { self.look.reveal = true }
        let posing = self.remote.pose();
        let (state, moves, before) = (self.state(), self.remote.moves.clone(), self.remote.moves.load(Ordering::SeqCst));
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |p| {
            drop(posing);
            let same = moves.load(Ordering::SeqCst) == before;
            let _ = answer.try_send(if same { Ok((state, Some(p))) } else { Err("the window just moved on. Try again".into()) });
        })));
    }

    /// The person comes first: an open dialog, menu or text box stays as it is.
    fn undisturbed(&self, ctx: &egui::Context) -> Result<(), String> {
        let busy = self.forms.dialog != Dialog::None || egui::Popup::is_any_open(ctx) || ctx.memory(|m| m.focused().is_some());
        if busy { Err("the person is in the middle of something in this window. Try again later".into()) } else { Ok(()) }
    }

    /// After each frame is laid out: a picture that is on its way must not show what the person
    /// opened after it was asked for.
    pub fn guard_pictures(&self, ctx: &egui::Context) { if self.remote.is_posing() && self.undisturbed(ctx).is_err() { self.remote.moved_on() } }

    fn on_map(&self) -> bool { self.look.view == View::Map || self.files.from_map }

    /// Whether assistants may not know what is selected.
    fn hides_choice(&self) -> bool { self.on_map() && self.remote.locations() == Locations::Private }

    pub fn state(&self) -> State {
        let f = &self.files;
        // Hidden files, the drives and the catalog stay between the window and the person.
        let catalog = self.at_catalog();
        let told = |e: &&Entry| !catalog && !e.hidden && e.drive.is_none();
        let paths = |all: &mut dyn Iterator<Item = &Entry>| -> Vec<PathBuf> { all.filter(told).map(|e| e.path.clone()).collect() };
        State {
            place: self.history.place.clone(), files: paths(&mut f.entries.iter()), shown: f.shown.iter().map(|&i| &f.entries[i]).filter(told).count(),
            selected: paths(&mut f.selection()), current: f.unhidden_current().filter(told).map(|e| e.path.clone()),
            // Not when a hidden file is under review. A filter could be used to find out its name.
            filter: f.filter.clone(), sort: f.sort, view: self.look.view, on_map: self.on_map(), review: self.review && f.unhidden_current().is_some(),
            reading: self.tagger.pending > 0 || f.entries.iter().filter(told).any(|e| e.kind != bridgecraft_core::entry::Kind::Folder && !e.online_only && !f.tags.contains_key(&e.path) && !f.problems.contains_key(&e.path)),
            used: self.remote.used.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, mut s: Show) -> Result<(), String> {
        self.undisturbed(ctx)?;
        if matches!(s.place, Some(Place::Computer | Place::Catalog)) { return Err("give a folder or a collection".into()) }
        if s.filter.as_ref().is_some_and(|f| !f.is_reasonable()) { return Err("the filter is too long".into()) }
        // Whether review opens depends on what is selected, so nothing at all is done.
        if s.review == Some(true) && s.select.is_none() && self.hides_choice() { return Err("review can't be opened now. Photo locations are turned off for assistants".into()) }
        // Review goes on with a hidden file by itself when the folder changes. That a filter
        // left one to go on with must not show in what this call does.
        self.review &= self.files.current().is_some_and(|e| !e.hidden);
        // With the street map on, the map tells its makers where it is. Only the person
        // may take that to other photos.
        let to_map = s.view.unwrap_or(self.look.view) == View::Map;
        if s.place.is_some() && to_map && self.streets.is_on() { self.act(Act::View(View::Thumbnails)); s.view = None }
        if let Some(p) = s.place { self.act(Act::Go(p)) }
        if let Some((by, down)) = s.sort { self.act(Act::Sort(by, down)) }
        if let Some(v) = s.view { self.show_view(v) }
        if let Some(f) = s.filter {
            // What stays selected or under review must not depend on whether a hidden file passes.
            self.files.unselect_hidden();
            self.review &= self.files.current().is_some();
            self.files.filter = f;
            self.files.refilter();
        }
        if let Some(all) = s.select {
            let wanted = |e: &Entry| !e.hidden && all.iter().any(|p| same_file(p, &e.path));
            let at: Vec<usize> = (0..self.files.shown.len()).filter(|&i| self.files.at(i).is_some_and(wanted)).collect();
            // Whether the person is still in review can depend on the choice before.
            if self.files.from_map { self.review = false; self.message.clear() }
            self.files.choose(&at);
            self.look.reveal = true;
        }
        if let Some(on) = s.review { self.act(Act::Review(on)) }
        ctx.request_repaint();
        Ok(())
    }
}

/// The window may have come to a folder through a link, and the assistant not.
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || (a.file_name() == b.file_name() && fs::canonicalize(a).ok().is_some_and(|a| fs::canonicalize(b).ok() == Some(a)))
}
