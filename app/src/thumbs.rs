//! Pictures are decoded on background threads; the window only uploads them.
//!
//! Each photo is read and decoded once for every size wanted from it: requests for
//! several sizes of one photo join one job, the source is decoded once at the largest
//! size asked for, smaller sizes are shrunk from that image, and a set of kept previews
//! (360, 720 and 1800) is written to disk from that one decode. A kept preview answers
//! every size it covers without reading the photo at all. Files on a network share
//! (`remote::is_remote`) are read once in chunks by two workers of their own, so that a share
//! that doesn't answer never holds up the pictures on this computer. A
//! read stops between chunks as soon as nobody wants its photo any more, writing nothing.
use bridgecraft_core::clock::Instant;
use bridgecraft_core::entry::{self, ext_of, Entry, Kind, Stamp};
use bridgecraft_core::icons::Session;
use bridgecraft_core::kept::{self, Kept};
use bridgecraft_core::meta;
use bridgecraft_core::pictures::{self, Ours};
#[cfg(target_arch = "wasm32")]
use bridgecraft_core::background;
use bridgecraft_core::{files, remote};
use eframe::egui::{self, ColorImage, Rect, TextureFilter, TextureHandle, TextureOptions};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;

pub use bridgecraft_core::kept::{PREVIEW, SHARP, THUMB};
const KEEP_THUMBS: usize = 400;
const KEEP_SHARP: usize = 100;
const KEEP_PREVIEWS: usize = 12;
pub use bridgecraft_core::pictures::OWN_SIZE;
/// Graphics cards have a largest size, so a full-size picture comes in pieces.
const PIECE: usize = 2048;
/// The size system icons are fetched at.
const ICON: u32 = 256;
const KEEP_ICONS: usize = 200;
/// How many bytes a read from a network share takes at a time. The job's token is checked
/// between pieces, so a folder change or a scrolled-away photo stops the transfer quickly.
pub const REMOTE_CHUNK: usize = 1 << 20;
/// Two for this computer, and two for shares, which take turns decoding what they have read.
#[cfg(not(target_arch = "wasm32"))]
const WORKERS: [Worker; 4] = [Worker::Quick, Worker::AsksSystem, Worker::Share, Worker::Share];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Want {
    Icon,
    /// The file's contents, no wider or higher than this.
    Picture(u32),
}
/// An icon that a whole file type shares has a relative name, `*.txt`, which no
/// real path here has.
type Key = (PathBuf, Want);
/// Part of a picture, and where in it that begins. Small ones are one piece.
type Piece = ([usize; 2], ColorImage);
/// What came of a request, and which request it answers.
type Made = (Key, u64, Option<Vec<Piece>>);

/// What the folder listing already knows about a photo: its stamp, its sidecar's stamp and
/// whether it is online only. With this, asking for a picture never stats the photo first,
/// and a kept preview answers without opening the photo at all.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    pub stamp: Stamp,
    pub sidecar: Option<Stamp>,
    pub online_only: bool,
}

/// The same as far as the picture goes. A star changes a sidecar and not the picture. If it asks
/// for another rotation, the window hears of that and calls `refresh`.
impl PartialEq for Known { fn eq(&self, other: &Known) -> bool { (self.stamp, self.online_only) == (other.stamp, other.online_only) } }

impl Known {
    pub fn of(e: &Entry) -> Known { Known { stamp: e.stamp(), sidecar: e.sidecar, online_only: e.online_only } }
}

/// Two decoders keep memory in check: one large photo can need over 100 MB. Only one of
/// them asks the system for pictures; our own decoders go on in the other. A file on a share is
/// left to the workers for shares, since nobody knows when a share answers.
#[derive(Clone, Copy, PartialEq)]
enum Worker { Quick, AsksSystem, Share }

#[derive(Clone, Debug, PartialEq)]
struct Ask { side: u32, request: u64 }

/// One photo to read once, for every size asked of it.
#[derive(Clone)]
struct PhotoJob {
    id: u64,
    path: PathBuf,
    known: Option<Known>,
    asks: Vec<Ask>,
    token: u64,
    /// Our decoders could not draw it; the system worker should.
    system_only: bool,
    /// It is on a share, so a worker for those should read it.
    on_share: bool,
    /// Picked up by a worker (kept in the list so new sizes can join it).
    running: bool,
    /// The newest request number among its sizes, for newest-first ordering with icons.
    newest: u64,
}

#[derive(Clone)]
struct IconJob { key: Key, path: PathBuf, request: u64 }

enum Taken { Photo(PhotoJob), Icon(IconJob) }

#[derive(Default)]
struct State {
    /// Bumped when everything is dropped (the place changed): any work from before is stale.
    generation: u64,
    next_token: u64,
    next_job: u64,
    /// The newest token for each path. A job whose token no longer matches is stale: a
    /// chunked read stops, nothing is decoded further, and nothing is written or sent.
    tokens: HashMap<PathBuf, u64>,
    jobs: Vec<PhotoJob>,
    icons: VecDeque<IconJob>,
    /// Those of files on shares.
    share_icons: VecDeque<IconJob>,
}

impl State {
    /// Takes out a job that is done, and its token with it.
    fn end(&mut self, id: u64) {
        let Some(at) = self.jobs.iter().position(|job| job.id == id) else { return };
        let job = self.jobs.remove(at);
        if self.tokens.get(&job.path) == Some(&job.token) { self.tokens.remove(&job.path); }
    }
}

/// A photo, its sidecar, and how many quarter turns that asked for.
type Turn = ((Stamp, Stamp), u8);

#[cfg(test)]
#[derive(Default)]
struct Hooks {
    /// Tests can pretend a path is on a network share, to exercise the chunked reader
    /// without a mount. `None` asks the real `remote::is_remote`.
    force_remote: Option<bool>,
    /// Pause between chunks so a test can cancel mid-read.
    chunk_pause: Duration,
    chunks: usize,
    bytes_read: u64,
    decodes: usize,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    results: mpsc::Sender<Made>,
    ctx: egui::Context,
    kept: Option<Arc<Kept>>,
    /// The rotations of RAW photos read so far, so that each is read once.
    turns: Mutex<HashMap<PathBuf, Turn>>,
    /// Held while something from a share is decoded.
    decoding: Mutex<()>,
    #[cfg(test)]
    hooks: Mutex<Hooks>,
}

impl Shared {
    fn is_current(&self, path: &Path, token: u64, generation: u64) -> bool {
        let state = self.state.lock().unwrap();
        state.generation == generation && state.tokens.get(path) == Some(&token)
    }

