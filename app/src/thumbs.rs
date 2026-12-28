//! Pictures are decoded on background threads; the window only uploads them.
use bridgecraft_core::entry::{ext_of, Entry, Kind};
use bridgecraft_core::icons::Session;
use bridgecraft_core::clock::Instant;
use bridgecraft_core::kept::Kept;
use bridgecraft_core::pictures::{self, Ours};
use eframe::egui::{self, ColorImage, Rect, TextureFilter, TextureHandle, TextureOptions};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;

pub const THUMB: u32 = 360;
/// For large thumbnails and high-density screens.
pub const SHARP: u32 = 720;
/// Those that are saved for the next time.
pub const KEPT_SIZES: [u32; 2] = [THUMB, SHARP];
pub const PREVIEW: u32 = 1800;
const KEEP_THUMBS: usize = 400;
const KEEP_SHARP: usize = 100;
const KEEP_PREVIEWS: usize = 6;
pub use bridgecraft_core::pictures::OWN_SIZE;
/// Graphics cards have a largest size, so a full-size picture comes in pieces.
const PIECE: usize = 2048;
/// The size system icons are fetched at.
const ICON: u32 = 256;
const KEEP_ICONS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Want {
    Icon,
    /// The file's contents, no wider or higher than this.
    Picture(u32),
}
/// An icon that a whole file type shares has a relative name, `*.txt`, which no
/// real path here has.
type Key = (PathBuf, Want);
/// A picture to make, the file to make it from, and which request it answers.
type Job = (Key, PathBuf, u64);
/// What came of a job, and which request it answers.
type Made = (Key, u64, Option<Vec<Piece>>);
/// Part of a picture, and where in it that begins. Small ones are one piece.
type Piece = ([usize; 2], ColorImage);
/// Two workers keep memory in check: one large photo can need over 100 MB. Only
/// one of them asks the system for pictures. That can be slow, and our own
/// decoders go on in the other.
#[derive(Clone, Copy, PartialEq)]
enum Worker { Quick, AsksSystem }
#[derive(Default)]
struct Jobs {
    /// Jobs nobody has looked at.
    new: VecDeque<Job>,
    /// Those our own decoders can't do.
    system: VecDeque<Job>,
}
type Queue = Arc<(Mutex<Jobs>, Condvar)>;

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
struct Slot { pic: Pic, used: u64, request: u64 }

pub struct Thumbs {
    queue: Queue,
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
        let kept = kept.map(Arc::new);
        let queue: Queue = Default::default();
        let (tx, results) = mpsc::channel();
        start_workers(&queue, &tx, ctx, kept.clone());
        Thumbs { queue, kept, results, slots: HashMap::new(), clock: 0, requests: 0 }
    }

    pub fn get(&mut self, path: &Path, size: u32) -> &Pic { self.request((path.to_path_buf(), Want::Picture(size)), path) }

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
        if let Pic::Ready(t) = self.request((name, Want::Icon), path) { Some(t.id()) } else { None }
    }
    /// None for a file that is online only, since asking for it could download the file,
    /// and for a drive, which might not answer.
    pub fn icon_of(&mut self, e: &Entry) -> Option<egui::TextureId> { if e.online_only || e.offline || e.drive.is_some() { None } else { self.icon(&e.path, e.kind) } }

    fn request(&mut self, key: Key, from: &Path) -> &Pic {
        let clock = self.clock;
        let (queue, requests) = (&self.queue, &mut self.requests);
        let slot = self.slots.entry(key.clone()).or_insert_with(|| {
            *requests += 1;
            queue.0.lock().unwrap().new.push_back((key, from.to_path_buf(), *requests));
            queue.1.notify_all();
            Slot { pic: Pic::Loading, used: clock, request: *requests }
        });
        slot.used = clock;
        &slot.pic
    }

    /// The file has changed. What is on screen stays until its new picture is
    /// ready; the rest is made again when it is next shown.
    pub fn refresh(&mut self, path: &Path) {
        let clock = self.clock;
        self.slots.retain(|k, s| k.0 != path || s.used + 1 >= clock);
        let mut queue = self.queue.0.lock().unwrap();
        let Jobs { new, system } = &mut *queue;
        for jobs in [&mut *new, system] { jobs.retain(|job| job.0.0 != path) }
        for (key, slot) in self.slots.iter_mut().filter(|(k, _)| k.0 == path) {
            self.requests += 1;
            slot.request = self.requests;
            new.push_back((key.clone(), path.to_path_buf(), slot.request));
        }
        self.queue.1.notify_all();
    }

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
    /// Drops the pictures. Icons that are ready stay, since folders share them.
    pub fn clear(&mut self) {
        *self.queue.0.lock().unwrap() = Jobs::default();
        self.slots.retain(|k, s| k.1 == Want::Icon && !matches!(s.pic, Pic::Loading));
    }
    /// To make everything again, also what took too long before.
    pub fn clear_all(&mut self) { self.clear(); self.slots.clear(); pictures::try_all_again() }
}

