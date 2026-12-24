//! Pictures are decoded on background threads; the window only uploads them.
use bridgecraft_core::entry::{ext_of, Entry, Kind};
use bridgecraft_core::icons::Session;
use bridgecraft_core::pictures;
use eframe::egui::{self, ColorImage, TextureFilter, TextureHandle, TextureOptions};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Condvar, Mutex};

pub const THUMB: u32 = 360;
/// For large thumbnails and high-density screens.
pub const SHARP: u32 = 720;
pub const PREVIEW: u32 = 1800;
/// Two decoders keep memory in check: one large photo can need over 100 MB.
const WORKERS: usize = 2;
const KEEP_THUMBS: usize = 400;
const KEEP_SHARP: usize = 100;
const KEEP_PREVIEWS: usize = 6;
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
type Made = (Key, u64, Option<ColorImage>);
type Queue = Arc<(Mutex<VecDeque<Job>>, Condvar)>;

pub enum Pic { Loading, Failed, Ready(TextureHandle) }
struct Slot { pic: Pic, used: u64, request: u64 }

pub struct Thumbs {
    queue: Queue,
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
    pub fn new(ctx: &egui::Context) -> Self {
        let queue: Queue = Default::default();
        let (tx, results) = mpsc::channel();
        for _ in 0..WORKERS {
            let (queue, tx, ctx) = (queue.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || work(&queue, &tx, &ctx));
        }
        Thumbs { queue, results, slots: HashMap::new(), clock: 0, requests: 0 }
    }

    pub fn get(&mut self, path: &Path, size: u32) -> &Pic { self.request((path.to_path_buf(), Want::Picture(size)), path) }

    /// The icon the system uses for a file.
    pub fn icon(&mut self, path: &Path, kind: Kind) -> Option<egui::TextureId> {
        let name = if has_own_icon(path, kind) { path.to_path_buf() } else { format!("*.{}", ext_of(path)).into() };
        if let Pic::Ready(t) = self.request((name, Want::Icon), path) { Some(t.id()) } else { None }
    }
    pub fn icon_of(&mut self, e: &Entry) -> Option<egui::TextureId> { self.icon(&e.path, e.kind) }

    fn request(&mut self, key: Key, from: &Path) -> &Pic {
        let clock = self.clock;
        let (queue, requests) = (&self.queue, &mut self.requests);
        let slot = self.slots.entry(key.clone()).or_insert_with(|| {
            *requests += 1;
            queue.0.lock().unwrap().push_back((key, from.to_path_buf(), *requests));
            queue.1.notify_one();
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
        queue.retain(|job| job.0.0 != path);
        for (key, slot) in self.slots.iter_mut().filter(|(k, _)| k.0 == path) {
            self.requests += 1;
            slot.request = self.requests;
            queue.push_back((key.clone(), path.to_path_buf(), slot.request));
        }
        self.queue.1.notify_all();
    }

    /// Call once a frame.
    pub fn update(&mut self, ctx: &egui::Context) {
        self.clock += 1;
        while let Ok((key, request, img)) = self.results.try_recv() {
            let Some(slot) = self.slots.get_mut(&key).filter(|s| s.request == request) else { continue };
            // A picture that can't be made again is better old than missing.
            if img.is_none() && matches!(slot.pic, Pic::Ready(_)) { continue }
            // Icons are often drawn far smaller than they are; mipmaps keep them smooth.
            let how = if key.1 == Want::Icon { TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)) } else { TextureOptions::LINEAR };
            slot.pic = img.map_or(Pic::Failed, |i| Pic::Ready(ctx.load_texture("picture", i, how)));
        }
        for (want, keep) in [(Want::Picture(THUMB), KEEP_THUMBS), (Want::Picture(SHARP), KEEP_SHARP), (Want::Icon, KEEP_ICONS), (Want::Picture(PREVIEW), KEEP_PREVIEWS)] { self.evict(want, keep) }
    }

    /// Lets go of the ones not seen for longest, but never of what is on screen.
    fn evict(&mut self, want: Want, keep: usize) {
        let mut ready: Vec<(u64, Key)> = self.slots.iter()
            .filter(|(k, s)| k.1 == want && matches!(s.pic, Pic::Ready(_)))
            .map(|(k, s)| (s.used, k.clone())).collect();
        ready.sort_by_key(|(used, _)| *used);
        let extra = ready.len().saturating_sub(keep);
        for (used, k) in ready.into_iter().take(extra) {
            if used + 1 < self.clock { self.slots.remove(&k); }
        }
    }

    /// Drops the pictures. Icons that are ready stay, since folders share them.
    pub fn clear(&mut self) {
        self.queue.0.lock().unwrap().clear();
        self.slots.retain(|k, s| k.1 == Want::Icon && !matches!(s.pic, Pic::Loading));
    }
    pub fn clear_all(&mut self) { self.clear(); self.slots.clear() }
}

/// What each decoder thread does until the app closes.
fn work(queue: &(Mutex<VecDeque<Job>>, Condvar), results: &mpsc::Sender<Made>, ctx: &egui::Context) {
    let session = Session::start();
    loop {
        let (key, from, request) = next(queue);
        // A strange file can make a decoder panic. That costs only its own picture.
        let img = std::panic::catch_unwind(|| match key.1 {
            Want::Icon => session.icon(&from, ICON),
            Want::Picture(side) => pictures::decode(&session, &from, side),
        }).ok().flatten();
        let img = img.map(|i| ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()));
        if results.send((key, request, img)).is_err() { return }
        ctx.request_repaint();
    }
}

/// Waits for a job. Newest first: what is on screen now matters most.
fn next(queue: &(Mutex<VecDeque<Job>>, Condvar)) -> Job {
    let mut q = queue.0.lock().unwrap();
    loop {
        if let Some(job) = q.pop_back() { return job }
        q = queue.1.wait(q).unwrap();
    }
}