    /// How many quarter turns to the right a sidecar asks for, if that needs no reading.
    fn known_turn(&self, path: &Path, stamp: Stamp, sidecar: Option<Stamp>) -> Option<u8> {
        let Some(sidecar) = sidecar.filter(|_| Kind::of(path) == Kind::Raw) else { return Some(0) };
        self.turns.lock().unwrap().get(path).filter(|t| t.0 == (stamp, sidecar)).map(|t| t.1)
    }
    fn turn(&self, path: &Path, stamp: Stamp, sidecar: Option<Stamp>) -> u8 {
        const MOST: usize = 20_000;
        if let Some(turn) = self.known_turn(path, stamp, sidecar) { return turn }
        let turn = meta::turn::beside(path);
        let mut turns = self.turns.lock().unwrap();
        if turns.len() >= MOST { turns.clear() }
        if let Some(sidecar) = sidecar { turns.insert(path.to_path_buf(), ((stamp, sidecar), turn)); }
        turn
    }

    fn remote(&self, path: &Path) -> bool { self.forced_remote().unwrap_or_else(|| remote::is_remote(path)) }

    #[cfg(test)]
    fn forced_remote(&self) -> Option<bool> { self.hooks.lock().unwrap().force_remote }
    #[cfg(not(test))]
    fn forced_remote(&self) -> Option<bool> { None }

    #[cfg(test)]
    fn count_decode(&self) { self.hooks.lock().unwrap().decodes += 1; }
    #[cfg(not(test))]
    fn count_decode(&self) {}

    #[cfg(test)]
    fn on_chunk(&self, read: usize) {
        let pause = {
            let mut hooks = self.hooks.lock().unwrap();
            hooks.chunks += 1;
            hooks.bytes_read += read as u64;
            hooks.chunk_pause
        };
        if !pause.is_zero() { std::thread::sleep(pause) }
    }
    /// A remote read asks the window to draw again after each chunk, so a photo scrolled away
    /// is noticed (and its read stopped) within a frame or two.
    #[cfg(not(test))]
    fn on_chunk(&self, _: usize) { self.ctx.request_repaint(); }

    fn send_picture(&self, path: &Path, ask: &Ask, img: Option<image::RgbaImage>) {
        let want = Want::Picture(ask.side);
        self.send(((path.to_path_buf(), want), ask.request, img.map(|i| cut(to_color(i), want))));
    }
    fn send(&self, made: Made) { let _ = self.results.send(made); self.ctx.request_repaint(); }
}

#[derive(Clone)]
pub enum Pic { Loading, Failed, Ready(TextureHandle), /** One in its own size, which is the first of these. */ Pieces(egui::Vec2, Arc<Vec<(Rect, TextureHandle)>>) }

/// In the thread that decodes, since a large one takes a moment.
fn cut(img: ColorImage, want: Want) -> Vec<Piece> {
    let [w, h] = img.resolution();
    if want != Want::Picture(OWN_SIZE) { return vec![([0, 0], img)] }
    let all = (0..h).step_by(PIECE).flat_map(|y| (0..w).step_by(PIECE).map(move |x| [x, y]));
    all.map(|[x, y]| {
        let (wide, high) = (PIECE.min(w - x), PIECE.min(h - y));
        ([x, y], ColorImage::new([wide, high], (y..y + high).flat_map(|row| img.pixels()[row * w + x..][..wide].iter().copied()).collect()))
    }).collect()
}