#[cfg(not(target_arch = "wasm32"))]
fn start_workers(queue: &Queue, results: &mpsc::Sender<Made>, ctx: &egui::Context, kept: Option<Arc<Kept>>) {
    for worker in [Worker::Quick, Worker::AsksSystem] {
        let (queue, results, ctx, kept) = (queue.clone(), results.clone(), ctx.clone(), kept.clone());
        std::thread::spawn(move || work(worker, &queue, &results, &ctx, kept.as_deref()));
    }
}
/// A page has a program beside it that decodes. This passes it the jobs, a few at a time.
#[cfg(target_arch = "wasm32")]
fn start_workers(queue: &Queue, results: &mpsc::Sender<Made>, ctx: &egui::Context, _: Option<Arc<Kept>>) {
    use bridgecraft_core::background::{self, Next};
    let (queue, results, ctx) = (queue.clone(), results.clone(), ctx.clone());
    background::keep(move || {
        if !crate::web::decoder::is_free() { return Next::Rest }
        let Some((key, from, request)) = queue.0.lock().unwrap().new.pop_back() else { return Next::Rest };
        let (results, ctx, want) = (results.clone(), ctx.clone(), key.1);
        let answer = move |img: Option<ColorImage>| { let _ = results.send((key, request, img.map(|i| cut(i, want)))); ctx.request_repaint() };
        match want { Want::Icon => answer(None), Want::Picture(side) => crate::web::decoder::decode(&from, side, answer) }
        Next::Again
    });
}

/// What each decoder thread does until the app closes.
fn work(worker: Worker, queue: &(Mutex<Jobs>, Condvar), results: &mpsc::Sender<Made>, ctx: &egui::Context, kept: Option<&Kept>) {
    /// What is made faster than this isn't worth keeping.
    const SLOW: Duration = Duration::from_millis(40);
    let session = Session::start();
    loop {
        let (job, for_system) = next(worker, queue);
        let kept = kept.zip(match job.0.1 { Want::Picture(side) if KEPT_SIZES.contains(&side) => Some(side), _ => None });
        let before = kept.filter(|_| !for_system).and_then(|(k, side)| k.get(&job.1, side));
        let (known, start) = (before.is_some(), Instant::now());
        // A strange file can make a decoder panic. That costs only its own picture.
        let done = if let Some(img) = before { Ours::Done(Some(img)) } else { std::panic::catch_unwind(|| match job.0.1 {
            Want::Icon => Ours::Done(session.icon(&job.1, ICON)),
            Want::Picture(side) if for_system => Ours::Done(pictures::decode_by_system(&session, &job.1, side)),
            Want::Picture(side) => pictures::decode_ourselves(&job.1, side),
        }).unwrap_or(Ours::Done(None)) };
        let slow = !known && start.elapsed() > SLOW;
        let Ours::Done(img) = done else {
            queue.0.lock().unwrap().system.push_back(job);
            queue.1.notify_all();
            continue;
        };
        // A photo at its own size would need twice the memory with a second copy.
        let keep = kept.filter(|_| slow).and_then(|k| Some((k, img.clone()?)));
        let from = job.1;
        let img = img.map(|i| ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())).map(|i| cut(i, job.0.1));
        if results.send((job.0, job.2, img)).is_err() { return }
        ctx.request_repaint();
        if let Some(((k, side), img)) = keep { k.put(&from, side, &img) }
    }
}

/// Waits for a job, and says if it is one for the system. Newest first: what is
/// on screen now matters most.
#[cfg_attr(target_arch = "wasm32", allow(clippy::disallowed_methods))] // nobody calls it there
fn next(worker: Worker, queue: &(Mutex<Jobs>, Condvar)) -> (Job, bool) {
    let mut q = queue.0.lock().unwrap();
    loop {
        if worker == Worker::AsksSystem { if let Some(job) = q.system.pop_back() { return (job, true) } }
        if let Some(job) = q.new.pop_back() { return (job, false) }
        q = queue.1.wait(q).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_worker_never_waits_for_the_system() {
        let job = |n: &str| ((n.into(), Want::Picture(THUMB)), n.into(), 0);
        let queue = (Mutex::new(Jobs { new: ["a", "b", "c"].map(job).into(), system: ["x", "y"].map(job).into() }), Condvar::new());
        let take = |w| { let ((_, from, _), for_system) = next(w, &queue); (from.to_str().unwrap().to_owned(), for_system) };
        assert_eq!([take(Worker::Quick), take(Worker::Quick)], [("c".into(), false), ("b".into(), false)], "though others wait for the system");
        assert_eq!([(); 3].map(|_| take(Worker::AsksSystem)), [("y".into(), true), ("x".into(), true), ("a".into(), false)], "helps when it has nothing else");
    }
}