fn to_color(img: image::RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

struct Slot { pic: Pic, used: u64, request: u64, known: Option<Known> }

pub struct Thumbs {
    shared: Arc<Shared>,
    pub kept: Option<Arc<Kept>>,
    results: mpsc::Receiver<Made>,
    slots: HashMap<Key, Slot>,
    clock: u64,
    requests: u64,
}

/// Programs, shortcuts and folders each have their own icon. So may files with
/// no ending. Everything else shares one with its type.
fn has_own_icon(path: &Path, kind: Kind) -> bool {
    kind == Kind::Folder || matches!(ext_of(path).as_str(), "" | "app" | "cur" | "exe" | "ico" | "lnk" | "msi" | "scr" | "url")
}

impl Thumbs {
    /// Thumbnails that took a while are `kept` for the next time, if there is a place for them.
    pub fn new(ctx: &egui::Context, kept: Option<Kept>) -> Self {
        let thumbs = Thumbs::idle(ctx, kept);
        start_workers(&thumbs.shared);
        thumbs
    }

    fn idle(ctx: &egui::Context, kept: Option<Kept>) -> Self {
        let kept = kept.map(Arc::new);
        let (results_out, results) = mpsc::channel();
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()), wake: Condvar::new(), results: results_out, ctx: ctx.clone(), kept: kept.clone(), turns: Default::default(), decoding: Default::default(),
            #[cfg(test)]
            hooks: Mutex::new(Hooks::default()),
        });
        Thumbs { shared, kept, results, slots: HashMap::new(), clock: 0, requests: 0 }
    }

    /// A picture of a listed file: the listing's stamp and sidecar stamp go with the request,
    /// so no extra metadata is asked for and a kept preview can answer without opening it.
    pub fn get_entry(&mut self, e: &Entry, size: u32) -> &Pic { self.photo(&e.path, Some(Known::of(e)), size) }

    /// The same for a path whose listing entry isn't at hand (the map's cover, tests): the
    /// worker looks up its stamps once instead.
    pub fn get(&mut self, path: &Path, size: u32) -> &Pic { self.photo(path, None, size) }

    /// Whether a kept picture of this photo at `side` (or a larger kept size) is already on this
    /// computer. A local check only: nothing is asked of the photo or of any network share.
    pub fn has_cached(&self, e: &Entry, side: u32) -> bool {
        let known = Known::of(e);
        let Some(turn) = self.shared.known_turn(&e.path, known.stamp, known.sidecar) else { return false };
        self.kept.as_ref().is_some_and(|kept| kept.has_any_with(&e.path, known.stamp, turn, side))
    }

    /// A picture that was made before. Asks for nothing.
    pub fn had(&mut self, path: &Path) -> Option<&TextureHandle> {
        let clock = self.clock;
        let sizes = [PREVIEW, SHARP, THUMB].map(|s| (path.to_path_buf(), Want::Picture(s)));
        let key = sizes.into_iter().find(|k| self.slots.get(k).is_some_and(|s| matches!(s.pic, Pic::Ready(_))))?;
        let slot = self.slots.get_mut(&key)?;
        slot.used = clock;
        if let Pic::Ready(t) = &slot.pic { Some(t) } else { None }
    }

    /// The icon the system uses for a file.
    pub fn icon(&mut self, path: &Path, kind: Kind) -> Option<egui::TextureId> {
        let name = if has_own_icon(path, kind) { path.to_path_buf() } else { format!("*.{}", ext_of(path)).into() };
        let key = (name, Want::Icon);
        let clock = self.clock;
        if !self.slots.contains_key(&key) {
            self.requests += 1;
            let request = self.requests;
            self.slots.insert(key.clone(), Slot { pic: Pic::Loading, used: clock, request, known: None });
            self.shared.state.lock().unwrap().icons.push_back(IconJob { key: key.clone(), path: path.to_path_buf(), request });
            self.shared.wake.notify_all();
        } else if let Some(slot) = self.slots.get_mut(&key) {
            slot.used = clock;
        }
        match &self.slots[&key].pic { Pic::Ready(t) => Some(t.id()), _ => None }
    }
    /// None for a file that is online only, since asking for it could download the file,
    /// and for a drive, which might not answer.
    pub fn icon_of(&mut self, e: &Entry) -> Option<egui::TextureId> { if e.online_only || e.offline || e.drive.is_some() { None } else { self.icon(&e.path, e.kind) } }

    fn photo(&mut self, path: &Path, known: Option<Known>, side: u32) -> &Pic {
        let key = (path.to_path_buf(), Want::Picture(side));
        let clock = self.clock;
        if let Some(slot) = self.slots.get(&key) {
            // Same photo: nothing to do. A path-only request carries no stamp and takes the
            // slot as it is; a refresh already making the picture is taken over by this
            // listing's stamp.
            if slot.known == known || known.is_none() || slot.known.is_none() {
                let slot = self.slots.get_mut(&key).unwrap();
                if slot.known.is_none() { slot.known = known; }
                slot.used = clock;
                return &self.slots[&key].pic;
            }
        } else {
            self.requests += 1;
            let request = self.requests;
            self.slots.insert(key.clone(), Slot { pic: Pic::Loading, used: clock, request, known });
            self.enqueue(path, known, side, request);
            return &self.slots[&key].pic;
        }
        // The photo changed under this slot: ask again with the new stamp, and keep showing
        // the old picture until the new one is ready (a picture that can't be made is better old).
        self.requests += 1;
        let request = self.requests;
        let slot = self.slots.get_mut(&key).unwrap();
        slot.request = request;
        slot.used = clock;
        slot.known = known;
        self.enqueue(path, known, side, request);
        &self.slots[&key].pic
    }

    /// Asks for one size of a photo. A job for the same photo and stamp that is still waiting
    /// or running takes the request in; otherwise a new job is made, and any older job for the
    /// same path becomes stale (it stops at the next chunk or size check).
    fn enqueue(&self, path: &Path, known: Option<Known>, side: u32, request: u64) {
        let mut state = self.shared.state.lock().unwrap();
        // A path-only request carries no stamp of its own, so it may join a job the listing started.
        if let Some(job) = state.jobs.iter_mut().find(|job| job.path == path && (known.is_none() || job.known == known)) {
            if let Some(ask) = job.asks.iter_mut().find(|ask| ask.side == side) { ask.request = request; }
            else { job.asks.push(Ask { side, request }); }
            job.newest = job.newest.max(request);
            drop(state);
            self.shared.wake.notify_all();
            return;
        }
        state.next_token += 1;
        let token = state.next_token;
        state.tokens.insert(path.to_path_buf(), token);
        state.next_job += 1;
        let id = state.next_job;
        state.jobs.push(PhotoJob { id, path: path.to_path_buf(), known, asks: vec![Ask { side, request }], token, system_only: false, on_share: false, running: false, newest: request });
        drop(state);
        self.shared.wake.notify_all();
    }

    /// The file has changed: its pictures are made again with fresh stamps, while the old ones
    /// stay on screen until the new are ready. Work already running for it stops at the next
    /// check and writes nothing.
    pub fn refresh(&mut self, path: &Path) {
        self.invalidate(path);
        self.shared.turns.lock().unwrap().remove(path);
        let clock = self.clock;
        // What isn't on screen is made again when it is next shown.
        self.slots.retain(|k, s| k.0 != path || s.used + 1 >= clock);
        let keys: Vec<Key> = self.slots.keys().filter(|k| k.0 == path).cloned().collect();
        for key in keys {
            self.requests += 1;
            let request = self.requests;
            if let Some(slot) = self.slots.get_mut(&key) { (slot.request, slot.known) = (request, None) }
            match key.1 {
                Want::Picture(side) => self.enqueue(path, None, side, request),
                Want::Icon => { self.shared.state.lock().unwrap().icons.push_back(IconJob { key, path: path.into(), request }); self.shared.wake.notify_all() }
            }
        }
    }

    /// We tagged this photo ourselves, so its picture stays as it was, here and among those kept.
    pub fn tagged(&mut self, path: &Path, before: Stamp, after: Stamp) {
        for known in self.slots.iter_mut().filter(|(k, _)| k.0 == path).filter_map(|(_, s)| s.known.as_mut()) { if known.stamp == before { known.stamp = after } }
        for job in self.shared.state.lock().unwrap().jobs.iter_mut().filter(|j| j.path == path) {
            if let Some(known) = job.known.as_mut().filter(|k| k.stamp == before) { known.stamp = after }
        }
        if let Some(kept) = &self.kept { kept.tagged(path, before, after) }
    }

    /// Drops the pictures of photos that are no longer listed, or whose stamp or sidecar stamp
    /// changed; the rest stay as they are (a refresh of the same folder keeps its previews).
    /// Work for what was dropped or changed is stopped.
    pub fn retain_known(&mut self, entries: &[Entry]) {
        let current: HashMap<&Path, Known> = entries.iter().filter(|e| e.kind != Kind::Folder).map(|e| (e.path.as_path(), Known::of(e))).collect();
        let (mut gone, mut changed): (Vec<PathBuf>, Vec<(Key, Known)>) = (Vec::new(), Vec::new());
        self.slots.retain(|(path, want), slot| {
            if *want == Want::Icon { return true }
            let Some(now) = current.get(path.as_path()) else { gone.push(path.clone()); return false };
            match slot.known {
                Some(old) if old == *now => true,
                // The photo changed: its old picture stays until the new one is ready.
                Some(_) => { changed.push(((path.clone(), *want), *now)); true }
                // Asked for by path only: nothing is known to compare, so it stays.
                None => true,
            }
        });
        for path in &gone { self.invalidate(path) }
        let clock = self.clock;
        let mut invalidated: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
        for (key, now) in changed {
            // One invalidation per path, before its new requests below: any job from before stops.
            if invalidated.insert(key.0.clone()) { self.invalidate(&key.0); }
            self.requests += 1;
            let request = self.requests;
            let Want::Picture(side) = key.1 else { continue };
            if let Some(slot) = self.slots.get_mut(&key) {
                slot.request = request;
                slot.used = clock;
                slot.known = Some(now);
            }
            self.enqueue(&key.0, Some(now), side, request);
        }
    }

    fn invalidate(&mut self, path: &Path) {
        let mut state = self.shared.state.lock().unwrap();
        // Without a token, whatever runs for it isn't the newest any more.
        state.tokens.remove(path);
        state.jobs.retain(|job| job.path != path);
        drop(state);
        self.shared.wake.notify_all();
    }

    /// Removes failed pictures so the next request tries them again (an explicit Refresh), and
    /// those asked for by path alone, since a listing can't tell whether they are still right.
    pub fn retry_failed(&mut self) {
        self.slots.retain(|k, slot| !matches!(slot.pic, Pic::Failed) && (k.1 == Want::Icon || slot.known.is_some()));
    }

    /// Whether any picture work is still waiting or running (icons aside).
    #[cfg(test)]
    pub fn busy(&self) -> bool { !self.shared.state.lock().unwrap().jobs.is_empty() }

    /// Whether all pictures that were asked for are finished: when a remote folder's remaining tags
    /// may be read without crowding the previews. Ask at the end of a frame, when it is known
    /// which pictures are wanted. Some folders and views want none.
    pub fn previews_settled(&self) -> bool { self.shared.state.lock().unwrap().jobs.is_empty() }

    /// Call once a frame.
    pub fn update(&mut self, ctx: &egui::Context) {
        self.clock += 1;
        while let Ok((key, request, img)) = self.results.try_recv() {
            let Some(slot) = self.slots.get_mut(&key).filter(|s| s.request == request) else { continue };
            // A picture that can't be made again is better old than missing.
            if img.is_none() && matches!(slot.pic, Pic::Ready(_) | Pic::Pieces(..)) { continue }
            // Icons are often drawn far smaller than they are; mipmaps keep them smooth.
            let how = if key.1 == Want::Icon { TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)) } else { TextureOptions::LINEAR };
            slot.pic = match img {
                None => Pic::Failed,
                Some(all) if key.1 == Want::Picture(OWN_SIZE) => {
                    // Enlarged, each pixel shows as it is.
                    let how = TextureOptions { magnification: TextureFilter::Nearest, ..TextureOptions::LINEAR };
                    let mut size = egui::Vec2::ZERO;
                    let pieces = all.into_iter().map(|([x, y], i)| {
                        let r = Rect::from_min_size(egui::pos2(x as f32, y as f32), egui::vec2(i.resolution()[0] as f32, i.resolution()[1] as f32));
                        size = size.max(r.max.to_vec2());
                        (r, ctx.load_texture("part of a picture", i, how))
                    }).collect();
                    Pic::Pieces(size, Arc::new(pieces))
                }
                Some(mut all) => all.pop().map_or(Pic::Failed, |(_, i)| Pic::Ready(ctx.load_texture("picture", i, how))),
            };
        }
        for (want, keep) in [(Want::Picture(THUMB), KEEP_THUMBS), (Want::Picture(SHARP), KEEP_SHARP), (Want::Icon, KEEP_ICONS), (Want::Picture(PREVIEW), KEEP_PREVIEWS), (Want::Picture(OWN_SIZE), 1)] { self.evict(want, keep) }
        self.let_go_unseen();
    }

    /// A picture that is still loading but that nobody has asked for in a while was scrolled
    /// away or hidden: its slot is dropped and its work (a network read, a decode) is stopped.
    /// Visible tiles ask every frame, which keeps them fresh; leaving a folder clears everything.
    fn let_go_unseen(&mut self) {
        const UNSEEN: u64 = 45;
        let stale: Vec<Key> = self.slots.iter()
            .filter(|(key, slot)| matches!(key.1, Want::Picture(_)) && matches!(slot.pic, Pic::Loading) && slot.used + UNSEEN < self.clock)
            .map(|(key, _)| key.clone()).collect();
        for key in stale {
            self.slots.remove(&key);
            // The other sizes of the photo may still be on screen.
            let mut state = self.shared.state.lock().unwrap();
            let Some(job) = state.jobs.iter_mut().find(|job| job.path == key.0) else { continue };
            job.asks.retain(|ask| Want::Picture(ask.side) != key.1);
            let nobody = job.asks.is_empty();
            drop(state);
            if nobody { self.invalidate(&key.0) }
        }
    }

    /// Lets go of the ones not seen for longest, but never of what is on screen.
    fn evict(&mut self, want: Want, keep: usize) {
        let mut ready: Vec<(u64, Key)> = self.slots.iter()
            .filter(|(k, s)| k.1 == want && matches!(s.pic, Pic::Ready(_) | Pic::Pieces(..)))
            .map(|(k, s)| (s.used, k.clone())).collect();
        ready.sort_by_key(|(used, _)| *used);
        let extra = ready.len().saturating_sub(keep);
        for (used, k) in ready.into_iter().take(extra) {
            if used + 1 < self.clock { self.slots.remove(&k); }
        }
    }

    pub fn drop_whole(&mut self) { self.slots.retain(|k, _| k.1 != Want::Picture(OWN_SIZE)) }

    /// Drops every picture and stops all work under way (the place changed). Ready icons stay.
    #[cfg(test)]
    pub fn clear(&mut self) {
        let mut state = self.shared.state.lock().unwrap();
        state.generation += 1;
        state.tokens.clear();
        state.jobs.clear();
        state.icons.clear();
        state.share_icons.clear();
        drop(state);
        self.shared.wake.notify_all();
        self.slots.retain(|k, s| k.1 == Want::Icon && !matches!(s.pic, Pic::Loading));
    }

}

/// Picks the next job for a worker from the shared state without waiting. Pictures and icons
/// share one newest-first order (what was on screen last matters most). The system worker takes
/// what only it can draw before anything else; otherwise it helps with the same queue. What is on a
/// share stays with the workers for shares, who ask the system themselves.
fn pick_work(worker: Worker, state: &mut State) -> Option<Taken> {
    if worker == Worker::AsksSystem {
        if let Some(at) = state.jobs.iter().rposition(|job| !job.running && job.system_only && !job.on_share) {
            state.jobs[at].running = true;
            return Some(Taken::Photo(state.jobs[at].clone()));
        }
    }
    let on_share = worker == Worker::Share;
    let photo = state.jobs.iter().rposition(|job| !job.running && job.on_share == on_share && (on_share || !job.system_only));
    let newest_photo = photo.map_or(0, |at| state.jobs[at].newest);
    let icons = if on_share { &mut state.share_icons } else { &mut state.icons };
    let newest_icon = icons.back().map_or(0, |icon| icon.request);
    if newest_icon > newest_photo {
        if let Some(icon) = icons.pop_back() { return Some(Taken::Icon(icon)) }
    }
    let at = photo?;
    state.jobs[at].running = true;
    Some(Taken::Photo(state.jobs[at].clone()))
}

/// What a worker took: a photo job, or an icon. On a computer the worker waits for work; on the
/// web the page's loop asks and rests instead.
#[cfg(not(target_arch = "wasm32"))]
fn take(worker: Worker, shared: &Arc<Shared>, block: bool) -> Option<Taken> {
    let mut state = shared.state.lock().unwrap();
    loop {
        if let Some(taken) = pick_work(worker, &mut state) { return Some(taken) }
        if !block { return None }
        state = shared.wake.wait(state).unwrap();
    }
}

#[cfg(target_arch = "wasm32")]
fn take(worker: Worker, shared: &Arc<Shared>) -> Option<Taken> {
    pick_work(worker, &mut shared.state.lock().unwrap())
}

#[cfg(not(target_arch = "wasm32"))]
fn start_workers(shared: &Arc<Shared>) {
    for worker in WORKERS {
        let shared = shared.clone();
        std::thread::spawn(move || {
            let mut session: Option<Session> = None;
            loop {
                if let Some(taken) = take(worker, &shared, true) { handle(&shared, worker, taken, &mut session) }
            }
        });
    }
}

fn handle(shared: &Arc<Shared>, worker: Worker, taken: Taken, session: &mut Option<Session>) {
    match taken {
        Taken::Icon(job) if worker != Worker::Share && shared.remote(&job.path) => {
            shared.state.lock().unwrap().share_icons.push_back(job);
            shared.wake.notify_all();
        }
        Taken::Icon(job) => {
            let session = session.get_or_insert_with(Session::start);
            // A strange file can make a decoder panic. That costs only its own picture.
            let icon = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session.icon(&job.path, ICON))).unwrap_or(None);
            let img = icon.map(|i| ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()));
            shared.send((job.key, job.request, img.map(|i| cut(i, Want::Icon))));
        }
        Taken::Photo(job) => run_photo(shared, worker, job, session),
    }
}

fn catch_decode(work: impl FnOnce() -> Ours) -> Ours {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(Ours::Done(None))
}

enum Remote { Bytes(Vec<u8>), Cancelled, Failed }

/// Reads a file on a network share once, in chunks, checking the job's token between chunks so
/// that a folder change, a refresh or a newer request stops the transfer and drops the buffer.
fn read_remote(shared: &Shared, path: &Path, online_only: Option<bool>, token: u64, generation: u64) -> Remote {
    let mut file = match online_only {
        Some(false) => files::open_known(path, false),
        _ => files::open(path),
    };
    let Ok(file) = file.as_mut() else { return Remote::Failed };
    if file.metadata().is_ok_and(|m| m.len() > files::LARGEST) { return Remote::Failed }
    let mut bytes: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; REMOTE_CHUNK];
    loop {
        if !shared.is_current(path, token, generation) { return Remote::Cancelled }
        match std::io::Read::read(file, &mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                if (bytes.len() + read) as u64 > files::LARGEST || bytes.try_reserve(read).is_err() { return Remote::Failed }
                bytes.extend_from_slice(&chunk[..read]);
                shared.on_chunk(read);
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Remote::Failed,
        }
    }
    if !shared.is_current(path, token, generation) { return Remote::Cancelled }
    Remote::Bytes(bytes)
}

fn finish_stale(shared: &Shared, id: u64) {
    shared.state.lock().unwrap().end(id);
    shared.wake.notify_all();
}

fn run_photo(shared: &Arc<Shared>, worker: Worker, job: PhotoJob, session: &mut Option<Session>) {
    /// What is made faster than this isn't worth keeping (a slow read or decode is).
    const SLOW: Duration = Duration::from_millis(40);
    let started = Instant::now();
    let PhotoJob { id, path, known, asks, token, system_only, .. } = job;
    let generation = shared.state.lock().unwrap().generation;
    let is_current = || shared.is_current(&path, token, generation);
    // Whoever asks a share may wait for long, so only its own workers do.
    let is_elsewhere = || worker != Worker::Share && !system_only && shared.remote(&path);
    let knows_all = known.is_some_and(|k| shared.known_turn(&path, k.stamp, k.sidecar).is_some());
    if !knows_all && is_elsewhere() { return hand_to_share(shared, id, &[]) }
    // The stamps the listing already gave us; for a path-only request they are looked up here
    // once, in the worker, never on the window's thread.
    let (stamp, sidecar) = match known {
        Some(k) => (Some(k.stamp), k.sidecar),
        None => (entry::stamp(&path), entry::stamp(&meta::sidecar(&path))),
    };
    let turn = stamp.map_or(0, |stamp| shared.turn(&path, stamp, sidecar));
    let cache = shared.kept.clone().zip(stamp);
    let before = pictures::Before { online_only: known.map(|k| k.online_only), turn: Some(turn) };

    // 1) Kept pictures on this computer answer first; a hit or a larger kept size asks nothing of the source.
    let (mut sent, mut left): (Vec<Ask>, Vec<Ask>) = (Vec::new(), Vec::new());
    for ask in asks {
        let found = cache.as_ref().and_then(|(kept, stamp)| kept.get_any_with(&path, *stamp, turn, ask.side));
        let Some((from, img)) = found else { left.push(ask); continue };
        if !is_current() { return finish_stale(shared, id) }
        shared.send_picture(&path, &ask, Some(if from == ask.side { img } else { pictures::shrink(&img, ask.side) }));
        sent.push(ask);
    }
    if left.is_empty() { return finish(shared, id, token, generation, Came::Nothing, sent) }
    if !is_current() { return finish_stale(shared, id) }
    if is_elsewhere() { return hand_to_share(shared, id, &sent) }

    let largest = left.iter().map(|ask| ask.side).max().unwrap_or(0);
    let done = if system_only {
        // Only a job handed to the system uses its decoder: that worker also helps with ordinary
        // jobs when its own queue is empty, and those still use our decoders.
        let session = session.get_or_insert_with(Session::start);
        shared.count_decode();
        match catch_decode(|| Ours::Done(pictures::decode_by_system_with(session, &path, largest, Some(turn)))) { Ours::Done(img) => img, Ours::AskSystem => None }
    } else {
        // 2) A network share: one read in chunks, stopped between them if the token moved on. Only
        // for the kinds that our own decoders open. The others go to the system, which reads them itself.
        let on_share = before.online_only != Some(true) && pictures::is_ours(&path) && shared.remote(&path);
        let ours = if on_share {
            match read_remote(shared, &path, before.online_only, token, generation) {
                Remote::Cancelled => return finish_stale(shared, id),
                Remote::Failed => Ours::Done(None),
                Remote::Bytes(bytes) => { let _turn = shared.decoding.lock().unwrap(); shared.count_decode(); catch_decode(|| pictures::decode_from_bytes(&bytes, largest)) }
            }
        } else {
            // 3) A local file (or a RAW photo's finished picture): one open, one decode, every size from it.
            shared.count_decode();
            catch_decode(|| pictures::decode_ourselves_with(&path, largest, before))
        };
        match ours {
            Ours::Done(img) => img,
            Ours::AskSystem => {
                // Developing a RAW photo takes long, and the camera's picture may do for the smaller sizes.
                if Kind::of(&path) == Kind::Raw { small_ones(shared, &path, &left, before) }
                return hand_to_system(shared, id);
            }
        }
    };
    let Some(img) = done else { return finish(shared, id, token, generation, Came::Failure, sent) };
    if !is_current() { return finish_stale(shared, id) }
    // A photo at its own size would need twice the memory with a second copy.
    let keep = cache.filter(|_| largest != OWN_SIZE && (started.elapsed() > SLOW || shared.remote(&path))).map(|(kept, stamp)| (kept, stamp, img.clone()));
    finish(shared, id, token, generation, Came::Picture(img, largest), sent);
    // The whole preview set is kept once the picture is on its way to the screen: every kept size
    // up to the one decoded, shrunk from this one image.
    let Some((kept, stamp, img)) = keep else { return };
    for tier in kept::TIERS.into_iter().filter(|tier| *tier <= largest) {
        kept.put_with(&path, stamp, turn, tier, &pictures::shrink(&img, tier));
    }
}

/// Shows the smaller sizes of a RAW photo that wait for the system along with a large one. They
/// are asked for again then, in case the system does better.
fn small_ones(shared: &Shared, path: &Path, asks: &[Ask], before: pictures::Before) {
    let most = asks.iter().map(|a| a.side).max();
    let Some(side) = asks.iter().map(|a| a.side).filter(|s| Some(*s) < most).max() else { return };
    let Ours::Done(Some(img)) = catch_decode(|| pictures::decode_ourselves_with(path, side, before)) else { return };
    for ask in asks.iter().filter(|a| a.side <= side) { shared.send_picture(path, ask, Some(pictures::shrink(&img, ask.side))) }
}

/// Hands a photo to the system-decoder worker once; it stays in the job list with its asks.
fn hand_to_system(shared: &Shared, id: u64) {
    let mut state = shared.state.lock().unwrap();
    if let Some(job) = state.jobs.iter_mut().find(|job| job.id == id) {
        job.system_only = true;
        job.running = false;
    }
    drop(state);
    shared.wake.notify_all();
}

/// Leaves a photo to the workers for shares, without the sizes that were `sent` already.
fn hand_to_share(shared: &Shared, id: u64, sent: &[Ask]) {
    let mut state = shared.state.lock().unwrap();
    if let Some(job) = state.jobs.iter_mut().find(|job| job.id == id) {
        job.asks.retain(|a| !sent.contains(a));
        (job.on_share, job.running) = (true, false);
    }
    drop(state);
    shared.wake.notify_all();
}

/// What a job came to: nothing had to be read, or it can't be shown, or a picture of this size.
enum Came { Nothing, Failure, Picture(image::RgbaImage, u32) }

/// Answers the sizes that weren't `sent` yet, also those that were asked for in the meantime. A larger
/// one than was decoded waits for one more read. The job ends when nothing is left. A stale one sends nothing.
fn finish(shared: &Shared, id: u64, token: u64, generation: u64, came: Came, mut sent: Vec<Ask>) {
    let can = |ask: &Ask| match &came { Came::Nothing => false, Came::Failure => true, Came::Picture(_, largest) => ask.side <= *largest };
    loop {
        // The window waits for this lock in each frame, so pictures are made outside of it.
        let mut state = shared.state.lock().unwrap();
        let newest = state.generation == generation;
        let Some(job) = state.jobs.iter_mut().find(|job| job.id == id && job.token == token && newest) else { return };
        let path = job.path.clone();
        let (now, later): (Vec<Ask>, Vec<Ask>) = job.asks.iter().filter(|a| !sent.contains(a)).cloned().partition(|a| can(a));
        if now.is_empty() {
            if later.is_empty() { state.end(id) } else { (job.asks, job.running) = (later, false) }
            drop(state);
            return shared.wake.notify_all();
        }
        drop(state);
        for ask in now {
            let img = match &came { Came::Picture(img, largest) => Some(if ask.side == *largest { img.clone() } else { pictures::shrink(img, ask.side) }), _ => None };
            shared.send_picture(&path, &ask, img);
            sent.push(ask);
        }
    }
}

/// A page has a program beside it that decodes. This passes it the jobs, a few at a time.
#[cfg(target_arch = "wasm32")]
fn start_workers(shared: &Arc<Shared>) {
    use bridgecraft_core::background::Next;
    let shared = shared.clone();
    background::keep(move || {
        if !crate::web::decoder::is_free() { return Next::Rest }
        let Some(taken) = take(Worker::Quick, &shared) else { return Next::Rest };
        match taken {
            Taken::Icon(job) => shared.send((job.key, job.request, None)),
            Taken::Photo(job) => {
                // No network shares in a browser: decode each asked size with the page's decoder.
                shared.state.lock().unwrap().end(job.id);
                for ask in job.asks {
                    let (shared, path, request) = (shared.clone(), job.path.clone(), ask.request);
                    let key_path = path.clone();
                    crate::web::decoder::decode(&path, ask.side, move |img| {
                        shared.send(((key_path, Want::Picture(ask.side)), request, img.map(|i| cut(i, Want::Picture(ask.side)))));
                    });
                }
            }
        }
        Next::Again
    });
}

#[cfg(test)]
impl Thumbs {
    /// A Thumbs with no worker threads: the test drives jobs itself, step by step.
    pub fn for_tests(ctx: &egui::Context, kept: Option<Kept>) -> Thumbs { Thumbs::idle(ctx, kept) }
    pub fn test_set_remote(&self, on: Option<bool>, pause: Duration) {
        let mut hooks = self.shared.hooks.lock().unwrap();
        hooks.force_remote = on;
        hooks.chunk_pause = pause;
    }
    pub fn test_decodes(&self) -> usize { self.shared.hooks.lock().unwrap().decodes }
    pub fn test_chunks(&self) -> usize { self.shared.hooks.lock().unwrap().chunks }
    pub fn test_bytes_read(&self) -> u64 { self.shared.hooks.lock().unwrap().bytes_read }
    /// Runs one waiting job (if any) on this thread, as a worker would, and the one for shares if it is left to that.
    pub fn test_step(&self) -> bool { let did = self.test_step_as(Worker::Quick); self.test_step_as(Worker::Share) || did }
    fn test_step_as(&self, worker: Worker) -> bool {
        let Some(taken) = take(worker, &self.shared, false) else { return false };
        let mut session = None;
        handle(&self.shared, worker, taken, &mut session);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bridgecraft_core::kept::MOST;

    fn photo(p: &Path) -> image::RgbaImage {
        let img = image::RgbImage::from_fn(64, 48, |x, y| image::Rgb([x as u8 * 3, y as u8 * 4, 90]));
        img.save(p).unwrap();
        image::RgbaImage::from_pixel(64, 48, image::Rgba([10, 20, 30, 255]))
    }

    fn entry(p: &Path) -> Entry { bridgecraft_core::entry::load(p).expect("listed") }

    #[test]
    fn two_size_requests_for_one_photo_decode_it_once() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.png");
        photo(&p);
        let e = entry(&p);
        let ctx = egui::Context::default();
        let mut t = Thumbs::for_tests(&ctx, None);
        let _ = t.get_entry(&e, THUMB);
        let _ = t.get_entry(&e, SHARP);
        let _ = t.get_entry(&e, PREVIEW);
        // Both requests joined one job, so one step decodes the photo once for all three sizes.
        while t.test_step() {}
        t.update(&ctx);
        assert_eq!(t.test_decodes(), 1, "three sizes, one decode");
        for side in [THUMB, SHARP, PREVIEW] {
            assert!(matches!(t.get_entry(&e, side), Pic::Ready(_)), "{side} is ready");
        }
    }

    #[test]
    fn a_kept_set_serves_every_size_without_reading_the_photo_again() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.png");
        photo(&p);
        let known = Known::of(&entry(&p));
        let kept_dir = d.path().join("kept");
        let ctx = egui::Context::default();
        {
            let mut t = Thumbs::for_tests(&ctx, Some(Kept::new(kept_dir.clone(), MOST)));
            // Pretend the decode was slow (or the photo is on a share): the kept set is written.
            t.test_set_remote(Some(true), Duration::ZERO);
            let e = entry(&p);
            let _ = t.get_entry(&e, PREVIEW);
            while t.test_step() {}
            t.update(&ctx);
            assert!(matches!(t.get_entry(&e, PREVIEW), Pic::Ready(_)));
        }
        // The kept folder now holds the whole set: 360, 720 and 1800.
        let kept = Kept::new(kept_dir.clone(), MOST);
        for side in [THUMB, SHARP, PREVIEW] {
            assert!(kept.get_with(&p, known.stamp, 0, side).is_some(), "kept {side}");
        }
        // A brand new Thumbs (the app restarted) asks only for the small size: served from disk,
        // with no decode and no open of the photo. Deleting the photo proves it is not touched.
        std::fs::remove_file(&p).unwrap();
        let mut t = Thumbs::for_tests(&ctx, Some(Kept::new(kept_dir, MOST)));
        t.test_set_remote(Some(false), Duration::ZERO);
        let _ = t.photo(&p, Some(known), THUMB);
        while t.test_step() {}
        t.update(&ctx);
        assert_eq!(t.test_decodes(), 0, "no decode at all: the kept preview answered");
        assert!(matches!(t.photo(&p, Some(known), THUMB), Pic::Ready(_)), "the 360 request was shrunk from the kept 1800 preview");
    }

    #[test]
    fn a_remote_read_runs_in_chunks_and_a_cancel_stops_it_without_keeping_anything() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("big.png");
        // Four chunks of bytes (not a valid picture: the read is cancelled before decoding matters).
        let total = 4 * REMOTE_CHUNK;
        std::fs::write(&p, vec![7u8; total]).unwrap();
        let e = entry(&p);
        let kept_dir = d.path().join("kept");
        let ctx = egui::Context::default();
        let mut t = Thumbs::for_tests(&ctx, Some(Kept::new(kept_dir.clone(), MOST)));
        // A long rest after each chunk, so the cancel below lands in the middle of the read.
        t.test_set_remote(Some(true), Duration::from_millis(500));
        let _ = t.get_entry(&e, THUMB);
        assert!(t.test_step_as(Worker::Quick) && t.test_chunks() == 0, "left to the worker for shares");
        let taken = take(Worker::Share, &t.shared, false).expect("a job");
        let shared = t.shared.clone();
        let reading = std::thread::spawn(move || {
            let mut session = None;
            handle(&shared, Worker::Share, taken, &mut session);
        });
        while t.test_chunks() == 0 && !reading.is_finished() { std::thread::sleep(Duration::from_millis(1)) }
        // The folder changes (or the photo changes): all work is cancelled.
        t.clear();
        reading.join().unwrap();
        t.update(&ctx);
        assert!(t.test_chunks() >= 1, "the read had started");
        assert!(t.test_chunks() <= 2, "the read stopped early: {} of 4 chunks", t.test_chunks());
        assert!(t.test_bytes_read() < total as u64, "the whole file was read: {} bytes", t.test_bytes_read());
        assert_eq!(t.test_decodes(), 0, "the buffer was dropped before decoding");
        assert!(t.slots.is_empty(), "no picture was delivered");
        assert!(std::fs::read_dir(&kept_dir).into_iter().flatten().flatten().next().is_none(), "nothing was written to kept");
    }

    #[test]
    fn a_remote_photo_is_read_once_for_all_sizes_and_a_never_requested_size_is_one_upgrade_read() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.png");
        photo(&p);
        let e = entry(&p);
        let ctx = egui::Context::default();
        let mut t = Thumbs::for_tests(&ctx, None);
        t.test_set_remote(Some(true), Duration::ZERO);
        let _ = t.get_entry(&e, THUMB);
        let _ = t.get_entry(&e, PREVIEW);
        while t.test_step() {}
        t.update(&ctx);
        assert_eq!((t.test_decodes(), t.test_chunks(), t.test_bytes_read()), (1, 1, std::fs::metadata(&p).unwrap().len()), "one read, one decode");
        // A larger size than was decoded before (only 360 was asked, then 1800): one upgrade read.
        let q = d.path().join("b.png");
        photo(&q);
        let eq = entry(&q);
        let _ = t.get_entry(&eq, THUMB);
        while t.test_step() {}
        t.update(&ctx);
        assert_eq!(t.test_decodes(), 2);
        let _ = t.get_entry(&eq, PREVIEW);
        while t.test_step() {}
        t.update(&ctx);
        assert_eq!(t.test_decodes(), 3, "one more read for the larger size");
    }

    /// As when a server was switched off: whoever reads from it waits, and the others go on.
    #[test]
    fn a_share_that_doesnt_answer_holds_up_nothing_else() {
        let d = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut t = Thumbs::for_tests(&ctx, None);
        t.test_set_remote(Some(true), Duration::ZERO);
        let all: Vec<Entry> = (0..4).map(|n| { let p = d.path().join(format!("{n}.png")); photo(&p); entry(&p) }).collect();
        for e in &all[..3] { let _ = t.get_entry(e, THUMB); }
        let _ = t.icon(d.path(), Kind::Folder);
        while t.test_step_as(Worker::Quick) || t.test_step_as(Worker::AsksSystem) {}
        assert_eq!((t.test_decodes(), t.test_chunks()), (0, 0), "neither of them asked the share");
        let waiting = |t: &Thumbs| { let s = t.shared.state.lock().unwrap(); (s.jobs.iter().filter(|j| j.on_share && !j.running).count(), s.share_icons.len()) };
        assert_eq!(waiting(&t), (3, 1));
        // Two of them hang now. A photo on this computer still comes.
        let _hanging = [take(Worker::Share, &t.shared, false), take(Worker::Share, &t.shared, false)];
        t.test_set_remote(Some(false), Duration::ZERO);
        let _ = t.get_entry(&all[3], THUMB);
        while t.test_step_as(Worker::Quick) {}
        t.update(&ctx);
        assert!(matches!(t.get_entry(&all[3], THUMB), Pic::Ready(_)));
    }

    /// What is kept here is shown before anyone asks the share, and only the rest is left to its workers.
    #[test]
    fn what_is_kept_of_a_share_needs_no_share() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.png");
        photo(&p);
        let e = entry(&p);
        let ctx = egui::Context::default();
        let mut t = Thumbs::for_tests(&ctx, Some(Kept::new(d.path().join("kept"), MOST)));
        t.test_set_remote(Some(true), Duration::ZERO);
        let _ = t.get_entry(&e, THUMB);
        while t.test_step() {}
        t.slots.clear();
        for side in [THUMB, SHARP] { let _ = t.get_entry(&e, side); }
        assert!(t.test_step_as(Worker::Quick));
        t.update(&ctx);
        assert!(matches!(t.get_entry(&e, THUMB), Pic::Ready(_)) && matches!(t.get_entry(&e, SHARP), Pic::Loading));
        assert_eq!(t.shared.state.lock().unwrap().jobs[0].asks.iter().map(|a| a.side).collect::<Vec<_>>(), [SHARP]);
        assert!(t.test_step_as(Worker::Share));
        t.update(&ctx);
        assert!(matches!(t.get_entry(&e, SHARP), Pic::Ready(_)) && !t.busy());
    }

    #[test]
    fn a_larger_size_asked_while_decoding_is_derived_from_the_same_decode() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.png");
        photo(&p);
        let e = entry(&p);
        let ctx = egui::Context::default();
        let mut t = Thumbs::for_tests(&ctx, None);
        let _ = t.photo(&p, Some(Known::of(&e)), THUMB);
        // The worker picks the job (decodes at 360)...
        let taken = take(Worker::Quick, &t.shared, false).expect("a job");
        // ...and while it runs, a larger size is asked: it joins the job.
        let _ = t.photo(&p, Some(Known::of(&e)), SHARP);
        let mut session = None;
        handle(&t.shared, Worker::Quick, taken, &mut session);
        // The new size is larger than what was decoded, so the job stays queued for one upgrade read.
        assert!(t.busy(), "the upgrade read is queued");
        assert_eq!(t.test_decodes(), 1);
    }

    /// A film would be read whole for nothing, and there would be no picture.
    #[test]
    fn what_only_the_system_can_draw_goes_there_from_a_share_too() {
        let d = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut t = Thumbs::for_tests(&ctx, None);
        t.test_set_remote(Some(true), Duration::ZERO);
        // Our own decoder can't read the last one, but the system may.
        for (name, chunks) in [("a.heic", 0), ("a.mov", 0), ("a.pdf", 0), ("a.svg", 0), ("a.psd", 0), ("a.jpg", 1)] {
            let p = d.path().join(name);
            std::fs::write(&p, b"nothing in particular").unwrap();
            let e = entry(&p);
            let _ = t.get_entry(&e, THUMB);
            let (read, tried) = (t.test_chunks(), t.test_decodes());
            assert!(t.test_step_as(Worker::Quick) && t.test_step_as(Worker::Share), "{name}");
            assert_eq!(t.test_chunks() - read, chunks, "{name}");
            assert!(t.shared.state.lock().unwrap().jobs[0].system_only, "{name} waits for the system");
            assert!(!t.test_step_as(Worker::AsksSystem) && !t.test_step_as(Worker::Quick), "the system may wait for the share as well");
            assert!(t.test_step_as(Worker::Share));
            assert_eq!((t.test_decodes() - tried, t.test_chunks() - read, t.busy()), (2, chunks, false), "{name}: the system was asked, once");
        }
        #[cfg(target_os = "macos")]
        {
            let p = d.path().join("b.svg");
            std::fs::write(&p, r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="40" height="30" fill="red"/></svg>"#).unwrap();
            let e = entry(&p);
            let _ = t.get_entry(&e, THUMB);
            while t.test_step() || t.test_step_as(Worker::AsksSystem) {}
            t.update(&ctx);
            assert!(matches!(t.get_entry(&e, THUMB), Pic::Ready(_)));
        }
        assert!(t.shared.state.lock().unwrap().tokens.is_empty(), "nothing is left behind of what is done");
    }

    #[test]
    fn a_large_picture_nobody_waits_for_leaves_the_small_one_alone() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.png");
        photo(&p);
        let e = entry(&p);
        let ctx = egui::Context::default();
        let mut t = Thumbs::for_tests(&ctx, None);
        let _ = t.get_entry(&e, THUMB);
        while t.test_step() {}
        t.update(&ctx);
        let _ = t.get_entry(&e, PREVIEW);
        for _ in 0..60 { t.update(&ctx); assert!(matches!(t.get_entry(&e, THUMB), Pic::Ready(_))) }
        assert!(!t.busy() && t.slots.len() == 1, "the large one was let go");
        assert!(t.shared.state.lock().unwrap().tokens.is_empty());
        // Of two that wait, only the one nobody wants any more goes.
        t.clear();
        for side in [THUMB, PREVIEW] { let _ = t.get_entry(&e, side); }
        for _ in 0..60 { t.update(&ctx); let _ = t.get_entry(&e, THUMB); }
        while t.test_step() {}
        t.update(&ctx);
        assert!(matches!(t.get_entry(&e, THUMB), Pic::Ready(_)) && t.slots.len() == 1);
    }

    /// Developing it takes seconds.
    #[test]
    fn a_raw_photos_thumbnail_doesnt_wait_for_its_large_picture() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.nef");
        image::RgbImage::from_pixel(1000, 700, image::Rgb([90; 3])).save_with_format(&p, image::ImageFormat::Jpeg).unwrap();
        let e = entry(&p);
        let ctx = egui::Context::default();
        let mut t = Thumbs::for_tests(&ctx, None);
        for side in [THUMB, PREVIEW] { let _ = t.get_entry(&e, side); }
        assert!(t.test_step());
        t.update(&ctx);
        assert!(matches!(t.get_entry(&e, THUMB), Pic::Ready(_)) && matches!(t.get_entry(&e, PREVIEW), Pic::Loading));
        assert!(t.busy(), "the system has the large one");
    }

    #[test]
    fn the_workers_take_newest_first_and_system_jobs_first() {
        let ctx = egui::Context::default();
        let t = Thumbs::for_tests(&ctx, None);
        for n in 0..3u32 {
            let path = PathBuf::from(format!("/photos/{n}.png"));
            t.enqueue(&path, None, THUMB, n as u64 + 1);
        }
        let name = |taken: Taken| match taken { Taken::Photo(job) => job.path.file_name().unwrap().to_string_lossy().into_owned(), Taken::Icon(job) => job.key.0.to_string_lossy().into_owned() };
        // Newest first: the last photo asked for is shown first.
        assert_eq!(name(take(Worker::Quick, &t.shared, false).unwrap()), "2.png");
        assert_eq!(name(take(Worker::Quick, &t.shared, false).unwrap()), "1.png");
        assert_eq!(name(take(Worker::Quick, &t.shared, false).unwrap()), "0.png");
        assert!(take(Worker::Quick, &t.shared, false).is_none());
        // A job handed to the system worker goes before the normal ones for that worker.
        let path = PathBuf::from("/photos/sys.png");
        t.enqueue(&path, None, THUMB, 9);
        {
            let mut state = t.shared.state.lock().unwrap();
            let job = state.jobs.iter_mut().find(|j| j.path == path).unwrap();
            job.system_only = true;
        }
        let path2 = PathBuf::from("/photos/normal.png");
        t.enqueue(&path2, None, THUMB, 10);
        assert_eq!(name(take(Worker::AsksSystem, &t.shared, false).unwrap()), "sys.png");
        assert_eq!(name(take(Worker::AsksSystem, &t.shared, false).unwrap()), "normal.png");
    }
}
